# Phase R: Session Recording + Replay

- **ADR**: 0002
- **Date**: 2026-05-30
- **Status**: Proposed
- **Request**: Design the recording sink, replay adapter, and topbar controls for capturing the live telemetry frame stream to disk and replaying it back through the existing adapter contract.

## Context and Problem Statement

`PumpController` owns a single-consumer `FrameStream` per adapter and forwards items to one `FrameSink` (the Tauri `telemetry://frame` emitter). Phase R adds two new responsibilities to that pipeline:

1. Capture every emitted frame to disk while the live adapter runs.
2. Re-emit a recorded session through the same `TelemetryAdapter` trait, so every downstream consumer (pump, sinks, frontend) is unchanged.

The constraints we are designing inside:

- `FrameStream` is single-consumer (`BoxStream`, not a broadcast). Splitting it requires an explicit fan-out at the consumer.
- Adapters cancel through a `CancellationToken`; there is no `stop()` method. Replay must follow the same contract.
- `PumpController::apply` is the only state-transition point; it serializes via an async control mutex. Recording lifecycle must compose with `apply`, not race it.
- `AdapterError` items inside the stream are transient by contract; terminal failure ends the stream by yielding `None`. Recording must honor both shapes.
- Settings persist under `app_config_dir()/settings.json` with `schema_version: u32 = 1` today. The existing schema-mismatch policy backs up and writes defaults - it is a hard reset, not a structured migration.
- `PumpStatus` is a 4-variant discriminated union on the wire (`{kind: 'stopped' | 'starting' | 'running' | 'error'}`). Folding recording state in would Cartesian-product the variants.

The grain to extend: the adapter trait, the `FrameSink` trait, and the existing pattern of per-adapter crates with the host owning lifecycle.

## Considered Options

**File format**

- **NDJSON envelope (chosen).** One JSON object per line: a header line followed by frame lines. ~600 B/frame at 60 Hz -> ~2 MB/min, ~120 MB/h. Greppable, diff-able, recoverable after truncation (last partial line discarded), serializable with the same `serde_json` already in the tree. Cost: 3-4x the size of a binary format.
- **`postcard` binary.** ~150 B/frame, ~30 MB/h. Faster, smaller. Cost: opaque to inspection, new dependency in `telemetry-core`, custom recovery code for mid-write truncation, every test fixture becomes a binary blob in git.
- **SQLite.** Random-access seek/scrub for free. Cost: massive overkill for a phase that explicitly defers scrub; embeds a new heavy dependency; ties file format to a query engine.

**Fan-out point**

- **In-pump tee (chosen).** `spawn_pump` takes an additional `Option<Arc<dyn FrameSink>>` recording sink and emits to it before the live sink on each `Ok(frame)`. Single stream consumer preserved. Recorder also sees `Err(_)` items because it is invoked from inside the `match`.
- **`tokio::sync::broadcast` from pump.** Decouples consumers. Cost: introduces a parallel channel the pump did not need; slow recorder either blocks the live sink or drops frames invisibly; recorder cannot observe `AdapterError`.
- **Subscribe to `telemetry://frame` event channel.** Maximum decoupling. Cost: deserialize what we just serialized; no backpressure path; cannot see `AdapterError`; couples backend recording to the Tauri event bus being healthy.

**Recording lifecycle on adapter switch**

- **End-and-start (chosen).** `apply()` ends the current recording file before cancelling the old pump; if `autoRecord` is set and the new adapter is not `Replay`, opens a new file after the new pump reaches `Running`.
- **Continue same file across adapters.** Cost: a single file would mix `slipConvention` and source-specific session signals, making replay incoherent. Replay needs one adapter context per file.
- **Stop recording entirely.** Surprising; user clicks Apply expecting their session preference to survive.

**Pump error mid-recording**

- **Terminal error envelope + close (chosen).** On `Some(Err(e))` from the live stream, recorder writes one `{"kind":"error", "recordedAt": ..., "message": "..."}` line and closes the file. Matches the contract that an `AdapterError` may be transient but recording past it would silently splice non-contiguous segments.
- Write-and-continue. Cost: replay would see a gap of unknown duration with no signal.
- Drop the error silently. Cost: violates Honest Contracts; recordings would lie about completeness.

**Replay EOF**

