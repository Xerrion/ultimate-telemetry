//! NDJSON file-format types for recorded telemetry sessions.
//!
//! These types are the canonical wire format. The recorder (lives in
//! `src-tauri`, lands in Phase R2) writes them line-by-line as NDJSON;
//! [`crate::ReplayAdapter`] reads them back. They are kept in their own
//! module so the recorder can import them without dragging the adapter's
//! `tokio`-based streaming machinery into the host binary.
//!
//! On-wire shape: one JSON object per line, the first line is a header,
//! every subsequent line is either `frame` or `error`. The discriminant
//! is the `kind` field, flattened onto the object via `#[serde(tag)]`.

use serde::{Deserialize, Serialize};
use telemetry_core::{SlipConvention, TelemetryFrame};

/// On-disk replay-file schema version. Bumped when the wire format changes
/// in a way readers cannot tolerate; mismatched files are refused at
/// `ReplayAdapter::start` with a clear error rather than upgraded.
pub const REPLAY_SCHEMA_VERSION: u32 = 1;

/// Discriminated union of every record that may appear in a replay file.
/// `serde`'s `tag = "kind"` flattens the variant tag into the same JSON
/// object as the inner struct, so the on-wire shape is
/// `{"kind":"header", "schemaVersion": ...}` not `{"header": {...}}`.
//
// `Frame` is the dominant variant by size (carries a full TelemetryFrame
// with optional motion/wheels/session/position blocks). Boxing would
// cost one heap allocation per parsed line on the replay hot path while
// the enum itself is only ever held transiently - one value at a time on
// the reader stack. The size disparity is intentional, not a smell.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ReplayRecord {
    Header(ReplayHeader),
    Frame(ReplayFrame),
    Error(ReplayError),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayHeader {
    pub schema_version: u32,
    /// UUID v4 issued by the recorder; two recordings started within the
    /// same wall-clock second remain distinguishable by id.
    pub recording_id: String,
    /// ISO-8601 UTC of when the recording started.
    pub recorded_at: String,
    pub app: AppInfo,
    pub adapter: RecordedAdapter,
    /// Header copy of the slip convention for fast file-picker metadata;
    /// the authoritative value still lives on every per-frame
    /// `TelemetryFrame.slipConvention`.
    pub slip_convention: SlipConvention,
    /// First observed frame's `source` field, propagated into the header so
    /// the file-picker can show it without scanning the body.
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordedAdapter {
    /// Adapter discriminant slug, matching `AdapterKind` camelCase
    /// serialisation (`sim`, `f125`, `fh6`).
    pub kind: String,
    pub udp_port: u16,
    /// Opaque adapter-specific options block. Replay does not interpret it;
    /// the settings panel uses it for read-only display.
    pub options: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayFrame {
    /// Wall-clock at the moment the pump observed the frame. Authoritative
    /// pacing source during replay - emitted intentionally rather than
    /// inferred from line position so two recordings can be compared by
    /// scanning timestamps.
    pub recorded_at: String,
    pub frame: TelemetryFrame,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayError {
    pub recorded_at: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use telemetry_core::TelemetryFrame;

    fn empty_frame() -> TelemetryFrame {
        TelemetryFrame {
            source: "sim".into(),
            timestamp_ms: 1_748_615_728_428,
            slip_convention: SlipConvention::Sim,
            speed_mps: Some(40.0),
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

    fn sample_header() -> ReplayHeader {
        ReplayHeader {
            schema_version: REPLAY_SCHEMA_VERSION,
            recording_id: "7c6f3e5d-1111-2222-3333-444455556666".into(),
            recorded_at: "2026-05-30T14:22:08.412Z".into(),
            app: AppInfo {
                name: "ultimate-telemetry".into(),
                version: "0.4.0".into(),
            },
            adapter: RecordedAdapter {
                kind: "sim".into(),
                udp_port: 0,
                options: serde_json::json!({}),
            },
            slip_convention: SlipConvention::Sim,
            source: "sim".into(),
        }
    }

    #[test]
    fn header_round_trips_through_serde() {
        let h = sample_header();
        let raw = serde_json::to_string(&ReplayRecord::Header(h.clone())).unwrap();
        let back: ReplayRecord = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, ReplayRecord::Header(h));
    }

    #[test]
    fn frame_record_round_trips_with_full_telemetry_frame() {
        let f = ReplayFrame {
            recorded_at: "2026-05-30T14:22:08.428Z".into(),
            frame: empty_frame(),
        };
        let raw = serde_json::to_string(&ReplayRecord::Frame(f.clone())).unwrap();
        let back: ReplayRecord = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, ReplayRecord::Frame(f));
    }

    #[test]
    fn error_record_round_trips() {
        let e = ReplayError {
            recorded_at: "2026-05-30T14:22:38.001Z".into(),
            message: "adapter: source unavailable: socket recv failed".into(),
        };
        let raw = serde_json::to_string(&ReplayRecord::Error(e.clone())).unwrap();
        let back: ReplayRecord = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, ReplayRecord::Error(e));
    }

    #[test]
    fn record_enum_distinguishes_kinds_on_wire() {
        // Pins the on-disk discriminant string so a future serde rename
        // cannot silently shift the format.
        let raw = serde_json::to_string(&ReplayRecord::Header(sample_header())).unwrap();
        assert!(
            raw.contains(r#""kind":"header""#),
            "header discriminant missing: {raw}"
        );
        let raw = serde_json::to_string(&ReplayRecord::Frame(ReplayFrame {
            recorded_at: "now".into(),
            frame: empty_frame(),
        }))
        .unwrap();
        assert!(
            raw.contains(r#""kind":"frame""#),
            "frame discriminant missing: {raw}"
        );
        let raw = serde_json::to_string(&ReplayRecord::Error(ReplayError {
            recorded_at: "now".into(),
            message: "x".into(),
        }))
        .unwrap();
        assert!(
            raw.contains(r#""kind":"error""#),
            "error discriminant missing: {raw}"
        );
    }
}
