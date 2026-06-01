//! Replay adapter: reads an NDJSON recording file and re-emits its frames
//! through the standard [`TelemetryAdapter`] contract, paced from the
//! recorded wall-clock timestamps so downstream consumers see the same
//! cadence the live capture produced.
//!
//! Lifecycle:
//! - `start()` opens the file, parses + validates the header line, then
//!   returns a stream over the remaining records.
//! - Each `frame` record sleeps for `recordedAt - prev_recordedAt`, clamped
//!   to [`MAX_INTER_FRAME_GAP`] so a pit-stop pause does not stall the pump.
//! - An `error` record yields `Err(AdapterError::Other(_))` and ends the
//!   stream - the recording itself declared the live capture had failed.
//! - A mid-file JSON parse error yields `Err(AdapterError::Parse(_))` and
//!   ends the stream.
//! - EOF yields no item (stream completes), matching the trait's "stop"
//!   contract.
//! - Cancellation is honoured at both the read and the sleep points.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use telemetry_core::{AdapterError, FrameStream, TelemetryAdapter};
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

pub mod format;
pub use format::{
    AppInfo, RecordedAdapter, ReplayError, ReplayFrame, ReplayHeader, ReplayRecord,
    REPLAY_SCHEMA_VERSION,
};

/// Maximum sleep between two consecutive frames during replay. Recordings
/// that captured a long pause (pit, menu) would otherwise stall the pump
/// for that real-world duration. Five seconds is long enough to feel like
/// a pause, short enough to not look hung.
pub const MAX_INTER_FRAME_GAP: Duration = Duration::from_secs(5);

/// Errors raised when reading a recording file out-of-band (header
/// inspection from a Tauri command, for example). The streaming path
/// surfaces failures through `AdapterError` instead so it can be folded
/// into the regular pump error channel; this enum is the synchronous
/// equivalent for tools that want structured failure modes.
#[derive(Debug, Error)]
pub enum ReplayReadError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse: {0}")]
    Parse(String),
    #[error("missing header line")]
    MissingHeader,
    #[error("first line is not a header record")]
    NotAHeader,
    #[error("schema mismatch: file={found}, supported={supported}")]
    SchemaMismatch { found: u32, supported: u32 },
}

pub struct ReplayAdapter {
    path: PathBuf,
}

impl ReplayAdapter {
    pub const SOURCE_ID: &'static str = "replay";

    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

#[async_trait]
impl TelemetryAdapter for ReplayAdapter {
    async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
        let file = tokio::fs::File::open(&self.path)
            .await
            .map_err(AdapterError::Io)?;
        let mut reader = BufReader::new(file);

        let mut header_line = String::new();
        let n = reader
            .read_line(&mut header_line)
            .await
            .map_err(AdapterError::Io)?;
        if n == 0 {
            return Err(AdapterError::Other(
                "replay file is empty (no header line)".into(),
            ));
        }
        let header_record: ReplayRecord = serde_json::from_str(header_line.trim())
            .map_err(|e| AdapterError::Other(format!("replay header parse: {e}")))?;
        let header = match header_record {
            ReplayRecord::Header(h) => h,
            _ => {
                return Err(AdapterError::Other(
                    "replay file: first line is not a header record".into(),
                ))
            }
        };
        if header.schema_version != REPLAY_SCHEMA_VERSION {
            return Err(AdapterError::Other(format!(
                "replay schema mismatch: file={}, supported={}",
                header.schema_version, REPLAY_SCHEMA_VERSION
            )));
        }
        tracing::info!(
            path = %self.path.display(),
            adapter_kind = %header.adapter.kind,
            "replay adapter opened"
        );

        let stream = async_stream::stream! {
            let mut reader = reader;
            let mut prev_recorded_ms: Option<i64> = None;
            // Anchor the pacing clock at start; each frame's wake target is
            // `anchor + sum(clamped deltas)`. Using `sleep_until` against
            // this monotonic anchor avoids per-step drift that `sleep(dt)`
            // would accumulate over a long recording.
            let mut next_wake = tokio::time::Instant::now();

            loop {
                let mut line = String::new();
                let read = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        tracing::debug!("replay adapter cancelled");
                        break;
                    }
                    r = reader.read_line(&mut line) => r,
                };
                match read {
                    Ok(0) => break, // EOF: clean end-of-stream per trait contract.
                    Ok(_) => {
                        // `read_line` includes the terminating `\n` when it
                        // found one. A line with no trailing newline at EOF
                        // is a crash-truncated partial: per the ADR replay
                        // file contract, swallow it and end the stream
                        // cleanly. Malformed lines that DID terminate are
                        // still hard parse errors.
                        let had_newline = line.ends_with('\n');
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            if !had_newline {
                                break;
                            }
                            continue;
                        }
                        let record: ReplayRecord = match serde_json::from_str(trimmed) {
                            Ok(r) => r,
                            Err(e) => {
                                if !had_newline {
                                    tracing::debug!(
                                        error = %e,
                                        "replay: tolerating trailing partial line at EOF"
                                    );
                                    break;
                                }
                                yield Err(AdapterError::Parse(format!("replay record: {e}")));
                                break;
                            }
                        };
                        match record {
                            ReplayRecord::Frame(rf) => {
                                let recorded_ms = match parse_iso8601_ms(&rf.recorded_at) {
                                    Ok(v) => v,
                                    Err(e) => {
                                        yield Err(e);
                                        break;
                                    }
                                };
                                if let Some(prev) = prev_recorded_ms {
                                    // Negative deltas (clock jumped backwards in the
                                    // recording) collapse to 0 - emit immediately.
                                    let delta_ms = (recorded_ms - prev).max(0) as u64;
                                    let clamped = delta_ms
                                        .min(MAX_INTER_FRAME_GAP.as_millis() as u64);
                                    next_wake += Duration::from_millis(clamped);
                                    tokio::select! {
                                        biased;
                                        _ = cancel.cancelled() => break,
                                        _ = tokio::time::sleep_until(next_wake) => {}
                                    }
                                }
                                prev_recorded_ms = Some(recorded_ms);
                                yield Ok(rf.frame);
                            }
                            ReplayRecord::Error(re) => {
                                // Recorder wrote a terminal error envelope; surface
                                // it once and end the stream so the pump sees a
                                // clean stop with the original cause attached.
                                yield Err(AdapterError::Other(format!(
                                    "recorded error: {}",
                                    re.message
                                )));
                                break;
                            }
                            ReplayRecord::Header(_) => {
                                yield Err(AdapterError::Parse(
                                    "unexpected header record mid-stream".into(),
                                ));
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        yield Err(AdapterError::Io(e));
                        break;
                    }
                }
            }
        };
        Ok(Box::pin(stream))
    }
}

fn parse_iso8601_ms(s: &str) -> Result<i64, AdapterError> {
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.timestamp_millis())
        .map_err(|e| AdapterError::Parse(format!("recordedAt {s:?}: {e}")))
}