- **Terminate the stream (chosen).** Yield `None`. Pump exits cleanly; status sink emits whatever the controller's normal end-of-stream path produces. Matches the trait contract that "stop" is end-of-stream, not `Err`.
- Loop. Useful for demos but surprising; defer to Phase R+1.
- Emit `AdapterError`. Misuses the transient-error contract.

**Crate layout**

- **New `telemetry-replay` crate + recorder in `src-tauri` (chosen).** Replay is an adapter; it belongs in a sibling crate next to `telemetry-sim`/`telemetry-f1-25`/`telemetry-fh6`. The file-format types live there and the recorder in `src-tauri/src/recorder.rs` imports them. The recorder genuinely needs `tauri::AppHandle` (event emission) and the settings dir; pushing it into a crate would force those dependencies inward.
- All in `telemetry-core`. Cost: pulls file I/O and the format crate into the trait crate every consumer depends on.
- All in `src-tauri`. Cost: replay adapter cannot be reused by integration tests outside the Tauri host without dragging Tauri in.

## Decision Outcome

We chose **NDJSON envelope + in-pump tee + new `telemetry-replay` crate + separate `recording://status` channel** over the binary/broadcast/folded-status alternatives because we accept ~4x disk usage and one extra event channel in exchange for: a debuggable greppable on-disk format, a fan-out that preserves the single-consumer stream and surfaces `AdapterError` to the recorder, and a recording state machine that does not deform the existing `PumpStatus` enum.

### Data flow

```
                                    +-------------------+
                                    | TelemetryAdapter  |  (Sim | F125 | Fh6 | Replay)
                                    +---------+---------+
                                              | FrameStream (single consumer)
                                              v
                              +---------------+----------------+
                              |          spawn_pump            |
                              |  loop { select { cancel, next }|
                              |                                |
                              |  Ok(frame)  -> recorder.emit() |---> sessions/*.ndjson
                              |             -> live_sink.emit()|---> telemetry://frame
                              |  Err(e)     -> recorder.error()|     (closes file)
                              |             -> tracing::warn   |
                              |  None       -> recorder.close()|
                              |             -> break           |
                              +--------------------------------+

       Recorder lifecycle (separate from pump lifecycle):
          PumpController::apply()  --(adapter swap)--> Recorder::rotate_or_stop()
          start_recording cmd       --> Recorder::start()  --> recording://status {recording}
          stop_recording cmd        --> Recorder::stop()   --> recording://status {idle}
          ExitRequested             --> Recorder::stop()   then PumpController::shutdown()
```

### File format

The file is NDJSON. Every line is exactly one JSON object. The first line is a header; all subsequent lines are either `frame` or `error` records. The reader tolerates a trailing partial line (last line is discarded if it fails to parse as JSON).

Worked example (`2026-05-30T14-22-08Z-sim.ndjson`, three lines elided for brevity):

```
{"kind":"header","schemaVersion":1,"recordingId":"7c6f3e5d-...","recordedAt":"2026-05-30T14:22:08.412Z","app":{"name":"ultimate-telemetry","version":"0.4.0"},"adapter":{"kind":"sim","udpPort":0,"options":{}},"slipConvention":"sim","source":"sim"}
{"kind":"frame","recordedAt":"2026-05-30T14:22:08.428Z","frame":{"source":"sim","timestampMs":1748615728428,"slipConvention":"sim","speedMps":40.0,"rpm":2800.0,"maxRpm":8000.0,"gear":2,"throttle":0.6,"brake":0.0,"clutch":0.0,"steering":0.0}}
{"kind":"frame","recordedAt":"2026-05-30T14:22:08.444Z","frame":{"source":"sim","timestampMs":1748615728444,"slipConvention":"sim","speedMps":40.4,"rpm":2810.0,"maxRpm":8000.0,"gear":2,"throttle":0.61,"brake":0.0,"clutch":0.0,"steering":0.01}}
{"kind":"error","recordedAt":"2026-05-30T14:22:38.001Z","message":"adapter: source unavailable: socket recv failed"}
```

