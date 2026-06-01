use serde::Serialize;
use tauri::State;

use crate::dashboard_layout::DashboardLayoutSchema;
use crate::pump_controller::{PumpController, PumpStatus};
use crate::settings::{
    AdapterKind, Settings, SettingsService, F125_DEFAULT_PORT, FH6_DEFAULT_PORT,
};
use crate::AppState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterDescriptor {
    pub kind: AdapterKind,
    pub display_name: String,
    pub default_port: u16,
    pub requires_port: bool,
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.current()
}

#[tauri::command]
pub async fn apply_settings(
    next: Settings,
    state: State<'_, AppState>,
) -> Result<Settings, String> {
    apply_inner(next, state.settings.as_ref(), state.pump.as_ref()).await
}

// Apply the pump *before* persisting so a failed adapter start cannot
// poison disk with config the runtime never accepted. On success the
// settings file reflects exactly what is currently running; on failure
// the file is untouched and `get_settings` keeps returning the last
// known-good config.
async fn apply_inner(
    next: Settings,
    settings: &SettingsService,
    pump: &PumpController,
) -> Result<Settings, String> {
    pump.apply(&next).await?;
    settings.save(next.clone()).map_err(|e| e.to_string())?;
    Ok(next)
}

#[tauri::command]
pub fn available_adapters() -> Vec<AdapterDescriptor> {
    vec![
        AdapterDescriptor {
            kind: AdapterKind::Sim,
            display_name: "Simulator".into(),
            default_port: 0,
            requires_port: false,
        },
        AdapterDescriptor {
            kind: AdapterKind::F125,
            display_name: "F1 25".into(),
            default_port: F125_DEFAULT_PORT,
            requires_port: true,
        },
        AdapterDescriptor {
            kind: AdapterKind::Fh6,
            display_name: "Forza Horizon 6".into(),
            default_port: FH6_DEFAULT_PORT,
            requires_port: true,
        },
        AdapterDescriptor {
            kind: AdapterKind::Replay,
            display_name: "Replay file".into(),
            default_port: 0,
            requires_port: false,
        },
    ]
}

#[tauri::command]
pub fn pump_status(state: State<'_, AppState>) -> PumpStatus {
    state.pump.current_status()
}

#[tauri::command]
pub fn get_dashboard_layout(state: State<'_, AppState>) -> DashboardLayoutSchema {
    state.dashboard_layout.current()
}

#[tauri::command]
pub fn save_dashboard_layout(
    layout: DashboardLayoutSchema,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .dashboard_layout
        .save(&layout)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use telemetry_core::{AdapterError, FrameStream, TelemetryAdapter, TelemetryFrame};
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::pump::FrameSink;
    use crate::pump_controller::{AdapterFactory, StatusSink};
    use crate::settings::{SettingsService, SETTINGS_FILE_NAME};

    struct NullFrameSink;
    impl FrameSink for NullFrameSink {
        fn emit(&self, _: &TelemetryFrame) {}
    }
    struct NullStatusSink;
    impl StatusSink for NullStatusSink {
        fn emit(&self, _: &PumpStatus) {}
    }

    struct FailingAdapter;
    #[async_trait]
    impl TelemetryAdapter for FailingAdapter {
        async fn start(&mut self, _: CancellationToken) -> Result<FrameStream, AdapterError> {
            Err(AdapterError::Unavailable("bind refused".into()))
        }
    }

    #[test]
    fn adapter_descriptor_wire_format_is_stable() {
        let descriptor = AdapterDescriptor {
            kind: AdapterKind::F125,
            display_name: "F1 25".into(),
            default_port: F125_DEFAULT_PORT,
            requires_port: true,
        };
        assert_eq!(
            serde_json::to_string(&descriptor).unwrap(),
            r#"{"kind":"f125","displayName":"F1 25","defaultPort":20777,"requiresPort":true}"#
        );
    }

    #[test]
    fn adapter_kind_replay_serialises_as_replay() {
        // Pins the on-wire discriminant the frontend matches against; a
        // serde rename here would silently break adapter selection.
        assert_eq!(
            serde_json::to_string(&AdapterKind::Replay).unwrap(),
            r#""replay""#
        );
    }

    #[test]
    fn adapter_descriptor_uses_shared_port_consts() {
        assert_eq!(F125_DEFAULT_PORT, 20777);
        assert_eq!(FH6_DEFAULT_PORT, 5300);
    }

    #[tokio::test]
    async fn apply_failure_leaves_settings_file_unchanged() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE_NAME);
        let settings = SettingsService::new(path.clone());
        let baseline = settings.load().expect("load defaults");
        let baseline_bytes = std::fs::read(&path).unwrap();

        let calls = Arc::new(Mutex::new(0u32));
        let calls_for_factory = calls.clone();
        let factory: AdapterFactory = Arc::new(move |_| {
            *calls_for_factory.lock().unwrap() += 1;
            Ok(Box::new(FailingAdapter) as Box<dyn TelemetryAdapter>)
        });
        let pump = PumpController::new(
            Arc::new(NullFrameSink) as Arc<dyn FrameSink>,
            Arc::new(NullStatusSink) as Arc<dyn StatusSink>,
            factory,
        );

        let mut next = baseline.clone();
        next.udp_port = 31111;
        let result = apply_inner(next, &settings, &pump).await;

        assert!(result.is_err(), "apply must surface adapter failure");
        assert_eq!(*calls.lock().unwrap(), 1, "factory must have been invoked");
        assert_eq!(
            std::fs::read(&path).unwrap(),
            baseline_bytes,
            "settings file must be byte-identical when pump.apply fails"
        );
        assert_eq!(
            settings.current(),
            baseline,
            "in-memory settings must remain at last known-good"
        );
    }
}
