# ultimate-telemetry

A Tauri 2 desktop app for real-time racing-sim telemetry. A Rust backend ingests UDP telemetry from a running game (or a synthetic simulator), normalizes it into a common `TelemetryFrame`, and emits it over the Tauri event bridge into a bundled Svelte 5 WebView. The frontend renders a live dashboard - gauges, pedal traces, tire grids, track map, lap history, fuel state, g-force visualization, shift optimizer, and a settings panel for switching adapters at runtime. Everything ships as a single platform-native executable.

Three adapters are implemented: a **synthetic simulator** for development, **F1 25** (Codemasters/EA, UDP port 20777), and **Forza Horizon 6** (Playground Games, UDP port 5300). The adapter, port, and options are user-configurable via the in-app settings panel and persisted to disk.

---

## Table of contents

1. [Architecture](#-architecture)
2. [Prerequisites](#-prerequisites)
3. [Quickstart](#-quickstart)
4. [Game setup](#-game-setup)
5. [Settings and persistence](#-settings-and-persistence)
6. [Dashboard customization](#-dashboard-customization)
7. [Testing](#-testing)
8. [Project layout](#-project-layout)
9. [The TelemetryFrame contract](#-the-telemetryframe-contract)
10. [Adding a new adapter](#-adding-a-new-adapter)
11. [Status and roadmap](#-status-and-roadmap)

---

## 🏗 Architecture

The workspace contains four library crates, a Tauri 2 application crate, and a Svelte 5 frontend:

| Crate / directory | Role |
|---|---|
| `crates/telemetry-core` | `TelemetryFrame` schema, `TelemetryAdapter` trait, `AdapterError`, `SlipConvention` |
| `crates/telemetry-sim` | Synthetic adapter - generates plausible telemetry at a configurable tick rate |
| `crates/telemetry-f1-25` | F1 25 UDP adapter - parses Codemasters packets, projects to `TelemetryFrame` |
| `crates/telemetry-fh6` | Forza Horizon 6 UDP adapter - parses Data Out packets, projects to `TelemetryFrame` |
| `src-tauri/` | Tauri 2 desktop app - binary entry point, adapter pump, `PumpController`, `SettingsService`, Tauri commands |
| `web/` | Svelte 5 + Vite frontend (single-page, no SvelteKit router) |

### Data flow

```
Adapter (sim / F1 25 / FH6)
  │
  └─ FrameStream (Stream<Result<TelemetryFrame, AdapterError>>)
       │
       └─ spawn_pump (src-tauri/src/pump.rs)
            │
            └─ FrameSink::emit(&frame)
                 │
                 ├─ AppHandleSink: app.emit("telemetry", &frame)  [production]
                 │    │
                 │    └─ Tauri IPC bridge
                 │         │
                 │         └─ WebView (Svelte 5)
                 │              │
                 │              ├─ listen("telemetry", ...) in connection.svelte.ts
                 │              │    └─ latest = frame  (reactive state) → Dashboard widgets
                 │              │
                 │              └─ listen("telemetry://status", ...) → PumpStatus updates
                 │
                 └─ VecSink: collects to Vec<TelemetryFrame>  [tests]
```

There is no HTTP server, no WebSocket, no network port. The Rust pump emits Tauri events via `app.emit("telemetry", &frame)`, and the frontend subscribes via `@tauri-apps/api/event`'s `listen()`. Frame rate is driven by the upstream source - the sim ticks at 60 Hz, F1 25 at the game's configured UDP rate (typically 20-60 Hz), and FH6 at game framerate (60-120 Hz). There is no fixed tick-rate loop in the pump.

The `TelemetryFrame` JSON schema is the single contract between backend and frontend - all fields serialize as camelCase, and optional fields are omitted when `None`/`null`.

The `FrameSink` trait decouples the pump from the Tauri runtime: production uses `AppHandleSink` (emits real Tauri events), tests use `VecSink` (collects frames into a `Vec` for assertions).

### Event channels

| Event | Payload | Purpose |
|---|---|---|
| `telemetry` | `TelemetryFrame` | Per-frame telemetry data |
| `telemetry://status` | `PumpStatus` | Adapter lifecycle status (`stopped`, `starting`, `running`, `error`) |

`PumpStatus` is an internally-tagged enum with discriminator `kind`. The frontend subscribes to both channels independently in `connection.svelte.ts`.

---

## 📦 Prerequisites

- **Rust** toolchain (stable)
- **Bun** (frontend package manager)
- **Tauri CLI v2:** `cargo install tauri-cli --version "^2.0"`
- **Platform system dependencies** per [Tauri prerequisites](https://tauri.app/start/prerequisites/):
  - Windows: WebView2 (pre-installed on Windows 10/11)
  - Linux: `webkit2gtk` and related system libraries
  - macOS: Xcode Command Line Tools

---

## 🚀 Quickstart

1. Install frontend dependencies (once):

   ```sh
   cd web && bun install
   ```

2. From the repo root, start the dev build:

   ```sh
   cargo tauri dev
   ```

   This auto-runs the Vite dev server (`bun run --cwd ../web dev` per `tauri.conf.json`) and launches the Tauri WebView app pointed at `http://localhost:1420`. Frontend hot reload works normally.

   You can also run the Rust app directly from `src-tauri` with `cargo run`; debug builds start Vite automatically if nothing is already listening on port 1420.

The app starts with the last-used adapter (defaulting to the synthetic simulator on first launch). Switch adapters via the settings panel (gear icon in the top bar).

### Production build

```sh
cargo tauri build
```

Runs the Vite production build, then bundles the Rust binary and the `web/dist/` assets into a platform-specific installer. Output lands in `src-tauri/target/release/bundle/`.

---

## 🎮 Game setup

### F1 25

Enable UDP telemetry output in the game:

1. Game Options - Settings - Telemetry Settings
2. UDP Telemetry: **On**
3. UDP Port: **20777** (or match whatever you configure in the app's settings panel)
4. UDP Format: **2025** (or latest)
5. IP Address: **127.0.0.1** if the game and app run on the same machine, or the LAN IP of the machine running Ultimate Telemetry

### Forza Horizon 6

Enable Data Out in the game:

1. Settings - HUD and Gameplay
2. Data Out: **ON**
3. Data Out IP: **127.0.0.1** (or the LAN IP of the machine running Ultimate Telemetry)
4. Data Out Port: **5300** (or match whatever you configure in the app's settings panel)

**Note:** avoid ports 5200-5300 if you experience conflicts - the game may bind its own sockets in that range. The app defaults to 5300 but the port is configurable.

### Simulator (synthetic)

No game required. The sim adapter generates realistic telemetry at 60 Hz for dashboard development and testing.

---

## ⚙ Settings and persistence

Settings are persisted as JSON at the platform-specific Tauri `app_config_dir`:

| Platform | Path |
|---|---|
| Windows | `%APPDATA%\dev.lasse.ultimate-telemetry\settings.json` |
| macOS | `~/Library/Application Support/dev.lasse.ultimate-telemetry/settings.json` |
| Linux | `~/.config/dev.lasse.ultimate-telemetry/settings.json` |

The file carries `schemaVersion: 1`. On schema mismatch (e.g. after an upgrade that bumps the version), the old file is backed up to `settings.json.vN.bak` and replaced with defaults.

Settings include the active adapter (`"adapter": "sim" | "f125" | "fh6"`), `udpPort`, `logPackets`, and per-adapter option blocks (`f1_25`, `fh6`). The F1 25 options key is `"f1_25"` (with underscore) to avoid collision with the `"f125"` enum value.

The `apply_settings` Tauri command applies settings to the pump first, then persists on success - a failed adapter start (e.g. port bind failure) does not poison the settings file.

---

## 🧩 Dashboard customization

The dashboard is a 12-column grid of widgets. Layout is user-editable in-app and persists to disk.

### Edit mode

Click the pencil icon in the top bar (next to the gear) to enter edit mode. The grid gains a translucent overlay over every widget and a palette strip docks at the bottom of the window. Click the icon again (now reading "Done") to exit; the layout is saved on exit.

| Action | Gesture |
|---|---|
| Add a widget | Click a palette button, or drag the button onto the grid |
| Move a widget | Drag the widget body (the dashed overlay) to a new cell |
| Resize a widget | Drag the bottom-right corner of the widget overlay |
| Remove a widget | Click the ✕ in the top-right of the widget overlay |
| Reset to defaults | Click **Reset** in the palette strip |

Live telemetry keeps flowing while editing - the overlay is transparent over the running widgets.

The grid collapses responsively via CSS container queries:
- **≥ 900 px:** full 12-column grid.
- **600-899 px:** 6 columns; widgets wider than 6 are clamped to 6 and reflow.
- **< 600 px:** single column; every widget takes a full row.

Editing on collapsed viewports is not a target in v1 - resize the window to ≥ 900 px before entering edit mode.

### Where the layout is stored

| Platform | Path |
|---|---|
| Windows | `%APPDATA%\dev.lasse.ultimate-telemetry\dashboard.json` |
| macOS | `~/Library/Application Support/dev.lasse.ultimate-telemetry/dashboard.json` |
| Linux | `~/.config/dev.lasse.ultimate-telemetry/dashboard.json` |

The file carries `schemaVersion: 1`. On schema mismatch the old file is backed up and replaced with defaults (same policy as `settings.json`). Delete the file to force a fresh default layout on next launch.

### Adding a new widget type (developer)

A widget is three files plus one line of wiring:

1. **Component** - `web/src/lib/widgets/defs/<id>.svelte`. Accept `WidgetProps<TConfig>` from `../types`. Read `frame`, `config`, `size` from `$props()`. Render whatever you want; the outer `.widget-cell` already fills the grid slot.
2. **Definition** - `web/src/lib/widgets/defs/<id>.ts`. Export a `WidgetDefinition<TConfig>` with `id`, `displayName`, `description`, `component` (the `.svelte` import), `defaultConfig`, `defaultSize` (`{ w, h }` in grid units), `minSize`, `maxSize`, and `supports(frame): boolean`. `supports` is what gates rendering - return `false` when the current frame can't drive your widget, and `WidgetFrame` shows the "no data" placeholder.
3. **Registry entry** - in `web/src/lib/widgets/registry.ts`, add the import and append the definition to the `WIDGETS` array.

No backend changes, no plumbing, no event wiring. The dashboard picks the widget up automatically; the palette lists it; the editor places it; the layout store persists it.

---

## 🧪 Testing

### Backend

```sh
cargo test --workspace
```

51 tests across six crates:

- **telemetry-core** (5 tests) - serde round-trip, minimal-frame omission, gear edge cases, camelCase wire-format stability, per-corner wheel serialization.
- **telemetry-sim** (5 tests) - gear bounds, fuel drain monotonicity, lap rollover, track-envelope position checks, adapter start/cancel lifecycle.
- **telemetry-f1-25** (10 tests) - packet header parsing, per-field projection, wheel reorder, fuel-kg conversion, adapter lifecycle, UDP loopback integration.
- **telemetry-fh6** (14 tests) - packet parsing, per-field projection, Fahrenheit-to-Celsius tire temp conversion, normalized slip passthrough, adapter lifecycle, UDP loopback integration.
- **ultimate-telemetry-app / pump** (2 tests) - scripted frames emitted in order via `VecSink`, pump exits cleanly on cancellation.
- **ultimate-telemetry-app / pump_controller** (6 tests) - start/running status transitions, adapter swap drains old pump, bind-error status, shutdown, concurrent-apply serialization, wire-format stability.
- **ultimate-telemetry-app / commands** (3 tests) - adapter descriptor wire format, port constants, apply-failure leaves settings file unchanged.
- **ultimate-telemetry-app / settings** (6 tests) - roundtrip, missing-file defaults, schema-mismatch overwrite, backup creation, backup clobber, atomic-write no-tmp-leak.

### Frontend

```sh
cd web
bun run check      # svelte-check (type checking)
bun run test       # vitest run
bun run build      # production build (catches dead code / import errors)
```

34 tests across 6 files. Test files live as `__tests__/` siblings next to the modules they cover:

- `src/lib/__tests__/connection.svelte.test.ts` - mocks `@tauri-apps/api/event` to test frame and status subscription lifecycle
- `src/lib/__tests__/settings.svelte.test.ts` - settings store and Tauri command integration
- `src/lib/components/__tests__/Gauge.test.ts`
- `src/lib/components/__tests__/GForceCircle.test.ts`
- `src/lib/components/__tests__/TelemetryDashboard.test.ts`
- `src/lib/viz/__tests__/geom.test.ts`

---

## 📁 Project layout

```
ultimate-telemetry/
├── Cargo.toml                          # Workspace root
├── crates/
│   ├── telemetry-core/
│   │   └── src/
│   │       ├── lib.rs                  # Re-exports
│   │       ├── frame.rs                # TelemetryFrame, SlipConvention, sub-structs, tests
│   │       └── adapter.rs              # TelemetryAdapter trait, AdapterError, FrameStream
│   ├── telemetry-sim/
│   │   └── src/
│   │       └── lib.rs                  # SimAdapter + frame builder + tests
│   ├── telemetry-f1-25/
│   │   ├── src/
│   │   │   ├── adapter.rs              # F125Adapter (UDP recv, packet dispatch, projection)
│   │   │   └── parser.rs               # Binary packet structs + parsing
│   │   └── tests/
│   │       └── loopback.rs             # UDP loopback integration test
│   └── telemetry-fh6/
│       ├── src/
│       │   ├── adapter.rs              # Fh6Adapter (UDP recv, projection)
│       │   └── parser.rs               # 324-byte Data Out packet struct + parsing
│       └── tests/
│           └── loopback.rs             # UDP loopback integration test
├── src-tauri/
│   ├── Cargo.toml                      # Binary: ultimate-telemetry
│   ├── tauri.conf.json                 # Tauri config (window, build commands, bundle)
│   ├── build.rs
│   ├── icons/
│   └── src/
│       ├── main.rs                     # App entry, setup hook, event sinks
│       ├── pump.rs                     # spawn_pump, FrameSink trait, tests
│       ├── pump_controller.rs          # PumpController, PumpStatus, AdapterFactory, tests
│       ├── commands.rs                 # Tauri commands (get/apply settings, adapters, status)
│       └── settings.rs                # Settings, SettingsService, AdapterKind, persistence, tests
├── web/
│   ├── package.json
│   ├── vite.config.ts
│   ├── index.html
│   └── src/
│       ├── main.ts
│       ├── App.svelte                  # Root component, TelemetryConnection setup
│       ├── app.css
│       └── lib/
│           ├── telemetry.ts            # TelemetryFrame + SlipConvention TypeScript interfaces
│           ├── connection.svelte.ts    # Tauri event listeners (frame + status channels)
│           ├── settings.svelte.ts      # SettingsStore, PumpStatus type, Tauri command wrappers
│           ├── animation.svelte.ts     # Smoothed value helper
│           ├── format.ts               # Display formatting
│           ├── shift.ts                # Shift optimizer logic
│           ├── components/             # Dashboard widgets (15 components)
│           └── viz/                    # Visualization helpers (color, geom)
└── .deliverables/                      # Research and design documents
```

---

## 📋 The TelemetryFrame contract

`TelemetryFrame` is defined in `crates/telemetry-core/src/frame.rs` (Rust) and mirrored in `web/src/lib/telemetry.ts` (TypeScript). Every adapter produces this struct; every dashboard widget consumes it. Three fields are required (`source`, `timestampMs`, `slipConvention`); everything else is `Option`/optional so partial-capability adapters can emit what they have.

### Fields

| Field | Type | Unit / range | Notes |
|---|---|---|---|
| `source` | string | - | Adapter identifier (e.g. `"sim"`, `"f1-25"`, `"fh6"`) |
| `timestampMs` | u64 | milliseconds | Wall-clock or session time |
| `slipConvention` | enum | `"sim"`, `"f1"`, `"forzaNormalized"` | Identifies the slip-ratio semantics for this frame (see below) |
| `speedMps` | f32? | m/s | Meters per second (not kph) |
| `rpm` | f32? | RPM | Current engine RPM |
| `maxRpm` | f32? | RPM | Redline |
| `gear` | i8? | -1=R, 0=N, 1..n | Signed to encode reverse |
| `throttle` | f32? | 0..1 | Normalized |
| `brake` | f32? | 0..1 | Normalized |
| `clutch` | f32? | 0..1 | Normalized |
| `steering` | f32? | -1..1 | Left-negative, right-positive |
| `motion` | Motion? | - | Acceleration (m/s2), velocity (m/s), orientation (rad) |
| `wheels` | Wheels? | - | Per-corner: `fl`, `fr`, `rl`, `rr` |
| `session` | Session? | - | Lap number, lap times (ms), race position |
| `position` | Position? | meters | World x/y/z |
| `fuel` | Fuel? | - | `fraction` (0..1), `capacityL`, `usedL` (litres) |

### Wheels

`Wheels` is an object with four corner keys (`fl`, `fr`, `rl`, `rr`), each an optional `WheelState`. This design lets partial-frame adapters set unsupported corners to `null` rather than forcing a fixed-length array. Each `WheelState` carries:

| Field | Unit |
|---|---|
| `speedRps` | rad/s |
| `slipRatio` | dimensionless (interpretation depends on `slipConvention`) |
| `surfaceTempC` | degrees C |
| `brakeTempC` | degrees C |
| `tirePressureKpa` | kPa |

All `WheelState` fields are independently optional.

### slipConvention

The `slipConvention` field tags each frame's slip-ratio semantics so downstream consumers never silently mix incompatible values:

| Value | Meaning | Source |
|---|---|---|
| `sim` | Synthetic / no real physics | Sim adapter |
| `f1` | SAE slip ratio (player car only) | F1 25 Motion Ex packet |
| `forzaNormalized` | Normalized loss-of-grip scalar (`\|x\| > 1.0` = grip loss) | Forza Data Out |

The frontend validates `slipConvention` against a whitelist. Frames with an unrecognized value are dropped with a one-shot console warning.

---

## 🔧 Adding a new adapter

### Crate layout

Each adapter lives in its own crate under `crates/`. Follow the existing convention:

```
crates/telemetry-<game>/
├── Cargo.toml
├── src/
│   ├── adapter.rs      # TelemetryAdapter impl, projection logic
│   └── parser.rs       # Binary packet structs + parsing
└── tests/
    └── loopback.rs     # UDP loopback integration test
```

Add the crate to the workspace `members` in the root `Cargo.toml` and to `src-tauri/`'s `[dependencies]`.

### The adapter trait

Adapters implement `TelemetryAdapter` from `telemetry-core`:

```rust
pub type FrameStream = BoxStream<'static, Result<TelemetryFrame, AdapterError>>;

#[async_trait]
pub trait TelemetryAdapter: Send {
    async fn start(&mut self, cancel: CancellationToken) -> Result<FrameStream, AdapterError>;
}
```

- `start()` begins producing frames and returns a boxed async stream of `Result<TelemetryFrame, AdapterError>`.
- The `cancel` token signals the adapter to shut down. The adapter should observe it in its recv loop and end the stream when cancelled.
- Per-frame `Err` is transient - the pump logs it at `warn` and keeps driving the stream. Terminal failure should end the stream (yield no further items).
- `start()` failure is the only synchronous error path - bind failures, handshake refusals, and missing-source conditions belong here.

`AdapterError` variants: `Io`, `Parse(String)`, `Unavailable(String)`, `Other(String)`.

### Registering with the app

1. Add a variant to `AdapterKind` in `src-tauri/src/settings.rs`.
2. Add a match arm in `default_adapter_factory()` in `src-tauri/src/pump_controller.rs` that constructs your adapter.
3. Add an `AdapterDescriptor` entry in the `available_adapters()` command in `src-tauri/src/commands.rs` (sets `displayName`, `defaultPort`, `requiresPort`).
4. The `PumpController`, event emission, and settings persistence handle the rest - no other wiring needed.

### UDP socket setup

For game adapters receiving UDP telemetry:

1. Open a blocking `std::net::UdpSocket` on a **dedicated thread** (game packets are small and frequent - 20-120 Hz - and blocking recv is simpler than async UDP for this pattern).
2. In the recv loop, parse the raw bytes into game-specific structs, project them into `TelemetryFrame`, and send into an `mpsc::channel`.
3. Return a `ReceiverStream` from `start()`, as the existing adapters do.
4. Observe the `CancellationToken` in the recv loop to support clean shutdown.

### Unit conversions

All conversions happen inside the adapter - never leak raw game units into `TelemetryFrame`.

| Conversion | Formula |
|---|---|
| kph to m/s | `* (1.0 / 3.6)` |
| m/s to m/s | direct (Forza `Speed` is already m/s) |
| Fahrenheit to Celsius | `(f - 32.0) * 5.0 / 9.0` |
| g-force to m/s2 | `* 9.80665` |
| u8 0..255 to 0..1 | `/ 255.0` |
| u8 0..100 to 0..1 | `/ 100.0` |
| kg to litres (fuel) | `/ 0.745` (approximate petrol density) |

### Wheel-array reordering

Our schema uses corner keys `fl/fr/rl/rr`. Games may emit arrays in different orders:

- **F1 25:** `[RL, RR, FL, FR]` - reindex as `[2, 3, 0, 1]`
- **Forza Horizon 6:** `[FL, FR, RL, RR]` - no reorder needed

### Writing tests

Follow the patterns established across the workspace:

- **Inline unit tests** (`#[cfg(test)] mod tests`) for parser and adapter modules: parse known byte sequences, assert per-field values, verify round-trip through `TelemetryFrame` JSON.
- **Capture real packet bytes** from the game as test fixtures. Parse them in tests and assert specific field values to catch regressions if the parser changes.
- **Wire-format stability:** serialize a frame to JSON and assert the exact string, as `telemetry-core` does in `camel_case_wire_format_is_stable`.
- **UDP loopback integration test** (`tests/loopback.rs`): bind a local socket, send a crafted packet, assert the adapter produces the expected `TelemetryFrame`.

### Worked example: F1 25

- **Transport:** UDP port 20777, little-endian packed. Enable in Settings - Telemetry Settings - UDP Telemetry: On.
- **Packet types:** 16 IDs, but only 5 are needed for `TelemetryFrame`:

| ID | Packet | Fields used |
|---|---|---|
| 0 | Motion | World position, g-forces, yaw/pitch/roll |
| 2 | Lap Data | Current lap, lap times |
| 6 | Car Telemetry | Speed (kph), throttle, brake, clutch, steer, gear, RPM, brake temps, tire surface temps |
| 7 | Car Status | Max RPM, fuel in tank, fuel capacity |
| 13 | Motion Ex | Wheel slip ratio/angle (player car only) |

- **Parsing approach:** hand-rolled binary structs against the official spec PDF. One `TelemetryFrame` synthesized per Car Telemetry packet (highest cadence), backfilling from cached Motion/Lap Data/Car Status/Motion Ex.
- **Wheel reorder:** arrays are `[RL, RR, FL, FR]` - reindex `[2, 3, 0, 1]`.
- **Fuel caveat:** `m_fuelInTank` and `m_fuelCapacity` are in **kg, not litres**. Convert via approximate petrol density (~0.745 kg/L).
- **Speed:** `m_speed` is u16 in kph - convert to m/s for `speedMps`.
- **Clutch:** u8 0..100 - normalize to 0..1.
- **slipConvention:** `SlipConvention::F1`.

### Worked example: Forza Horizon 6

- **Transport:** single 324-byte UDP packet, little-endian packed. Enable in Settings - HUD and Gameplay - Data Out.
- **Layout:** FH5 "Horizon Dash" 324-byte format plus 3 new fields (`CarGroup`, `SmashableVelDiff`, `SmashableMass`). Single `#[repr(C, packed)]` struct.
- **Wheel order:** `[FL, FR, RL, RR]` - matches our schema directly.
- **Tire temps:** emitted in **Fahrenheit** - convert to Celsius.
- **Brake temps:** not emitted. Set to `None`.
- **Slip values:** normalized loss-of-grip scalar, **not SAE**.
- **Speed:** `Speed` field is f32 in m/s - direct, no conversion needed.
- **Fuel:** `Fuel` is f32 fraction 0..1 - direct. Capacity and used are not emitted.
- **Packet rate:** game framerate (60-120 Hz).
- **slipConvention:** `SlipConvention::ForzaNormalized`.

Full field-by-field mapping tables are in [`.deliverables/researcher/2026-05-30-f1-25-fh6-adapter-feasibility.md`](.deliverables/researcher/2026-05-30-f1-25-fh6-adapter-feasibility.md).

---

## 📌 Status and roadmap

### Done

- Tauri 2 single-exe desktop app with Tauri event-bus transport
- Three adapters: synthetic simulator, F1 25, Forza Horizon 6
- Settings persistence with schema versioning and atomic writes
- Runtime adapter switching via in-app settings panel
- `PumpStatus` lifecycle events on a dedicated `telemetry://status` channel
- `slipConvention` field on the frame envelope with frontend validation
- Dashboard: shift optimizer, track map, tire grid, lap history, fuel strip, pedal traces, g-force circle, radial gauges, steering indicator, connection status, settings panel
- 51 backend tests, 34 frontend tests

### Deferred

- Additional adapters (ACC, iRacing)
- Replay / recorded session playback
- Persistence (lap database, session history)
- Lap analytics and comparison