Notes:
- `recordedAt` lives in the envelope, not derived from line position. Wall-clock at the moment the pump observed the frame. Authoritative pacing source for replay.
- `frame.timestampMs` is the adapter's own timestamp and is preserved verbatim - replay emits frames with their original `timestampMs` so consumers that diff timestamps see the original cadence.
- `slipConvention` is duplicated in header (for fast file-picker metadata) and per-frame (already present in `TelemetryFrame`). The header value is informational; the frame value is authoritative.
- Header `adapter.options` carries the adapter-specific options block (`F125Options`, `Fh6Options`) so the settings panel can auto-fill it read-only when a replay file is selected.
- `recordingId` is a UUID v4 so two recordings started within the same second remain distinguishable.

### Storage layout

```
{app_config_dir}/                                <- dev.lasse.ultimate-telemetry
  settings.json
  sessions/
    2026-05-30T14-22-08Z-sim.ndjson
    2026-05-30T15-01-44Z-f125.ndjson
    2026-05-30T15-47-19Z-fh6.ndjson
```

ISO-8601 UTC with colons replaced by hyphens (Windows-safe). Adapter slug from `AdapterKind` camelCase serialization (`sim`, `f125`, `fh6`). Replay sessions are never recorded - the recorder hard-rejects `AdapterKind::Replay` regardless of `autoRecord`.

### Rust API

**`crates/telemetry-replay/src/format.rs`** - file-format types, shared between recorder and reader:

```rust
use serde::{Deserialize, Serialize};
use telemetry_core::{SlipConvention, TelemetryFrame};

pub const REPLAY_SCHEMA_VERSION: u32 = 1;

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
    pub recording_id: String,           // UUID v4
    pub recorded_at: String,            // ISO-8601 UTC, start of recording
    pub app: AppInfo,
    pub adapter: RecordedAdapter,
    pub slip_convention: SlipConvention,
    pub source: String,                 // first frame's source field
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordedAdapter {
    pub kind: String,                   // "sim" | "f125" | "fh6"
    pub udp_port: u16,
    pub options: serde_json::Value,     // opaque adapter options block
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayFrame {
    pub recorded_at: String,            // ISO-8601 UTC of pump observation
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
pub struct AppInfo { pub name: String, pub version: String }
```

**`crates/telemetry-replay/src/lib.rs`** - replay adapter:

```rust
use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use telemetry_core::{AdapterError, FrameStream, TelemetryAdapter};
use tokio_util::sync::CancellationToken;

pub mod format;
pub use format::{ReplayHeader, ReplayRecord, REPLAY_SCHEMA_VERSION};

/// Maximum sleep between two consecutive frames during replay. Recordings
/// that captured a long pause (pit, menu) would otherwise stall the pump
/// for that real-world duration. Five seconds is long enough to feel like
/// a pause, short enough to not look hung.
pub const MAX_INTER_FRAME_GAP: Duration = Duration::from_secs(5);

pub struct ReplayAdapter {
    path: PathBuf,
}

impl ReplayAdapter {
    pub const SOURCE_ID: &'static str = "replay";
    pub fn new(path: PathBuf) -> Self { Self { path } }

    /// Read just the header line. Cheap (single line) and used by the
    /// `inspect_replay_file` Tauri command to populate the settings panel.
    pub fn read_header(path: &std::path::Path) -> Result<ReplayHeader, ReplayReadError> { /* ... */ }
}

#[async_trait]
impl TelemetryAdapter for ReplayAdapter {
    async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError> {
        // Open file, parse header, return a stream that paces frames via
        // tokio::time::sleep_until using inter-`recordedAt` deltas clamped
        // to MAX_INTER_FRAME_GAP. EOF -> None. Cancel honored at sleep
        // and read points.
        // ...
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReplayReadError {
    #[error("io: {0}")] Io(#[from] std::io::Error),
    #[error("parse: {0}")] Parse(String),
    #[error("missing header line")] MissingHeader,
    #[error("schema mismatch: file={found}, supported={supported}")]
    SchemaMismatch { found: u32, supported: u32 },
}
```

**`src-tauri/src/recorder.rs`** - the recording sink. Lives in the host because it needs the settings dir and the Tauri event handle. Imports format types from `telemetry-replay`:

