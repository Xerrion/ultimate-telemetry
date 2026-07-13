mod commands;
mod dashboard_layout;
mod pump;
mod pump_controller;
mod settings;

use std::sync::Arc;
#[cfg(debug_assertions)]
use std::{
    net::{TcpStream, ToSocketAddrs},
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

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

#[cfg(debug_assertions)]
const DEV_SERVER_PORT: u16 = 1420;
#[cfg(debug_assertions)]
const DEV_SERVER_CONNECT_TIMEOUT: Duration = Duration::from_millis(200);
#[cfg(debug_assertions)]
const DEV_SERVER_START_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(debug_assertions)]
const DEV_SERVER_POLL_INTERVAL: Duration = Duration::from_millis(250);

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

#[cfg(debug_assertions)]
fn is_dev_server_reachable() -> bool {
    [
        ("127.0.0.1", DEV_SERVER_PORT),
        ("localhost", DEV_SERVER_PORT),
    ]
    .into_iter()
    .filter_map(|address| address.to_socket_addrs().ok())
    .flatten()
    .any(|address| TcpStream::connect_timeout(&address, DEV_SERVER_CONNECT_TIMEOUT).is_ok())
}

#[cfg(debug_assertions)]
fn wait_for_dev_server(child: &mut Child) -> Result<(), String> {
    let started_at = Instant::now();

    while started_at.elapsed() < DEV_SERVER_START_TIMEOUT {
        if is_dev_server_reachable() {
            return Ok(());
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(format!(
                    "Vite dev server exited before becoming reachable (status: {status})."
                ));
            }
            Ok(None) => thread::sleep(DEV_SERVER_POLL_INTERVAL),
            Err(e) => return Err(format!("failed to monitor Vite dev server: {e}")),
        }
    }

    Err(format!(
        "Vite dev server did not become reachable at http://localhost:{DEV_SERVER_PORT} within {} seconds.",
        DEV_SERVER_START_TIMEOUT.as_secs()
    ))
}

#[cfg(debug_assertions)]
fn ensure_dev_server() -> Result<Option<Child>, String> {
    if is_dev_server_reachable() {
        return Ok(None);
    }

    let mut child = Command::new("bun")
        .args(["run", "--cwd", "../web", "dev"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .spawn()
        .map_err(|e| format!("failed to start Vite dev server with Bun: {e}"))?;

    if let Err(e) = wait_for_dev_server(&mut child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }

    Ok(Some(child))
}

#[cfg(debug_assertions)]
fn cleanup_dev_server(child: &mut Option<Child>) {
    let Some(mut child) = child.take() else {
        return;
    };

    if let Ok(Some(_)) = child.try_wait() {
        return;
    }

    if let Err(e) = child.kill() {
        tracing::debug!(error = %e, "kill Vite dev server");
        return;
    }

    if let Err(e) = child.wait() {
        tracing::debug!(error = %e, "wait for Vite dev server shutdown");
    }
}

#[cfg(debug_assertions)]
struct DevServerGuard(Option<Child>);

#[cfg(debug_assertions)]
impl DevServerGuard {
    fn new(child: Option<Child>) -> Self {
        Self(child)
    }

    fn cleanup(&mut self) {
        cleanup_dev_server(&mut self.0);
    }
}

#[cfg(debug_assertions)]
impl Drop for DevServerGuard {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[cfg(debug_assertions)]
fn print_dev_server_error(error: &str) {
    eprintln!(
        "Failed to prepare the Vite dev server for Tauri debug startup.\n\n{error}\n\nTry running `bun install` in the `web` directory, or start the app with `cargo tauri dev`. You can also start the frontend manually with `bun run --cwd web dev` from the repo root."
    );
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::new(
                "info,ultimate_telemetry=debug,telemetry_f1_25=debug,telemetry_fh6=debug,telemetry_replay=debug",
            )
        }))
        .init();

    #[cfg(debug_assertions)]
    let mut dev_server = match ensure_dev_server() {
        Ok(child) => DevServerGuard::new(child),
        Err(e) => {
            print_dev_server_error(&e);
            std::process::exit(1);
        }
    };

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

                #[cfg(debug_assertions)]
                dev_server.cleanup();
            }
        });
}
