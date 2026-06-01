use async_trait::async_trait;
use futures_core::stream::BoxStream;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::frame::TelemetryFrame;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("parse: {0}")]
    Parse(String),
    #[error("source unavailable: {0}")]
    Unavailable(String),
    #[error("{0}")]
    Other(String),
}

pub type FrameStream = BoxStream<'static, Result<TelemetryFrame, AdapterError>>;

/// Source of `TelemetryFrame`s. Implementors own a connection (UDP socket,
/// shared-memory mapping, simulator state) and surface frames through a
/// cancellable stream.
///
/// # Error contract
///
/// - **Per-frame `Err` is transient.** The pump logs it at `warn` and keeps
///   driving the stream. Use this for malformed packets, recoverable parse
///   errors, or any condition the next frame can repair.
/// - **Terminal failure ends the stream.** Adapters that hit an unrecoverable
///   condition (socket closed, shared memory unmapped, source disconnected)
///   must end the stream by yielding no further items, so the pump exits
///   cleanly. Do not yield an `Err` when the intent is "stop".
/// - **`start()` failure is the only synchronous error path.** Bind failures,
///   handshake refusals, and missing-source conditions belong here so the
///   caller can surface them before the pump spins up.
#[async_trait]
pub trait TelemetryAdapter: Send {
    async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError>;
}
