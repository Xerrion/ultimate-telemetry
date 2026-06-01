use std::sync::{Arc, Mutex};

use serde::Serialize;
use telemetry_core::TelemetryAdapter;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::pump::{spawn_pump, start_adapter, FrameSink, PUMP_SHUTDOWN_TIMEOUT};
use crate::settings::{AdapterKind, Settings};

pub const DEFAULT_SIM_TICK_HZ: u32 = 60;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum PumpStatus {
    Stopped,
    Starting { adapter: AdapterKind, port: u16 },
    Running { adapter: AdapterKind, port: u16 },
    Error { message: String },
}

pub trait StatusSink: Send + Sync + 'static {
    fn emit(&self, status: &PumpStatus);
}

pub type AdapterFactory =
    Arc<dyn Fn(&Settings) -> Result<Box<dyn TelemetryAdapter>, String> + Send + Sync>;

pub fn default_adapter_factory() -> AdapterFactory {
    Arc::new(|settings: &Settings| match settings.adapter {
        AdapterKind::Sim => Ok(
            Box::new(telemetry_sim::SimAdapter::new(DEFAULT_SIM_TICK_HZ))
                as Box<dyn TelemetryAdapter>,
        ),
        AdapterKind::F125 => Ok(Box::new(
            telemetry_f1_25::F125Adapter::new(settings.udp_port)
                .with_log_packets(settings.log_packets),
        ) as Box<dyn TelemetryAdapter>),
        AdapterKind::Fh6 => Ok(Box::new(
            telemetry_fh6::Fh6Adapter::new(settings.udp_port)
                .with_log_packets(settings.log_packets),
        ) as Box<dyn TelemetryAdapter>),
        // Replay requires an explicit file selection. A missing `replay`
        // block is a user-visible misconfiguration, not a panic - surface
        // it as a normal pump error so the UI can prompt for a file.
        AdapterKind::Replay => match settings.replay.as_ref() {
            Some(opts) => Ok(Box::new(telemetry_replay::ReplayAdapter::new(
                std::path::PathBuf::from(&opts.path),
            )) as Box<dyn TelemetryAdapter>),
            None => Err("Replay adapter selected but no file chosen".into()),
        },
    })
}

pub struct PumpController {
    // `control` serializes the *bodies* of `apply` and `shutdown` so that two
    // concurrent callers cannot interleave their "cancel old, spawn new" steps
    // and leak a JoinHandle or publish a stale Running status. `inner` stays a
    // sync mutex for fast non-blocking status reads from Tauri commands.
    control: AsyncMutex<()>,
    inner: Mutex<Inner>,
    frame_sink: Arc<dyn FrameSink>,
    status_sink: Arc<dyn StatusSink>,
    factory: AdapterFactory,
}

struct Inner {
    cancel: Option<CancellationToken>,
    handle: Option<JoinHandle<()>>,
    status: PumpStatus,
}

impl PumpController {
    pub fn new(
        frame_sink: Arc<dyn FrameSink>,
        status_sink: Arc<dyn StatusSink>,
        factory: AdapterFactory,
    ) -> Self {
        Self {
            control: AsyncMutex::new(()),
            inner: Mutex::new(Inner {
                cancel: None,
                handle: None,
                status: PumpStatus::Stopped,
            }),
            frame_sink,
            status_sink,
            factory,
        }
    }

    pub fn current_status(&self) -> PumpStatus {
        self.inner
            .lock()
            .expect("pump lock poisoned")
            .status
            .clone()
    }