```rust
use std::path::PathBuf;
use std::sync::Arc;

use telemetry_core::TelemetryFrame;
use telemetry_replay::format::{ReplayHeader, RecordedAdapter};

use crate::pump::FrameSink;
use crate::settings::Settings;

/// State machine: `Idle` <-> `Recording { path, file, started_at, bytes_written }`.
/// Owns the file handle and a background writer task fed via bounded mpsc.
pub struct Recorder {
    inner: tokio::sync::Mutex<RecorderInner>,
    sessions_dir: PathBuf,
    status_sink: Arc<dyn RecordingStatusSink>,
    app_version: &'static str,
}

pub trait RecordingStatusSink: Send + Sync + 'static {
    fn emit(&self, status: &RecordingStatus);
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RecordingStatus {
    Idle,
    Recording { path: String, started_at: String, bytes_written: u64 },
}

impl Recorder {
    pub fn new(sessions_dir: PathBuf, status_sink: Arc<dyn RecordingStatusSink>, app_version: &'static str) -> Self { /* ... */ }

    /// Begin recording. No-op if already recording. Refuses if `settings.adapter`
    /// is `AdapterKind::Replay` (returns Err).
    pub async fn start(&self, settings: &Settings) -> Result<(), RecorderError> { /* ... */ }

    /// Stop and flush. No-op if idle. Always emits final Idle status.
    pub async fn stop(&self) -> Result<(), RecorderError> { /* ... */ }

    /// Snapshot for the `recording_status` Tauri command.
    pub fn current_status(&self) -> RecordingStatus { /* ... */ }

    /// Called by the pump task on each `Ok(frame)`. Cheap when idle.
    pub fn record_frame(&self, frame: &TelemetryFrame) { /* ... */ }

    /// Called by the pump task on `Some(Err(e))`. Writes a terminal error
    /// envelope line and stops the recording.
    pub fn record_error(&self, message: &str) { /* ... */ }
}

/// Adapter for plugging the recorder into `spawn_pump` as a frame sink.
/// The recorder's `record_frame` is invoked alongside the live sink inside
/// the pump's `Ok(frame)` arm; this `FrameSink` impl is a thin shim so the
/// pump signature stays `Arc<dyn FrameSink>`-shaped.
pub struct RecorderFrameSink(pub Arc<Recorder>);
impl FrameSink for RecorderFrameSink {
    fn emit(&self, frame: &TelemetryFrame) { self.0.record_frame(frame); }
}
```

**Pump integration.** `spawn_pump` grows one optional argument:

```rust
pub fn spawn_pump(
    mut stream: FrameStream,
    live_sink: Arc<dyn FrameSink>,
    recorder: Option<Arc<Recorder>>,
    cancel: CancellationToken,
) -> JoinHandle<()>
```

Inside the loop:

```rust
Some(Ok(frame)) => {
    if let Some(r) = recorder.as_ref() { r.record_frame(&frame); }
    live_sink.emit(&frame);
}
Some(Err(e)) => {
    if let Some(r) = recorder.as_ref() { r.record_error(&e.to_string()); }
    tracing::warn!(error = %e, "adapter frame error");
}
None => break,
```

**`default_adapter_factory`** gains a `Replay` arm:

```rust
AdapterKind::Replay => {
    let opts = settings.replay.as_ref()
        .ok_or_else(|| "Replay selected but no file chosen".to_string())?;
    Ok(Box::new(telemetry_replay::ReplayAdapter::new(opts.path.clone()))
        as Box<dyn TelemetryAdapter>)
}
```

**New Tauri commands** (`src-tauri/src/commands.rs`):

```rust
#[tauri::command]
pub async fn start_recording(state: State<'_, AppState>) -> Result<RecordingStatus, String>;

#[tauri::command]
pub async fn stop_recording(state: State<'_, AppState>) -> Result<RecordingStatus, String>;

#[tauri::command]
pub fn recording_status(state: State<'_, AppState>) -> RecordingStatus;

/// Reads just the header line of a replay file. Used by the settings panel
/// after the user picks a file, to display the recorded adapter and auto-fill
/// the read-only options block.
#[tauri::command]
pub fn inspect_replay_file(path: String) -> Result<ReplayHeader, String>;
```

**`PumpController::apply`** gains one obligation: before cancelling the old pump, call `recorder.stop().await`. After the new pump reaches `Running`, if `settings.auto_record && settings.adapter != Replay`, call `recorder.start(settings).await` (failures here log but do not fail the apply - recording is an aux concern, the pump succeeded).

### Settings schema

