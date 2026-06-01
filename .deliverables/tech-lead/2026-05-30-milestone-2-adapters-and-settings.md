# ADR: Milestone 2 - F1 25 / FH6 Adapters and Settings

- **ADR**: M2 (user-named file; supersedes nothing)
- **Date**: 2026-05-30
- **Status**: Proposed
- **Request**: Design module layout, adapter contract, settings storage, hot-swap orchestration, Tauri command surface, frontend settings UI, and test strategy for milestone 2 of Ultimate Telemetry.
- **Research**: `.deliverables/researcher/2026-05-30-f1-25-fh6-adapter-feasibility.md`

---

## Context and Problem Statement

Milestone 1 shipped a single hard-coded `SimAdapter` pumped to the webview via `spawn_adapter_pump` (`src-tauri/src/main.rs:62-71`, `src-tauri/src/pump.rs:15-46`). Milestone 2 adds two real UDP adapters (F1 25, FH6), a user-facing settings panel that hot-swaps adapters, and JSON persistence of those settings.

Forces in play:

- The `TelemetryAdapter` trait (`crates/telemetry-core/src/adapter.rs:19-24`) and the `FrameSink` boundary (`src-tauri/src/pump.rs:11-13`) are already the right grain - "extend what exists" is the default.
- The pump owns cancellation via `CancellationToken` already; the adapter's own `stop()` is currently best-effort (sim uses a `oneshot`). Hot-swap means the lifecycle now matters - we will stop and restart pumps at runtime, not just on app exit.
- UDP brings a new failure mode the sim does not have: `EADDRINUSE` and `WSAEACCES` at bind time. That failure must reach the user, not just `tracing::error!` and die silently as the pump does today (`pump.rs:24-28`).
- Research is done and authoritative on field mapping and parser strategy. This brief does not re-litigate it.

The question: how do we extend the existing grain to support N adapters with runtime selection and surface failures honestly, with the smallest possible blast radius on milestone 1 code?

---

## Considered Options (high level)

1. **Extend the grain.** Keep `telemetry-core` as the contract crate, add one new adapter crate per game (`telemetry-f1-25`, `telemetry-fh6`), introduce a `PumpController` in `src-tauri` that owns the swap lifecycle, add a `SettingsService` for persistence, and add a separate `telemetry://status` event channel. Minimal trait surface change (add a `start_with_cancel` variant - see Decision 2).
2. **Single `telemetry-adapters` crate** with `SimAdapter`, `F125Adapter`, `Fh6Adapter` as sibling modules behind one façade. Simpler dep graph; weaker test isolation; couples adapter compile time.
3. **Feature-flag adapters in `telemetry-core`.** Rejected outright: violates Pillar 2 (the contract crate must not depend on game-specific parsing) and forces an `--all-features` build for the desktop binary.

Decision 1 is the spine. Per-item decisions follow.

---

## Decision Outcome

### 1. Module layout

**Recommendation: one crate per adapter.** Add `crates/telemetry-f1-25` and `crates/telemetry-fh6` as workspace members alongside `crates/telemetry-sim`. Each depends only on `telemetry-core`. `src-tauri` depends on all three concrete adapter crates and selects at runtime.