    pub async fn apply(&self, settings: &Settings) -> Result<(), String> {
        let _control = self.control.lock().await;

        let (prev_cancel, prev_handle) = {
            let mut inner = self.inner.lock().expect("pump lock poisoned");
            (inner.cancel.take(), inner.handle.take())
        };
        if let Some(token) = prev_cancel {
            token.cancel();
        }
        if let Some(handle) = prev_handle {
            let _ = tokio::time::timeout(PUMP_SHUTDOWN_TIMEOUT, handle).await;
        }

        let starting = PumpStatus::Starting {
            adapter: settings.adapter,
            port: settings.udp_port,
        };
        self.set_status(starting);

        let mut adapter = match (self.factory)(settings) {
            Ok(a) => a,
            Err(message) => return Err(self.report_error(message)),
        };

        let cancel = CancellationToken::new();
        let stream = match start_adapter(adapter.as_mut(), cancel.clone()).await {
            Ok(s) => s,
            Err(e) => return Err(self.report_error(e.to_string())),
        };

        let handle = spawn_pump(stream, self.frame_sink.clone(), cancel.clone());

        let running = PumpStatus::Running {
            adapter: settings.adapter,
            port: settings.udp_port,
        };
        {
            let mut inner = self.inner.lock().expect("pump lock poisoned");
            inner.cancel = Some(cancel);
            inner.handle = Some(handle);
            inner.status = running.clone();
        }
        self.status_sink.emit(&running);
        Ok(())
    }

    pub async fn shutdown(&self) {
        let _control = self.control.lock().await;

        let (cancel, handle) = {
            let mut inner = self.inner.lock().expect("pump lock poisoned");
            (inner.cancel.take(), inner.handle.take())
        };
        if let Some(token) = cancel {
            token.cancel();
        }
        if let Some(handle) = handle {
            let _ = tokio::time::timeout(PUMP_SHUTDOWN_TIMEOUT, handle).await;
        }
        self.set_status(PumpStatus::Stopped);
    }

    fn set_status(&self, status: PumpStatus) {
        {
            let mut inner = self.inner.lock().expect("pump lock poisoned");
            inner.status = status.clone();
        }
        self.status_sink.emit(&status);
    }

