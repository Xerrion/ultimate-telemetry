//! Forza Horizon 6 UDP telemetry adapter.
//!
//! Binds the configured UDP port, decodes the fixed 324-byte FH6 "Data Out"
//! datagram (sled + Horizon Dash extension), and emits one `TelemetryFrame`
//! per packet tagged with `SlipConvention::ForzaNormalized` so consumers
//! never silently average Forza-normalised slip with SAE slip.

mod adapter;
mod parser;
mod source;

pub use adapter::Fh6Adapter;

/// Source identifier carried on every emitted frame.
pub const SOURCE_ID: &str = "fh6";
