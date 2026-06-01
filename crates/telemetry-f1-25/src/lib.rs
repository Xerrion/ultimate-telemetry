//! F1 25 UDP telemetry adapter.
//!
//! Binds the configured UDP port, parses Codemasters/EA F1 25 datagrams
//! (packet IDs 0/1/2/6/7), and synthesizes one `TelemetryFrame` per Car
//! Telemetry packet with cached Motion / Lap Data / Car Status backfilled.

mod adapter;
mod parser;
mod source;

pub use adapter::F125Adapter;

/// Source identifier carried on every emitted frame.
pub const SOURCE_ID: &str = "f1-25";
