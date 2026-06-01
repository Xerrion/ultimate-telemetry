mod commands;
mod dashboard_layout;
mod pump;
mod pump_controller;
mod settings;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use telemetry_core::TelemetryFrame;
use tokio::runtime::Runtime;
use tracing_subscriber::EnvFilter;

use crate::dashboard_layout::{DashboardLayoutService, DASHBOARD_LAYOUT_FILE_NAME};
use crate::pump::{FrameSink, PUMP_SHUTDOWN_TIMEOUT};
use crate::pump_controller::{default_adapter_factory, PumpController, PumpStatus, StatusSink};
use crate::settings::{SettingsService, SETTINGS_FILE_NAME};

const TELEMETRY_EVENT: &str = "telemetry";
// Tauri 2 accepts `scheme://` in event names; we keep it to telegraph this is
// a structured backend channel, not a user-fired DOM event.
const STATUS_EVENT: &str = "telemetry://status";

struct AppHandleSink(AppHandle);

impl FrameSink for AppHandleSink {
    fn emit(&self, frame: &TelemetryFrame) {
        // A missing listener is normal during startup and shutdown; demoting
        // to debug keeps the log readable while still surfacing real
        // serialization failures.
        if let Err(e) = self.0.emit(TELEMETRY_EVENT, frame) {
            tracing::debug!(error = %e, "emit telemetry");
        }
    }
}

struct AppHandleStatusSink(AppHandle);

impl StatusSink for AppHandleStatusSink {
    fn emit(&self, status: &PumpStatus) {
        if let Err(e) = self.0.emit(STATUS_EVENT, status) {
            tracing::debug!(error = %e, "emit status");
        }
    }
}

pub struct AppState {
    pub settings: Arc<SettingsService>,
    pub dashboard_layout: Arc<DashboardLayoutService>,
    pub pump: Arc<PumpController>,
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::new(
                "info,ultimate_telemetry=debug,telemetry_f1_25=debug,telemetry_fh6=debug,telemetry_replay=debug",
            )
        }))
        .init();

    // Tauri owns the main thread for the event loop, so the async pump runs
    // on a dedicated multi-thread runtime that we keep alive for the lifetime
    // of the process.
    let runtime = Runtime::new().expect("create tokio runtime");
    let runtime_handle = runtime.handle().clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .on_window_event(|window, event| {
            // Overlay is a satellite of the main window. Without this, closing
            // the main window leaves the overlay alive and the app process
            // lingers because Tauri only auto-exits once all windows are gone.
            // `destroy()` (vs `close()`) bypasses the overlay's JS
            // onCloseRequested veto - we want unconditional teardown on app
            // shutdown.
            if window.label() != "main" {
                return;
            }
            if matches!(event, WindowEvent::CloseRequested { .. }) {
                if let Some(overlay) = window.get_webview_window("overlay") {
                    if let Err(e) = overlay.destroy() {
                        tracing::debug!(error = %e, "destroy overlay on main close");
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::apply_settings,
            commands::available_adapters,
            commands::pump_status,
            commands::get_dashboard_layout,
            commands::save_dashboard_layout,
        ])
        .setup(move |app| {
            let config_dir = app.path().app_config_dir()?;
            let settings_path = config_dir.join(SETTINGS_FILE_NAME);
            let service = Arc::new(SettingsService::new(settings_path));
            let loaded = service.load()?;

            // Layout lives alongside settings - same dir, separate file so
            // the per-drag edit cadence does not thrash adapter config.
            let layout_path = config_dir.join(DASHBOARD_LAYOUT_FILE_NAME);
            let layout_service = Arc::new(DashboardLayoutService::new(layout_path));
            // Seed the file (and surface schema-mismatch backups) at boot so
            // the file is discoverable before the WebView issues its first
            // `get_dashboard_layout` invoke.
            layout_service.load()?;

            let app_handle = app.handle().clone();
            let frame_sink: Arc<dyn FrameSink> = Arc::new(AppHandleSink(app_handle.clone()));
            let status_sink: Arc<dyn StatusSink> = Arc::new(AppHandleStatusSink(app_handle));

            let controller = Arc::new(PumpController::new(
                frame_sink,
                status_sink,
                default_adapter_factory(),
            ));

            app.manage(AppState {
                settings: service,
                dashboard_layout: layout_service,
                pump: controller.clone(),
            });

            // Start the configured adapter without blocking setup. If the
            // initial start fails, the error surfaces via the `telemetry://status`
            // event - the WebView can still attach to the backend, render the
            // Settings panel, and let the user choose a different adapter.
            let initial = controller.clone();
            runtime_handle.spawn(async move {
                if let Err(e) = initial.apply(&loaded).await {
                    tracing::warn!(error = %e, "initial adapter start failed");
                }
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("build tauri app")
        .run(move |app_handle, event| {
            if let RunEvent::ExitRequested { .. } = event {
                let state = app_handle.state::<AppState>();
                let controller = state.pump.clone();
                let _ = runtime.handle().block_on(async {
                    tokio::time::timeout(PUMP_SHUTDOWN_TIMEOUT, controller.shutdown()).await
                });
            }
        });
}