`SETTINGS_SCHEMA_VERSION` bumps `1 -> 2`. Existing schema-mismatch policy backs up the old file as `settings.json.v1.bak` and writes defaults. This is a **hard reset** of user preferences (port, log-packets choice, adapter selection); we accept it because (a) the app is pre-1.0, (b) the only persisted state is small and quick to reconfigure, and (c) writing a structured migration adds code we will need to maintain for every future bump and the existing tests already pin the backup behavior.

New `Settings` shape:

```rust
pub const SETTINGS_SCHEMA_VERSION: u32 = 2;

pub enum AdapterKind { Sim, F125, Fh6, Replay }

pub struct Settings {
    pub schema_version: u32,
    pub adapter: AdapterKind,
    pub udp_port: u16,
    pub log_packets: bool,
    pub auto_record: bool,                     // new, default false
    #[serde(skip_serializing_if = "Option::is_none")]
    pub f1_25: Option<F125Options>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fh6: Option<Fh6Options>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay: Option<ReplayOptions>,         // new
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplayOptions { pub path: PathBuf }
```

`AdapterKind::Replay` is always present in `available_adapters()`. When selected but `replay.path` is unset, `apply` returns `Err("Replay selected but no file chosen")` which surfaces on the status channel as `Error { message }` and the settings panel shows a file-picker.

### TypeScript surface

```ts
export type AdapterKind = 'sim' | 'f125' | 'fh6' | 'replay';

export interface ReplayOptions { path: string }

export interface Settings {
  schemaVersion: number;          // now 2
  adapter: AdapterKind;
  udpPort: number;
  logPackets: boolean;
  autoRecord: boolean;            // new
  f1_25?: F125Options | null;
  fh6?: Fh6Options | null;
  replay?: ReplayOptions | null;  // new
}

export type RecordingStatus =
  | { kind: 'idle' }
  | { kind: 'recording'; path: string; startedAt: string; bytesWritten: number };

export interface ReplayHeader {
  schemaVersion: number;
  recordingId: string;
  recordedAt: string;
  app: { name: string; version: string };
  adapter: { kind: string; udpPort: number; options: Record<string, unknown> };
  slipConvention: 'sim' | 'f1' | 'forzaNormalized';
  source: string;
}

// New event channel, parallel to 'telemetry://status':
const RECORDING_STATUS_EVENT = 'recording://status';
```

### Frontend wiring

- A new `RecordingStore` (sibling of `SettingsStore`) holds `status: RecordingStatus` and listens on `recording://status`. Bootstrap calls `invoke('recording_status')`. Separating it from `SettingsStore` keeps pump-settings concerns and recording concerns independently testable.
- **Topbar record button** renders only when `pumpStatus.kind === 'running' && settings.adapter !== 'replay'`. Click toggles `start_recording` / `stop_recording`. Disabled while a command is in flight.
- **Recording badge** sits beside the existing pump status pill: filename (basename only), elapsed time computed from `startedAt`, bytes-written formatted (MB). Hidden when `status.kind === 'idle'`.
- **Settings panel, Replay adapter selected**: file-picker invokes Tauri's dialog plugin; on selection, frontend calls `inspect_replay_file(path)` and renders the recorded adapter + options block as read-only context.
- **EmptyState, Replay adapter, no file**: copy is "Select a recording" / "Choose an .ndjson file from a previous session to replay it." rather than the live-source "Telemetry stopped" copy.
- **EmptyState, Replay adapter, file selected, before first frame**: existing "Telemetry starting" copy is fine.

### Failure paths

| Boundary | Failure mode | Owner | Strategy | Observable as |
| --- | --- | --- | --- | --- |
| Recorder writer task | Disk full / IO error during write | Recorder | Stop recording, emit `RecordingStatus::Idle`, log `tracing::error`, surface as `Err` on next `start_recording` if persistent | `recording://status` flips to `idle`; backend log |
| Recorder writer task | Bounded mpsc full (live pump faster than writer) | Recorder | Drop oldest queued frame with `tracing::warn` counter; pump never blocks | Periodic warn log; future enhancement: surface drop count in status |
| Replay adapter | Header parse failure / schema mismatch | ReplayAdapter | Return `AdapterError::Other(...)` from `start()` | `PumpStatus::Error { message }` |
| Replay adapter | Truncated tail line | ReplayAdapter | Discard last partial line, terminate stream cleanly | EOF; pump exits, status reverts via pump's normal end-of-stream path |
| App exit during active recording | Window close | `main.rs` `RunEvent::ExitRequested` | Call `recorder.stop().await` **before** `controller.shutdown().await`, both inside the existing `block_on(timeout(...))` | File closed atomically; no partial last line |

