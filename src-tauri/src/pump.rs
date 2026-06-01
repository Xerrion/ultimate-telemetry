use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use telemetry_core::{AdapterError, FrameStream, TelemetryAdapter, TelemetryFrame};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

pub const PUMP_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// Output side of the adapter pump. Production wires this to an `AppHandle`
/// that emits Tauri events; tests wire it to an in-memory sink so the pump's
/// ordering/cancel semantics can be exercised without a Tauri runtime.
pub trait FrameSink: Send + Sync {
    fn emit(&self, frame: &TelemetryFrame);
}

pub async fn start_adapter(
    adapter: &mut dyn TelemetryAdapter,
    cancel: CancellationToken,
) -> Result<FrameStream, AdapterError> {
    adapter.start(cancel).await
}

pub fn spawn_pump(
    mut stream: FrameStream,
    sink: Arc<dyn FrameSink>,
    cancel: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                next = stream.next() => match next {
                    Some(Ok(frame)) => sink.emit(&frame),
                    Some(Err(e)) => tracing::warn!(error = %e, "adapter frame error"),
                    None => break,
                },
            }
        }
        tracing::info!("adapter pump stopped");
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use telemetry_core::{
        AdapterError, FrameStream, Fuel, Position, Session, SlipConvention, TelemetryAdapter,
        TelemetryFrame,
    };
    use tokio::sync::{mpsc, Notify};
    use tokio_stream::wrappers::ReceiverStream;

    use super::*;

    const TEST_DEADLINE: Duration = Duration::from_secs(2);

    struct VecSink(Mutex<Vec<TelemetryFrame>>);
    impl VecSink {
        fn new() -> Self {
            Self(Mutex::new(Vec::new()))
        }
        fn snapshot(&self) -> Vec<TelemetryFrame> {
            self.0.lock().unwrap().clone()
        }
    }
    impl FrameSink for VecSink {
        fn emit(&self, frame: &TelemetryFrame) {
            self.0.lock().unwrap().push(frame.clone());
        }
    }

    struct ScriptedAdapter {
        frames: Option<Vec<TelemetryFrame>>,
        start_gate: Arc<Notify>,
    }

    #[async_trait]
    impl TelemetryAdapter for ScriptedAdapter {
        async fn start(&mut self, _cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
            let frames = self.frames.take().unwrap_or_default();
            let gate = self.start_gate.clone();
            let (tx, rx) = mpsc::channel(32);
            tokio::spawn(async move {
                gate.notified().await;
                for f in frames {
                    if tx.send(Ok(f)).await.is_err() {
                        return;
                    }
                }
                std::future::pending::<()>().await;
            });
            Ok(Box::pin(ReceiverStream::new(rx)))
        }
    }

    fn frame(ts: u64, gear: i8) -> TelemetryFrame {
        TelemetryFrame {
            source: "scripted".into(),
            timestamp_ms: ts,
            slip_convention: SlipConvention::Sim,
            speed_mps: Some(10.0),
            rpm: Some(2000.0),
            max_rpm: Some(8000.0),
            gear: Some(gear),
            throttle: Some(0.5),
            brake: Some(0.0),
            clutch: Some(0.0),
            steering: Some(0.0),
            rev_lights_percent: None,
            rev_lights_bit_value: None,
            suggested_gear: None,
            motion: None,
            wheels: None,
            session: Some(Session {
                lap: Some(1),
                lap_time_ms: Some(0),
                best_lap_ms: None,
                last_lap_ms: None,
                position: Some(1),
            }),
            position: Some(Position {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }),
            fuel: Some(Fuel {
                fraction: 1.0,
                capacity_l: Some(60.0),
                used_l: Some(0.0),
            }),
        }
    }

    #[tokio::test]
    async fn pump_emits_scripted_frames_in_order() {
        let sink = Arc::new(VecSink::new());
        let frames: Vec<TelemetryFrame> = (0..5)
            .map(|i| frame(1000 + i as u64, (i % 6 + 1) as i8))
            .collect();
        let gate = Arc::new(Notify::new());
        let mut adapter = ScriptedAdapter {
            frames: Some(frames.clone()),
            start_gate: gate.clone(),
        };
        let cancel = CancellationToken::new();
        let stream = start_adapter(&mut adapter, cancel.clone())
            .await
            .expect("start_adapter");
        let pump = spawn_pump(stream, sink.clone() as Arc<dyn FrameSink>, cancel);

        gate.notify_one();

        let deadline = tokio::time::Instant::now() + TEST_DEADLINE;
        loop {
            if sink.snapshot().len() >= frames.len() {
                break;
            }
            if tokio::time::Instant::now() >= deadline {
                panic!("pump did not emit all frames within deadline");
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(sink.snapshot(), frames);

        pump.abort();
    }

    #[tokio::test]
    async fn pump_exits_cleanly_on_cancel() {
        let sink = Arc::new(VecSink::new());
        let cancel = CancellationToken::new();
        let gate = Arc::new(Notify::new());
        let mut adapter = ScriptedAdapter {
            frames: Some(vec![]),
            start_gate: gate.clone(),
        };
        let stream = start_adapter(&mut adapter, cancel.clone())
            .await
            .expect("start_adapter");
        let pump = spawn_pump(stream, sink.clone() as Arc<dyn FrameSink>, cancel.clone());

        gate.notify_one();
        cancel.cancel();

        let join = tokio::time::timeout(TEST_DEADLINE, pump)
            .await
            .expect("pump did not exit within deadline");
        join.expect("pump task panicked");
        assert!(sink.snapshot().is_empty());
    }
}