    fn report_error(&self, message: String) -> String {
        let status = PumpStatus::Error {
            message: message.clone(),
        };
        self.set_status(status);
        message
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    use async_trait::async_trait;
    use telemetry_core::{
        AdapterError, FrameStream, SlipConvention, TelemetryAdapter, TelemetryFrame,
    };
    use tokio::sync::mpsc;
    use tokio_stream::wrappers::ReceiverStream;

    use super::*;
    use crate::settings::Settings;

    const TEST_DEADLINE: Duration = Duration::from_secs(2);

    struct VecFrameSink(StdMutex<Vec<TelemetryFrame>>);
    impl VecFrameSink {
        fn new() -> Self {
            Self(StdMutex::new(Vec::new()))
        }
        fn len(&self) -> usize {
            self.0.lock().unwrap().len()
        }
    }
    impl FrameSink for VecFrameSink {
        fn emit(&self, frame: &TelemetryFrame) {
            self.0.lock().unwrap().push(frame.clone());
        }
    }

    struct VecStatusSink(StdMutex<Vec<PumpStatus>>);
    impl VecStatusSink {
        fn new() -> Self {
            Self(StdMutex::new(Vec::new()))
        }
        fn snapshot(&self) -> Vec<PumpStatus> {
            self.0.lock().unwrap().clone()
        }
    }
    impl StatusSink for VecStatusSink {
        fn emit(&self, status: &PumpStatus) {
            self.0.lock().unwrap().push(status.clone());
        }
    }

    fn sim_frame(ts: u64) -> TelemetryFrame {
        TelemetryFrame {
            source: "test".into(),
            timestamp_ms: ts,
            slip_convention: SlipConvention::Sim,
            speed_mps: None,
            rpm: None,
            max_rpm: None,
            gear: None,
            throttle: None,
            brake: None,
            clutch: None,
            steering: None,
            rev_lights_percent: None,
            rev_lights_bit_value: None,
            suggested_gear: None,
            motion: None,
            wheels: None,
            session: None,
            position: None,
            fuel: None,
        }
    }

    struct StopGuard(Arc<AtomicUsize>);
    impl Drop for StopGuard {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct LivingAdapter {
        stopped: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl TelemetryAdapter for LivingAdapter {
        async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
            let stopped = self.stopped.clone();
            let (tx, rx) = mpsc::channel(8);
            // The guard is owned by an eagerly-spawned task so it is alive from
            // the moment `start()` returns - the original lazy `async_stream!`
            // body deferred guard creation to first poll, which let cancel race
            // ahead of the spawn_pump task's first poll and bypass the drop.
            tokio::spawn(async move {
                let _guard = StopGuard(stopped);
                let _ = tx.send(Ok(sim_frame(1))).await;
                loop {
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = tokio::time::sleep(Duration::from_millis(1)) => {
                            if tx.send(Ok(sim_frame(2))).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            });
            Ok(Box::pin(ReceiverStream::new(rx)))
        }
    }

    struct FailingAdapter;

    #[async_trait]
    impl TelemetryAdapter for FailingAdapter {
        async fn start(&mut self, _cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
            Err(AdapterError::Unavailable("bind refused".into()))
        }
    }

    fn settings_with_port(port: u16) -> Settings {
        Settings {
            udp_port: port,
            ..Settings::default()
        }
    }

    async fn await_until<F: Fn() -> bool>(check: F) {
        let deadline = tokio::time::Instant::now() + TEST_DEADLINE;
        while !check() {
            if tokio::time::Instant::now() >= deadline {
                panic!("condition not satisfied within deadline");
            }
            tokio::task::yield_now().await;
        }
    }

    fn controller_with(
        factory: AdapterFactory,
    ) -> (PumpController, Arc<VecFrameSink>, Arc<VecStatusSink>) {
        let frame = Arc::new(VecFrameSink::new());
        let status = Arc::new(VecStatusSink::new());
        let controller = PumpController::new(
            frame.clone() as Arc<dyn FrameSink>,
            status.clone() as Arc<dyn StatusSink>,
            factory,
        );
        (controller, frame, status)
    }

    #[tokio::test]
    async fn pump_controller_starts_sim_and_emits_running() {
        let stopped = Arc::new(AtomicUsize::new(0));
        let stopped_for_factory = stopped.clone();
        let factory: AdapterFactory = Arc::new(move |_| {
            Ok(Box::new(LivingAdapter {
                stopped: stopped_for_factory.clone(),
            }) as Box<dyn TelemetryAdapter>)
        });
        let (controller, frames, status) = controller_with(factory);

        controller.apply(&Settings::default()).await.expect("apply");
        await_until(|| frames.len() >= 1).await;

        let seen = status.snapshot();
        assert!(matches!(seen.first(), Some(PumpStatus::Starting { .. })));
        assert!(matches!(seen.last(), Some(PumpStatus::Running { .. })));
        assert_eq!(controller.current_status(), seen.last().unwrap().clone());

        controller.shutdown().await;
        assert_eq!(stopped.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn pump_controller_swap_cancels_old_and_starts_new() {
        let stopped = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(AtomicUsize::new(0));
        let stopped_for_factory = stopped.clone();
        let started_for_factory = started.clone();
        let factory: AdapterFactory = Arc::new(move |_| {
            started_for_factory.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(LivingAdapter {
                stopped: stopped_for_factory.clone(),
            }) as Box<dyn TelemetryAdapter>)
        });
        let (controller, frames, status) = controller_with(factory);

        controller
            .apply(&settings_with_port(20777))
            .await
            .expect("first apply");
        await_until(|| frames.len() >= 1).await;
        let frames_after_first = frames.len();

        controller
            .apply(&settings_with_port(30000))
            .await
            .expect("second apply");

        assert_eq!(started.load(Ordering::SeqCst), 2);
        assert_eq!(
            stopped.load(Ordering::SeqCst),
            1,
            "old adapter must be dropped before new one starts"
        );
        assert!(matches!(
            controller.current_status(),
            PumpStatus::Running { port: 30000, .. }
        ));

        await_until(|| frames.len() > frames_after_first).await;
        assert!(status
            .snapshot()
            .iter()
            .any(|s| matches!(s, PumpStatus::Running { port: 30000, .. })));

        controller.shutdown().await;
    }

    #[tokio::test]
    async fn pump_controller_bind_error_leaves_status_error() {
        let factory: AdapterFactory =
            Arc::new(|_| Ok(Box::new(FailingAdapter) as Box<dyn TelemetryAdapter>));
        let (controller, _frames, status) = controller_with(factory);

        let result = controller.apply(&Settings::default()).await;
        assert!(result.is_err());

        let current = controller.current_status();
        assert!(
            matches!(current, PumpStatus::Error { ref message } if message.contains("bind refused")),
            "unexpected status: {:?}",
            current
        );

        let last = status.snapshot().pop().expect("at least one status");
        assert!(matches!(last, PumpStatus::Error { .. }));
    }

    #[tokio::test]
    async fn pump_controller_shutdown_drains_handle() {
        let stopped = Arc::new(AtomicUsize::new(0));
        let stopped_for_factory = stopped.clone();
        let factory: AdapterFactory = Arc::new(move |_| {
            Ok(Box::new(LivingAdapter {
                stopped: stopped_for_factory.clone(),
            }) as Box<dyn TelemetryAdapter>)
        });
        let (controller, frames, _status) = controller_with(factory);

        controller.apply(&Settings::default()).await.expect("apply");
        await_until(|| frames.len() >= 1).await;
        controller.shutdown().await;

        assert_eq!(controller.current_status(), PumpStatus::Stopped);
        assert_eq!(stopped.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn pump_controller_concurrent_apply_is_serialized() {
        let stopped = Arc::new(AtomicUsize::new(0));
        let stopped_for_factory = stopped.clone();
        let factory: AdapterFactory = Arc::new(move |_| {
            Ok(Box::new(LivingAdapter {
                stopped: stopped_for_factory.clone(),
            }) as Box<dyn TelemetryAdapter>)
        });
        let frame = Arc::new(VecFrameSink::new());
        let status = Arc::new(VecStatusSink::new());
        let controller = Arc::new(PumpController::new(
            frame.clone() as Arc<dyn FrameSink>,
            status.clone() as Arc<dyn StatusSink>,
            factory,
        ));

        let c1 = controller.clone();
        let c2 = controller.clone();
        let t1 = tokio::spawn(async move { c1.apply(&settings_with_port(20777)).await });
        let t2 = tokio::spawn(async move { c2.apply(&settings_with_port(30000)).await });
        t1.await.expect("join t1").expect("apply t1");
        t2.await.expect("join t2").expect("apply t2");

        let current = controller.current_status();
        assert!(
            matches!(
                current,
                PumpStatus::Running { port: 20777, .. } | PumpStatus::Running { port: 30000, .. }
            ),
            "post-race status must be exactly one Running, got {:?}",
            current
        );
        // Exactly one prior pump was swapped out (the first to win the control
        // lock). Without serialization the second caller could observe an empty
        // inner state and leak the first's JoinHandle, leaving this at 0.
        assert_eq!(
            stopped.load(Ordering::SeqCst),
            1,
            "exactly one prior pump must be drained between the two applies"
        );

        controller.shutdown().await;
        assert_eq!(
            stopped.load(Ordering::SeqCst),
            2,
            "shutdown must drain the surviving pump"
        );
    }

    #[test]
    fn pump_status_wire_format_is_stable() {
        assert_eq!(
            serde_json::to_string(&PumpStatus::Stopped).unwrap(),
            r#"{"kind":"stopped"}"#
        );
        assert_eq!(
            serde_json::to_string(&PumpStatus::Running {
                adapter: AdapterKind::F125,
                port: 20777,
            })
            .unwrap(),
            r#"{"kind":"running","adapter":"f125","port":20777}"#
        );
        assert_eq!(
            serde_json::to_string(&PumpStatus::Error {
                message: "x".into()
            })
            .unwrap(),
            r#"{"kind":"error","message":"x"}"#
        );
    }
}