### Cross-cutting invariants

- **Recording independent of `logPackets`.** `logPackets` dumps raw pre-parse UDP bytes from the F1 25 / FH6 adapters to their own log files. Recording captures post-parse `TelemetryFrame`s. Different layers, different files, no interaction.
- **Replay never re-records.** Hard guard in `Recorder::start`. Tested.
- **One adapter context per file.** Enforced by the adapter-switch lifecycle: `apply()` always stops the current recording before swapping.

### Confirmation

- `cargo test --workspace --all-targets` includes the new `telemetry-replay` crate.
- `recorder::tests::recorder_refuses_replay_adapter` pins the guard.
- `pump_controller::tests::apply_stops_recording_before_swap` pins the lifecycle ordering.
- A round-trip integration test under `src-tauri/tests/` (or `crates/telemetry-replay/tests/`) writes N frames through the recorder, opens the file with the replay adapter, and asserts every emitted frame matches a recorded one bit-for-bit (modulo pacing).

### Consequences

- Good, because the file format is human-inspectable; debugging a bad recording reduces to `head -n 5 session.ndjson | jq`.
- Good, because the in-pump tee preserves the single-consumer stream contract and gives the recorder visibility into `AdapterError` items.
- Good, because the replay adapter slots into the existing trait with zero change to `PumpController`'s control flow - the same `apply -> start -> spawn_pump` path works.
- Good, because `RecordingStatus` is independent of `PumpStatus`; neither enum grows pathological combinations.
- Good, because the new `telemetry-replay` crate is reusable in pure-Rust integration tests without a Tauri runtime.
- Bad, because NDJSON is 3-4x larger than `postcard`. At 60 Hz a one-hour session is ~120 MB. Long-running unattended recordings can fill the disk; mitigated by `autoRecord: false` default and a future rotation/cap policy.
- Bad, because the schema bump triggers a hard reset of `settings.json`. Users lose `udp_port` and `log_packets` preferences on first launch with the new build. Documented in release notes.
- Bad, because the in-pump tee makes the pump task synchronously call into the recorder's `record_frame`. The recorder MUST keep that call non-blocking (push to bounded mpsc, never await disk). Tested with a synthetic slow-writer scenario.
- Neutral, because adding `Option<Arc<Recorder>>` to `spawn_pump` widens its signature; the alternative (a second `FrameSink` arg) is structurally identical and we chose the more specific type to make the intent obvious at call sites.

## Test plan

**`crates/telemetry-replay/src/format.rs`**
- `header_round_trips_through_serde`
- `frame_record_round_trips_with_full_telemetry_frame`
- `error_record_round_trips`
- `record_enum_distinguishes_kinds_on_wire` (asserts `{"kind":"header",...}` discriminant)

**`crates/telemetry-replay/src/lib.rs`** (replay adapter)
- `replay_emits_recorded_frames_in_order` (synthetic in-memory file, assert frame equality)
- `replay_paces_using_recorded_at_deltas` (use `tokio::time::pause()`; assert virtual time advanced by sum of deltas)
- `replay_clamps_long_gaps_to_max` (5h gap in file -> at most 5s sleep)
- `replay_eof_terminates_stream_cleanly` (None, not Err)
- `replay_honors_cancellation_mid_sleep`
- `replay_rejects_schema_mismatch_at_start`
- `replay_skips_trailing_partial_line`

**`src-tauri/src/recorder.rs`**
- `recorder_writes_header_on_start`
- `recorder_writes_frame_lines_in_order`
- `recorder_writes_terminal_error_and_closes_on_record_error`
- `recorder_stop_is_idempotent`
- `recorder_refuses_replay_adapter`
- `recorder_drops_frames_under_backpressure_does_not_block_caller`
- `recorder_emits_recording_status_transitions`

**`src-tauri/src/pump_controller.rs`** (lifecycle)
- `apply_stops_active_recording_before_adapter_swap`
- `apply_starts_recording_after_swap_when_auto_record_set`
- `apply_does_not_start_recording_when_new_adapter_is_replay`
- `shutdown_stops_recording_before_pump`