**Rationale.** This is the grain `telemetry-sim` already established (`crates/telemetry-sim/Cargo.toml`). Test isolation is per-protocol (F1 packet fixtures stay out of FH6's `cargo test`). Compile-time isolation matters because the parser crates will pull in `bytemuck` / `binrw` / `nom` that `telemetry-sim` should never see. Future replay/iRacing/ACC adapters slot in as siblings without touching the contract crate. Follows Pillar 1 (Follow the Grain) and Pillar 2 (dependencies flow inward to `telemetry-core` only).

**Alternative rejected.** A single `telemetry-adapters` crate. It collapses the workspace graph but couples parser changes to every adapter's test run and would force a `pub mod` façade that re-exports per-game submodules - a passthrough that fails Pillar 3.

### 2. UDP socket ownership and the adapter contract

**Recommendation: extend the trait.** Replace today's `start(&mut self) -> BoxStream` (`adapter.rs:22`) with:

```rust
#[async_trait]
pub trait TelemetryAdapter: Send + Sync {
    fn source_id(&self) -> &'static str;
    async fn start(
        &mut self,
        cancel: CancellationToken,
    ) -> Result<BoxStream<'static, Result<TelemetryFrame, AdapterError>>, AdapterError>;
}
```

Two changes from today:

- `start` takes the `CancellationToken` so the adapter owns its own teardown (drops the socket when cancelled) instead of relying on the pump's outer `select!`. `stop()` is removed - cancellation is the one signal.
- The stream item becomes `Result<TelemetryFrame, AdapterError>`, allowing transient parse errors mid-stream to be logged or surfaced without killing the pump.

The socket is bound inside `start()`, not `new()`. Constructor builds a config object (`F125Config { bind_addr: SocketAddr }`); `start()` does the bind and returns a typed `AdapterError::Unavailable("bind 0.0.0.0:20777: address in use")` so the caller (PumpController) can present it to the user.

**Rationale.** Binding in `new()` would mean construction has side effects and can fail for a reason the user must see - a Pillar 5 violation. Putting the token in the trait makes cancellation part of the contract (Pillar 6 - failures and lifecycle are honestly named in the signature) instead of an outer wrapper that adapters can ignore. Result-typed stream items mean a malformed UDP datagram does not silently terminate the stream (today's `stream.next() -> None` is indistinguishable from EOF vs. fatal error - `pump.rs:34-37`).

**Alternative rejected.** Keep the trait as-is and rely on the pump's outer `CancellationToken` plus `Drop` on the socket. Works mechanically (when the spawned task is aborted, the `UdpSocket` drops and the OS releases the port) but leaves bind-failure surfacing dependent on whatever the adapter chooses to do in `start()`, and the existing `pump.rs:24-28` swallows the start error into a `tracing::error!`. We need the bind error to flow back to the IPC caller; cleanest path is a typed return.

### 3. Packet -> `TelemetryFrame` mapping

The full mapping tables are already authoritative in the research deliverable (sections "F1 25 - Field mapping" and "FH6 - Field mapping"). This ADR pins only the deltas the implementer must apply, not the table itself.

**F1 25.** Adapter emits one frame per Car Telemetry packet (highest cadence, 20-60 Hz), backfilling cached state from Motion / Motion Ex / Lap Data / Car Status. Required conversions:

- `speed_mps` = `m_speed` (kph u16) / 3.6
- `clutch` = `m_clutch` (u8 0..100) / 100.0
- `motion.accel_*` = `m_gForce*` (g) * 9.80665 (frame contract is m/s^2 per `Motion` field naming)
- Wheel arrays reordered `[RL,RR,FL,FR] -> [FL,FR,RL,RR]` (indices `[2,3,0,1]`)
- `session.last_lap_ms`: `m_lastLapTimeInMS == 0 => None`
- `fuel.fraction` = `m_fuelInTank / m_fuelCapacity` (both kg). Leave `capacity_l` and `used_l` as `None` for milestone 2 - the kg/L conversion is a research open question (deliverable section "Open questions") and milestone 2 should not invent a density constant. `fuel.capacity_l = None`, `fuel.used_l = None`.
- Unsupported in milestone 2 (set `None`): `wheels[*].tire_pressure_kpa` (not in spec at this layer), per-non-player `slip_*` (Motion Ex is player-only - hard limit).

**FH6.** Single 324-byte struct, one frame per packet at game framerate. Required conversions:

- `speed_mps` = `Speed` (already m/s, **pass through** - this is the only adapter where the frame's `speed_mps` matches the source unit directly)
- `throttle`/`brake`/`clutch` = `Accel`/`Brake`/`Clutch` (u8) / 255.0
- `steering` = `Steer` (i8) / 127.0
- `wheels[*].surface_temp_c` = (`TireTemp*` - 32) * 5/9 (source is Fahrenheit)
- `session.lap` = `LapNumber + 1` (source is 0-indexed)
- `session.lap_time_ms` / `last_lap_ms` = source seconds * 1000; `LastLap == 0.0 => None`
- `timestamp_ms` = `TimestampMS` (u32, wraps at ~49.7d - acceptable for v1; document)
- Unsupported in milestone 2 (set `None`): `wheels[*].brake_temp_c` (not emitted), `wheels[*].tire_pressure_kpa` (not emitted), `fuel.capacity_l`, `fuel.used_l`, `session.position`
- Slip ratio / slip angle: `wheels[*].slip_ratio = Some(TireSlipRatio*)` passed through with a known semantic mismatch (Forza-normalized, not SAE). Milestone 2 does NOT add a `slip_convention` tag to `TelemetryFrame` - that is a wire-format change with frontend blast radius, deferred to a later milestone. Document the mismatch in the FH6 adapter's module doc comment. `slip_angle` field does not exist on `WheelState` today; do not add it.

**Rationale.** This holds Pillar 4 (Design APIs for the Caller): unit conversions and reordering happen entirely inside each adapter, the webview-facing `TelemetryFrame` stays unit-stable. The `None` calls are deliberate honesty (Pillar 6) - "we do not have this data" is a valid contract state and is already how the frame shape works (`frame.rs:8`).

### 4. Settings model

**Recommendation: a `telemetry-settings` crate (no, see correction).** Correction: do NOT create a new crate for this. Settings are a `src-tauri` concern - the Settings type is the wire contract between Rust and the webview, and webview-facing types belong in the binary crate, not in a workspace library. Put it in `src-tauri/src/settings.rs`.

**Shape:**

```rust
// src-tauri/src/settings.rs
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub schema_version: u32,        // = 1; bump on breaking changes
    pub adapter: AdapterKind,
    pub udp_port: u16,              // ignored when adapter == Sim
    // future adapter-specific options live here as Option<T> nested structs
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f1_25: Option<F125Options>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fh6: Option<Fh6Options>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AdapterKind { Sim, F125, Fh6 }
```

`F125Options` and `Fh6Options` are empty structs in milestone 2 - they exist so future fields (bind interface, send-rate hint, slip convention toggle) can be added without bumping `schema_version` for purely additive changes. Both are `#[serde(default)]` so an older file deserialises cleanly.

**Storage.** Path = `app_config_dir().join("settings.json")` via `tauri::Manager::path()`. Write pattern: serialise to `settings.json.tmp` in the same directory, `fsync`, then `rename` over the target (atomic on Windows when source and target are on the same volume and the target exists - use `std::fs::rename` which maps to `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on Tauri's std). On read failure (missing file, parse error), log a warning and return `Settings::default()` (= Sim, port 20777); do not block app launch.

**Schema versioning.** `schema_version: 1` written today. On load, if `schema_version > KNOWN_VERSION`, refuse and fall back to default with a tracing warning (forward-compat). If `< KNOWN_VERSION`, run a migration chain (none exists yet; placeholder match arm).

**In-memory state.** Owned by a `SettingsService` struct: `pub struct SettingsService { path: PathBuf, current: RwLock<Settings> }`. Stored in Tauri state via `app.manage(Arc::new(settings_service))`. Commands borrow it via `State<'_, Arc<SettingsService>>`. The `RwLock` (use `tokio::sync::RwLock` since `apply_settings` is async and awaits file I/O while holding the write guard? - no, do file I/O first, then take the lock only for the swap; this lets us use `std::sync::RwLock` and keep things simple).

**Rationale.** A `SettingsService` is not a passthrough - it owns three policies: load-with-fallback, atomic write, and "is this a hot-swap-worthy change?" (used by Decision 5). That earns its existence (Pillar 3). Reusing the same serde struct on both sides of the IPC boundary is the standard Tauri pattern and avoids a duplicate DTO - same approach `TelemetryFrame` already uses (`frame.rs:3-5`).

**Alternative rejected.** Bare `Arc<RwLock<Settings>>` in `App.manage` with free functions for load/save. Works, but spreads the persistence policy across every command - the moment a second writer appears (e.g., a CLI flag override) the atomic-write logic gets re-invented or skipped.

### 5. Adapter swap / hot-restart

**Recommendation: introduce `PumpController` in `src-tauri/src/pump_controller.rs`.** It owns the current `CancellationToken` and `JoinHandle`, and exposes one method:

```rust
pub struct PumpController { /* runtime_handle, sink, current: Mutex<Option<RunningPump>> */ }
struct RunningPump { cancel: CancellationToken, handle: JoinHandle<()> }

impl PumpController {
    pub async fn apply(&self, settings: &Settings) -> Result<(), PumpError>;
    pub async fn shutdown(&self);  // called on RunEvent::ExitRequested
}
```

`apply` performs the sequence: cancel current token -> await handle with `PUMP_SHUTDOWN_TIMEOUT` -> construct new adapter from `settings` -> call `adapter.start(new_token).await?` once eagerly (to surface bind errors synchronously) -> hand the started stream to a new pump task (this requires a small refactor of `spawn_adapter_pump` to accept an already-started stream, or split it into `start_adapter(...) -> Result<Stream,_>` + `spawn_pump(stream, sink, cancel)`). Recommend the split - it cleanly separates the fallible step from the infallible loop.

**Error handling on bind failure.** `apply` returns `Err(PumpError::Start(...))`. The old pump is already stopped (we cancelled before starting the new one). **Do not auto-restart with previous settings** - that hides the user's intent. The `apply_settings` command propagates the error string to the webview, the controller's `current` slot is left empty, and a `telemetry://status` event is emitted with `{ state: "error", reason: "..." }`. The user re-edits settings and retries. This is honest (Pillar 6); silent fallback would mean the dropdown shows F1-25 while sim frames are actually streaming.

**Status channel.** Recommend a **separate `telemetry://status` event** rather than reusing `telemetry`.

```rust
// emitted whenever the pump state transitions
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase", tag = "state")]
enum PumpStatus {
    Starting { source: String },
    Running  { source: String },
    Stopped,
    Error    { source: Option<String>, reason: String },
}
```

**Rationale.** Mixing status into the `telemetry` channel forces the frontend's `TelemetryConnection` to type-discriminate every payload (`frame.rs` doesn't carry a `state` field - we'd be adding one or shipping a tagged envelope, either is a wire break). A separate event keeps `TelemetryFrame` pure data and lets the settings UI listen on its own channel without re-parsing every frame at 60 Hz. The capabilities file already grants `core:event:default` (`capabilities/default.json:8`) which covers any event name - no permission change needed for emitting `telemetry://status`. Tauri custom commands are app-level and likewise need no capability entry (capabilities gate plugin commands, not user-defined `#[tauri::command]`).

`PumpController` itself earns its keep (Pillar 3): it owns the cancel/await/swap protocol, the "synchronous bind-error surfacing" policy, and the status emission - none of which `main.rs` should be doing inline.

**Alternative rejected.** Inline the swap orchestration in `main.rs` (or in a free function in `pump.rs`). Fails Pillar 1: today the lifecycle code is ~10 lines of `setup` + `RunEvent::ExitRequested` (`main.rs:59-91`); adding swap, bind-error surfacing, status emission, and state guarding inline turns `main.rs` into a controller without a name. Better to name the thing.

### 6. Tauri command surface

```rust
#[tauri::command] async fn get_settings(s: State<'_, Arc<SettingsService>>) -> Settings;

#[tauri::command] async fn apply_settings(
    next: Settings,
    s: State<'_, Arc<SettingsService>>,
    c: State<'_, Arc<PumpController>>,
) -> Result<Settings, String>;
// Validates, persists, then calls controller.apply. Returns the persisted Settings.
// Error string is a human-readable bind/parse failure for the UI to show.

#[tauri::command] fn available_adapters() -> Vec<AdapterDescriptor>;
// Hardcoded at compile time; static list.

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AdapterDescriptor {
    pub kind: AdapterKind,
    pub display_name: &'static str,
    pub default_port: Option<u16>,   // None for Sim
    pub requires_port: bool,
}

#[tauri::command] fn pump_status(c: State<'_, Arc<PumpController>>) -> PumpStatus;
// One-shot read for UI re-hydration after a window reload, since events
// are fire-and-forget. Without this, a reload leaves the UI guessing.
```

**Permissions.** No capability changes required. App-defined `#[tauri::command]` functions are callable from any window in the same context by default in Tauri 2; `core:default` + `core:event:default` already in `capabilities/default.json` covers IPC invoke and event listen. Do **not** add an `fs:` plugin - file I/O for `settings.json` happens entirely on the Rust side from inside `SettingsService`, so the webview never touches the filesystem and no FS capability is needed.

**Rationale.** Four commands cover the entire surface: read settings, write settings (with side effect of restart), enumerate adapters for the dropdown, read current pump status (for hydration after reload). Designed for the caller (Pillar 4): the webview never sees a `JoinHandle`, never knows a file path, never imports `AdapterError`.

**Alternative rejected.** Separate `save_settings` and `restart_pump` commands. Lets the UI get out of sync (settings saved but not applied, or vice versa) - violates Pillar 6 (state has one owner; intent should be atomic).

### 7. Frontend settings UI

**Recommendation: modal triggered from the header.** New component at `web/src/lib/components/SettingsPanel.svelte`. Reuses the existing `.card` chrome and CSS tokens already used in `TelemetryDashboard.svelte` and surrounding components. Header gets a small gear button next to `<ConnectionStatus />` (`App.svelte:36-41`).

**State management.** New `SettingsStore` class in `web/src/lib/settings.svelte.ts` (mirroring the `TelemetryConnection` pattern - `connection.svelte.ts`). Do **not** fold into `TelemetryConnection`: the connection class is single-purpose (subscribe to the telemetry event stream, expose latest frame and status) and adding "edit my own configuration" to it conflates two responsibilities. Keep them peers.

```ts
// web/src/lib/settings.svelte.ts
export class SettingsStore {
  current = $state<Settings | null>(null);
  adapters = $state<AdapterDescriptor[]>([]);
  saving = $state(false);
  lastError = $state<string | null>(null);

  async load(): Promise<void>;                       // invoke get_settings + available_adapters
  async apply(next: Settings): Promise<void>;        // invoke apply_settings, update current on success
}
```

`TelemetryConnection` is extended (small change) to also subscribe to `telemetry://status` and expose `pumpStatus = $state<PumpStatus | null>(null)`. On status `Error`, `status` flips to `'error'`; on `Running`, `'open'`. The settings panel reads `connection.pumpStatus` for live source/reason display.

**First-load flow.** In `App.svelte`:

```svelte
<script lang="ts">
  const conn = new TelemetryConnection();
  const settings = new SettingsStore();

  $effect(() => {
    settings.load();             // get_settings + available_adapters + invoke('pump_status')
    return () => { conn.dispose(); settings.dispose?.(); };
  });
</script>
```

Telemetry subscription remains in `TelemetryConnection`'s constructor (unchanged behaviour - frames may flow before settings hydrate, which is fine; the UI just shows the live source).

**Rationale.** Modal beats side panel for v1 because settings are touched rarely and shouldn't compete with dashboard real estate; beats a route because the app is single-page and adding a router for one panel is over-engineering. Peer stores beat one mega-store because each has its own lifecycle (connection lives for the app session; settings load on mount and reload after `apply`). Both follow the grain established by `connection.svelte.ts`.

**Alternative rejected.** Embed settings state in `TelemetryConnection`. Coupling unrelated lifecycles, and the IPC commands invoked are different - keeping them apart preserves single-responsibility.

### 8. Testing strategy

**Recommendation: parser-first, with a `PacketSource` seam at the socket boundary.**

For UDP adapters:

- **Unit tests of the parser** with byte-literal fixtures. This is where 80% of confidence comes from and it needs no socket. Each adapter crate ships `tests/fixtures/*.bin` (a handful of captured or synthesised packets) and `tests/parse.rs` asserts the projected `TelemetryFrame`. No game required.
- **`PacketSource` trait** in each adapter crate (not in `telemetry-core` - it is an implementation detail, not part of the public adapter contract):

  ```rust
  #[async_trait]
  trait PacketSource: Send {
      async fn recv(&mut self) -> std::io::Result<Vec<u8>>;
  }
  ```

  Real impl wraps `tokio::net::UdpSocket`; test impl is `VecSource(VecDeque<Vec<u8>>)`. `F125Adapter::start` accepts the source via a private constructor used by tests (`F125Adapter::with_source(source)`) while the public `new(config)` builds a real socket.
- **One loopback integration test per adapter** (`tests/loopback.rs`): bind on an OS-assigned port (`127.0.0.1:0`), spawn the adapter against that port, fire canned bytes via a second `UdpSocket`, assert a frame emerges. This catches socket lifecycle and cancellation, which `PacketSource` fakes cannot.

**Settings.** `tests/settings_roundtrip.rs` in `src-tauri`: `tempfile::tempdir` + `SettingsService::new(path)` + write + reread + assert equality. Plus a schema-version forward-compat test (parse a JSON blob with an unknown extra field, assert it deserialises).

**PumpController.** `tests/pump_controller.rs` using a `MockAdapter` (mirror of `pump.rs::ScriptedAdapter` at `pump.rs:80-110`): call `apply(settings_a)`, observe frames, call `apply(settings_b)`, assert the first pump's `JoinHandle` completed and frames from b are flowing. One additional test where `start()` returns `Err(Unavailable(...))` and asserts `apply` returns `Err`, `current` is `None`, and a `PumpStatus::Error` was published to a captured sink.

**Rationale.** The `PacketSource` seam keeps parser logic pure (Pillar 5: no socket in the unit test path) without forcing every test to bind a real port. The single loopback test per adapter covers the integration risk that pure fakes can't (`SO_REUSEADDR`, cancel-drops-socket, partial-packet behaviour) at one-test-per-adapter cost. Beats either-or: pure fakes miss the lifecycle; loopback-only is slow and flaky in CI.

**Alternative rejected.** Loopback-only (no seam). Acceptable for a one-protocol prototype; bad for milestone 2 because adding parser tests then requires bind permissions in every test run and CI gets flaky on ports.

### 9. Migration impact

**`TelemetryAdapter` trait changes** (per Decision 2):

- Remove `stop()`. Add `CancellationToken` parameter to `start`. Change stream item to `Result<TelemetryFrame, AdapterError>`.
- Breaks:
  - `crates/telemetry-sim/src/lib.rs:85-135` (entire `impl` block) - rewrite to honour the cancel token internally, drop the `stop_tx` oneshot.
  - `src-tauri/src/pump.rs:15-46` - `spawn_adapter_pump` signature changes: the adapter is already started by `PumpController` (per Decision 5), so the split-out `spawn_pump(stream, sink, cancel)` becomes infallible at spawn time. The existing test scaffolding in `pump.rs:48-197` is preserved with minimal edits to the `ScriptedAdapter` impl (drop `stop`, accept cancel).
  - All call sites of `adapter.stop()` (none outside `pump.rs:41-43`).

**`FrameSink` changes for status:** none. `FrameSink` stays single-purpose (emit a `TelemetryFrame`). Status emission is a separate concern handled by `PumpController` directly via the `AppHandle`. Trying to overload `FrameSink` with a status method would couple two unrelated lifecycles and force every test sink to stub status handling.

Blast radius summary: 1 trait, 1 adapter rewrite (~50 lines of churn in `telemetry-sim`), 1 pump split (~30 lines), 0 frame schema changes, 0 webview wire-format changes.

### 10. Out of scope - confirmations

Confirmed **out of scope** for milestone 2:

- Lap analytics, sector splits, telemetry persistence to disk, replay capture
- Multi-window
- Slip convention tagging on `TelemetryFrame` (deferred; document the Forza mismatch in adapter doc comments)
- Fuel kg->L conversion for F1 (open research question; emit `capacity_l`/`used_l` as `None`)
- Multi-car (F1 22-car telemetry) - emit player-only
- PS5 FH6 support (waiting on Turn 10)

Recommended **in scope, small addition**: a "Stopped" idle state. After a bind failure, the pump is genuinely off. The status event already handles this (`PumpStatus::Stopped` / `Error`). No timer-based auto-reconnect - that is silent recovery and obscures the failure (Pillar 6). The user clicks Apply again. Auto-reconnect deferred.

### Consequences

- **Good, because** the contract crate (`telemetry-core`) stays game-agnostic and the workspace dep graph remains a strict DAG with no game-specific code in the core.
- **Good, because** bind errors and parse errors are now typed and surfaced to the user via `apply_settings`' `Result` and the `telemetry://status` event - failure modes are part of the contract.
- **Good, because** `PumpController` and `SettingsService` each hold exactly one named policy, so future adapters and future settings fields plug in without rewriting `main.rs`.
- **Good, because** the parser-first test strategy gives fast, deterministic unit coverage without binding sockets, and one loopback test per adapter still exercises the socket lifecycle.
- **Bad, because** the `TelemetryAdapter` trait change is a breaking change to `telemetry-sim` and the pump - milestone 1 code does not survive untouched. The blast radius is small (~80 lines) but it is real.
- **Bad, because** introducing a second event channel (`telemetry://status`) is a wire-format expansion the frontend must learn. Mitigated by hiding it inside `TelemetryConnection`.
- **Bad, because** the FH6 slip-ratio semantic mismatch ships uncovered by a `slip_convention` tag. Downstream code that averages F1 and FH6 slip will produce nonsense. Documented in the adapter; revisit when analytics arrives.
- **Neutral, because** Tauri capabilities do not change - `core:default` + `core:event:default` is enough for both custom commands and additional event names.

### Pillar risks worth flagging

- **Pillar 6 (Honest Contracts) - at RISK on slip semantics.** FH6 emits Forza-normalised slip into `wheels[*].slip_ratio`, the same field F1 uses for SAE slip. The fix (a `slip_convention` tag on the frame) is deferred to keep milestone 2 scope tight. Revisit trigger: the first analytics or comparison feature that consumes `slip_ratio` across sources.
- **Pillar 5 (Atomic Predictability) - NEW PATTERN at the controller.** `PumpController.apply` is a deliberately impure orchestrator at the edge: it cancels tasks, awaits handles, binds sockets, persists files, and emits events. Concentrating those side effects in one named place is the point. Adapters and the parser core stay pure.

### Confirmation

Testable assertions a reviewer / CI can run:

- `cargo test -p telemetry-f1-25 --test parse` and `-p telemetry-fh6 --test parse` pass against shipped fixtures.
- `cargo test -p ultimate-telemetry-app --test settings_roundtrip` passes.
- `cargo test -p ultimate-telemetry-app --test pump_controller` passes (swap + bind-error scenarios).
- Dependency direction check: `cargo tree -p telemetry-core` shows no game-specific dep; `cargo tree -p telemetry-f1-25` and `-p telemetry-fh6` show no dep on each other or on `telemetry-sim`.

---

## Implementation order (independent, each leaves the system valid)

1. **Trait change in `telemetry-core`** + rewrite `telemetry-sim` to match + update `pump.rs` and its tests. App still runs with sim only. Ship.
2. **`SettingsService` + `Settings` type + persistence** + `get_settings`/`apply_settings` commands wired but `apply_settings` only stores (does not restart). App still runs; settings file is created on first launch.
3. **`PumpController`** owning the lifecycle, replacing the inline `setup`/`ExitRequested` block in `main.rs`. `apply_settings` now restarts. Adapter set is still `{ Sim }`. App still runs.
4. **`telemetry-f1-25` crate** with parser, `PacketSource` seam, fixtures, loopback test. Add `AdapterKind::F125` to the controller's match. Ship.
5. **`telemetry-fh6` crate** similarly. Ship.
6. **`SettingsPanel.svelte` + `SettingsStore`** + gear button in header + `telemetry://status` subscription in `TelemetryConnection` + `pump_status` hydration command. Ship.

Each step leaves the app launching and emitting frames; no step requires the next to land first.

## Open Questions

1. **Fuel units in `TelemetryFrame`.** Current `Fuel { capacity_l, used_l }` is named in litres but F1's source unit is kg. Decision 3 emits `None` for both to avoid inventing a density constant. Confirm this is acceptable for milestone 2, or specify the conversion factor to use.
2. **Slip-convention tag deferral.** Confirm that shipping FH6 with Forza-normalised values in `slip_ratio` (no tagging) is acceptable for milestone 2, with the gap documented but not enforced in code.
3. **Telemetry pause on adapter error.** After `apply_settings` fails (bind error), pump is fully stopped. Should the previous adapter restart automatically as a recovery, or stay off until the user retries? Recommendation: stay off (honest failure). Confirm.
4. **`pump_status` command necessity.** Only matters if the window can reload (devtools, future hot-reload). If the production webview never reloads in normal usage, this command can be cut. Recommend keeping it - cheap and removes a class of "stale UI after reload" bugs.

## More Information

- Research: `.deliverables/researcher/2026-05-30-f1-25-fh6-adapter-feasibility.md` - authoritative for all packet-level claims and field mappings in Decision 3.
- Existing pump / sink shape: `src-tauri/src/pump.rs:11-46`.
- Existing trait: `crates/telemetry-core/src/adapter.rs:19-24`.
- Existing wire schema: `crates/telemetry-core/src/frame.rs:3-114`.
- Frontend connection pattern to mirror: `web/src/lib/connection.svelte.ts`.