**`src-tauri/src/commands.rs`**
- `start_recording_command_returns_recording_status`
- `stop_recording_command_is_idempotent`
- `inspect_replay_file_returns_header`
- `inspect_replay_file_returns_error_on_bad_file`

**Frontend (`web/`)**
- `recording.svelte.test.ts`: store subscribes to `recording://status`, updates state; topbar button visibility logic against pump status + adapter combinations.
- `settings.svelte.test.ts` additions: schemaVersion 2 round-trip; `replay` field round-trip; `autoRecord` field round-trip.
- Component test for the topbar badge formatting (elapsed seconds, MB rendering).

**Committed fixtures** (`crates/telemetry-replay/fixtures/`)
- `sim-60-frames.ndjson` (1 second of sim, header + 60 frame lines)
- `f125-60-frames.ndjson` (canned F1 25 recording)
- `fh6-60-frames.ndjson` (canned Forza recording)
- `truncated-tail.ndjson` (header + 5 frames + partial 6th line) for the truncation-tolerance test
- `schema-v999.ndjson` (header with bogus schemaVersion) for the mismatch test

Generate them from a small `examples/record_fixtures.rs` binary so they can be regenerated when the format evolves.

## Migration note

`SETTINGS_SCHEMA_VERSION` goes from 1 to 2. Existing `SettingsService::load` policy renames `settings.json` to `settings.json.v1.bak` and writes defaults. On first run after this phase ships:

1. User's previous `settings.json` is preserved verbatim as `settings.json.v1.bak`.
2. New defaults are written: `adapter: Sim`, `udp_port: 20777`, `log_packets: false`, `auto_record: false`, no `replay`.
3. The `tracing::warn` already in `load()` surfaces this in logs.

Acceptable because (a) settings are small and quick to reconfigure, (b) the existing tests pin this behavior, and (c) a structured migration would add maintenance cost for every future bump. Document in the release notes.

## Risks

- **Disk fill from auto-record.** 60 Hz NDJSON is ~120 MB/h. `autoRecord` defaults to `false`. Future work: cap total sessions dir size, rotate oldest.
- **File corruption mid-write.** App crash leaves a partial trailing line. Reader tolerates it (discard partial last line); header is always written and `flush`+`sync_data` after every write would harden further at a perf cost - not done in this phase, accepted risk.
- **Clock drift during replay.** Pacing uses `tokio::time::sleep_until` with deltas from `recordedAt`. On systems where wall clock jumps mid-recording the deltas can be negative; replay treats negative or zero deltas as "emit immediately" and clamps the upper bound. Documented.
- **Replay across pump-controller restarts.** A replay stream that has been running for 3 minutes and the user clicks Apply on a different adapter: `apply()` cancels the replay's `CancellationToken`, the replay stream's `sleep_until` wakes early, the stream terminates cleanly. Already covered by the standard cancellation contract; new test confirms.
- **Replay file deleted while playing.** File handle stays open on Windows (delete-pending until close); on Unix the file remains readable via the open fd. Either way replay continues to EOF. Settings file still references a now-missing path; next `apply` with Replay surfaces an `Err` via the status channel.
- **Recorder mpsc backpressure under sustained slow disk.** Dropped-frame counter currently only goes to logs. If this becomes a real problem in the field, surface the counter in `RecordingStatus` and warn the user.

## Non-goals (explicitly out of scope for this phase)

- Scrub / seek controls (no random-access index; NDJSON is sequential).
- Variable playback speed (0.5x, 2x, etc.). Today: real-time only.
- In-app recording browser (list, preview, rename, delete sessions). User manages files in their OS file manager.
- Looping playback.
- Recording compression (gzip/zstd). Easy add later but unjustified complexity now.
- Recording rotation by size or count. Acceptable for a manual-default workflow; revisit if auto-record becomes the norm.
- Migration of replay file format between schema versions. Files declare their `schemaVersion`; mismatched files are refused with a clear error rather than upgraded.

## More Information

- Existing milestone-2 ADR: [./2026-05-30-milestone-2-adapters-and-settings.md](./2026-05-30-milestone-2-adapters-and-settings.md) for adapter-trait and settings-pipeline rationale this phase builds on.
- Tauri 2 file dialog plugin for the file-picker: `@tauri-apps/plugin-dialog`.
- `uuid` crate for `recordingId` generation.
- `chrono` (already in tree via Tauri) for ISO-8601 formatting.
