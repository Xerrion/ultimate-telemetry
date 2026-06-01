# Phase D - Dashboard Customization

- **ADR**: 2026-05-31
- **Date**: 2026-05-31
- **Status**: Proposed
- **D1 update (2026-05-31):** contract finalized in `web/src/lib/widgets/types.ts`; deviated from initial draft on field naming - grid units use `WidgetSize { w, h }` instead of `GridSize { colSpan, rowSpan }`, cell type field is `type` not `widgetId`, `description` added to `WidgetDefinition`, `AnyWidgetDefinition` alias added. No semantic change to architecture.
- **Request**: Refactor `TelemetryDashboard.svelte` from a hard-coded layout into a registry + layout + editor architecture so (a) adding a new widget TYPE is a single-file change and (b) end users can add/remove/resize/move widgets at runtime.

---

## Context and Problem Statement

`TelemetryDashboard.svelte` (205 lines) hard-codes which widgets render, where they sit, and how they receive frame fields. Every widget addition today edits this file. Phase D must:

1. Let a developer drop in a new widget (e.g. "fuel temperature gauge") by adding ONE file under `web/src/lib/widgets/defs/` and ONE line in a registry array.
2. Let an end user toggle an Edit Mode and add / remove / resize / move widgets, with the layout persisted across launches.
3. Not regress the 60 Hz frame path or violate the Smoothed-only animation rule.
4. Honour existing patterns: Svelte 5 runes, Tauri command persistence, atomic+versioned JSON with hard-reset-on-mismatch, camelCase wire, `.card` chrome.

The current dashboard uses CSS Grid sections (`primary`, `metrics-row`, `trace-row`, `data-row`). The grain to extend is CSS Grid - not freeform pixels.

## Decision Drivers

- **Add-a-widget DX must be a one-file diff.** No registration timing, no module-load order foot-guns, no Vite glob magic.
- **Type safety on per-widget config.** A widget that declares `config: { unit: 'kmh' | 'mph' }` must have its component prop-typed accordingly.
- **Graceful degradation per adapter.** F1 25 lacks `fuel.capacityL`; FH6 has different motion axes. Widgets must declare what they need; the renderer decides whether to render or show an "unavailable" tile.
- **Editor cannot be a second app.** Keep it as an in-place mode toggle on the existing dashboard.
- **Pre-1.0 schema policy.** Reuse the settings hard-reset+`.vN.bak` migration; do not bolt structural migrations onto a 1-week-old file.
- **Live perf.** Widgets must keep rendering during edit. No global rerender storms.

---

## Considered Options

### Q1. Widget registry shape

| Option                                                                                   | Pros                                                                              | Cons                                                                                       |
| ---------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| **A. Static manifest array** - `WIDGETS: readonly WidgetDefinition[]` with explicit imports in `registry.ts` | Single source of truth; tree-shakable; deterministic order (palette ordering = array order); type-checked end-to-end | One extra import line per new widget                                                       |
| B. Side-effect `registerWidget({...})` in each widget module                             | "Closer to the widget" feel                                                       | Module-load-order dependent; broken by tree-shaking; hard to assert completeness in tests  |
| C. File-system convention (`import.meta.glob('./defs/*.ts')`)                            | Zero registry edit                                                                | Hides intent; ordering becomes alphabetical accident; breaks `bun run check` static reasoning; harder to type per-widget config |
| D. Typed registry as a `Record<WidgetId, WidgetDefinition>` map                          | O(1) lookup by id                                                                 | Same DX as A; trivial to derive from A with `Object.fromEntries`                           |

**Pick: A**, with a derived `Map<WidgetId, WidgetDefinition>` exported alongside for O(1) lookup. The "one extra import line" is the right tax to keep registration explicit and the palette order intentional.

### Q2. Widget contract

Every widget is a Svelte 5 component receiving exactly three props:

```ts
interface WidgetProps<TConfig = unknown> {
  frame: TelemetryFrame | null;
  config: TConfig;
  size: WidgetSize;                  // grid units - the grid engine owns layout math, widgets declare footprint
}
```

Smoothing is opted-in by each widget importing `Smoothed`/`SmoothedReadout` itself - same pattern as today. The wrapper does NOT inject smoothing helpers (avoids a hidden second source of truth for animation policy).

Field requirements declared as a **predicate**, not a string list. A keypath list (`['fuel.capacityL']`) requires a runtime walker and a string DSL; a predicate is type-checked at compile time and trivially composable:

```ts
supports: (f) => f.fuel?.capacityL !== undefined && f.fuel?.usedL !== undefined
```

When `supports(frame) === false` the wrapper renders an "unavailable for this adapter" placeholder card (same chrome, dim label) instead of the widget.

Default and min/max grid sizes live on the definition, expressed as `WidgetSize { w, h }` in grid units - not pixels. The grid engine owns layout math; widgets declare their footprint.

### Q3. Layout model

CSS Grid with a fixed 12-column container at the dashboard level; rows auto-flow at a fixed `--grid-row: 60px`. Each placement is `{ col, row, colSpan, rowSpan }`. This is the same model the current file uses, extended.

Rejected:

- **Freeform x/y/w/h in px**: hostile to window resize, terrible on Steam Deck handheld, gives users rope to make ugly layouts and then blame the app.
- **Masonry**: no placement control; user can't say "Speed top-left".

Responsive: at container width < 900 px collapse to 6 cols (each widget `colSpan = min(cell.colSpan, 6)`). At < 600 px collapse to a single column flow (`colSpan = 6`, row determined by layout order). Implemented as a CSS `@container` rule on the dashboard wrapper - no JS.

### Q4. Layout persistence

**New file `dashboard.json` next to `settings.json`**, owned by a new `DashboardLayoutService` mirroring `SettingsService` exactly:

- `schemaVersion: u32` (start at `1`).
- Atomic write (`.tmp` -> rename).
- Mismatch policy: rename to `.vN.bak`, write defaults. Identical to settings.
- Tauri commands: `get_dashboard_layout`, `save_dashboard_layout`. Named `save_*` (not `apply_*` as settings does) because layout writes have no side effects beyond the JSON file - unlike `apply_settings`, which reconfigures the live pump - so `save_*` reads more honestly at the call site.

Rejected merging into `Settings`: layout is a different concern with a much higher edit rate (every drag) than adapter config. Coupling them would either thrash the settings file on every drag or force batching logic that doesn't exist today. Separation also keeps the v1->v2 settings migration uncoupled from layout iteration.

Unknown widget type at load time: drop the cell, log to console with the type, do NOT crash. Do NOT keep an opaque "missing widget" placeholder - that pollutes the layout and survives the next save. (A user can re-add from the palette.) The drop is logged once per load.

### Q5. Editor UX

In-place edit-mode toggle ("Edit layout" button in the existing header next to Settings). When ON:

- Each widget card gains an overlay: top-right **×** removes it; bottom-right corner is a drag handle for resize (8-direction grid snap); the card body is a drag handle for move.
- A **WidgetPalette** opens as a side drawer listing all `WIDGETS` not currently placed - click to append at the next free grid slot (no drag from palette in v1).
- **Reset to defaults** button restores `DEFAULT_LAYOUT`.
- **Done** exits edit mode and persists via `save_dashboard_layout`.

Drag-and-drop uses the HTML5 native drag API (no library). Grid snap math is pure - `Math.round((eventPx - originPx) / cellPx)`.

Rejected: separate modal editor (loses the live preview that is the whole point); inline icon-only mode (insufficient affordance for resize).

### Q6. Live data flow during edit mode

**Keep flowing.** Widgets are pure `$derived` consumers of `frame`; the editor only mutates the layout array. Resize-induced layout passes are CSS-grid cheap. Freezing would require a parallel "edit snapshot" frame source and yields nothing.

### Q7. Subsystem boundaries

```
web/src/lib/widgets/
  types.ts                  # WidgetDefinition<TConfig>, WidgetProps, WidgetCell, DashboardLayout, WidgetSize, AnyWidgetDefinition
  registry.ts               # WIDGETS array + WIDGETS_BY_ID Map
  default-layout.ts         # DEFAULT_LAYOUT mirroring today's dashboard
  layout.svelte.ts          # DashboardLayoutStore (runes; load/save via Tauri)
  defs/
    speed.ts                # exports SpeedWidget: WidgetDefinition<{}>
    rpm.ts
    gear.ts
    shift.ts
    lap-history.ts
    fuel.ts
    steering.ts
    gforce.ts
    pedal-trace.ts
    track-map.ts
    tire-grid.ts
  editor/
    DashboardEditor.svelte  # mode toggle + palette + drag/resize behaviour
    WidgetPalette.svelte
    WidgetFrame.svelte      # wraps every widget; chrome + edit overlay + unavailable state
```

`TelemetryDashboard.svelte` becomes ~60 lines:

```svelte
<script lang="ts">
  import { WIDGETS_BY_ID } from '$lib/widgets/registry';
  import WidgetFrame from '$lib/widgets/editor/WidgetFrame.svelte';
  import type { TelemetryFrame } from '$lib/telemetry';
  import type { DashboardLayoutStore } from '$lib/widgets/layout.svelte';

  interface Props { frame: TelemetryFrame | null; layout: DashboardLayoutStore; }
  const { frame, layout }: Props = $props();
</script>

<div class="dashboard" class:editing={layout.editing}>
  {#each layout.cells as cell (cell.id)}
    {@const def = WIDGETS_BY_ID.get(cell.type)}
    {#if def}
      <WidgetFrame {cell} {def} {frame} editing={layout.editing} {layout} />
    {/if}
  {/each}
</div>
```

Backend additions are minimal: a new `dashboard_layout.rs` modelled on `settings.rs` and two new commands in `commands.rs`. The layout cells themselves are `serde_json::Value` for the `config` field (per-widget configs are opaque to Rust; the frontend owns the schema). Rust validates: schema version, cell-id uniqueness, grid bounds (col + colSpan <= 12, all >= 1). The cell's `type` field maps to a `WidgetDefinition.id` on the frontend.

### Q8. Migration of existing widgets

Each becomes one file under `defs/`. None split, none merged. The keyed gear `<div>` (currently inline in `TelemetryDashboard.svelte`) gets promoted to a new `Gear.svelte` component owned by `defs/gear.ts`.

| Today (in `TelemetryDashboard.svelte`)          | Widget id      | Def file              | Component                | Default col/row/cs/rs | `supports`                                                                  |
| ----------------------------------------------- | -------------- | --------------------- | ------------------------ | --------------------- | --------------------------------------------------------------------------- |
| `<ShiftOptimizer>` (shift-row)                  | `shift`        | `defs/shift.ts`       | `ShiftOptimizer.svelte`  | 1,1,12,1              | `f => f?.rpm !== undefined && f?.maxRpm !== undefined`                      |
| `<RadialGauge label="Speed">`                   | `speed`        | `defs/speed.ts`       | `RadialGauge.svelte`     | 1,2,4,3               | `f => f?.speedMps !== undefined`                                            |
| inline gear `<div>` keyed                       | `gear`         | `defs/gear.ts`        | NEW `Gear.svelte`        | 5,2,4,3               | always (renders "-" if undefined - keep current behaviour)                  |
| `<RadialGauge label="RPM">`                     | `rpm`          | `defs/rpm.ts`         | `RadialGauge.svelte`     | 9,2,4,3               | `f => f?.rpm !== undefined`                                                 |
| `<LapHistory>`                                  | `lap-history`  | `defs/lap-history.ts` | `LapHistory.svelte`      | 1,5,4,3               | `f => f?.session !== undefined`                                             |
| `<FuelStrip>`                                   | `fuel`         | `defs/fuel.ts`        | `FuelStrip.svelte`       | 5,5,4,3               | `f => f?.fuel !== undefined`                                                |
| `<SteeringIndicator>`                           | `steering`     | `defs/steering.ts`    | `SteeringIndicator.svelte` | 9,5,2,3             | always (renders centred at 0 if undefined)                                  |
| `<GForceCircle>`                                | `gforce`       | `defs/gforce.ts`      | `GForceCircle.svelte`    | 11,5,2,3              | `f => f?.motion?.accelX !== undefined \|\| f?.motion?.accelZ !== undefined` |
| `<PedalTrace>` (trace-row)                      | `pedal-trace`  | `defs/pedal-trace.ts` | `PedalTrace.svelte`      | 1,8,12,2              | `f => f?.throttle !== undefined \|\| f?.brake !== undefined`                |
| `<TrackMap>`                                    | `track-map`    | `defs/track-map.ts`   | `TrackMap.svelte`        | 1,10,5,4              | `f => f?.position !== undefined`                                            |
| `<TireGrid>`                                    | `tire-grid`    | `defs/tire-grid.ts`   | `TireGrid.svelte`        | 6,10,7,4              | `f => f?.wheels !== undefined`                                              |

The `slipMag` derivation currently in `TelemetryDashboard.svelte` moves into `TrackMap.svelte` (the only consumer) - a Phase-D pre-step cleanup.

### Q9. Testing strategy

| Area                            | Test                                                                                                       | Location                                            |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------- | --------------------------------------------------- |
| Registry completeness           | Every `WIDGETS[i].id` is unique; `WIDGETS_BY_ID.size === WIDGETS.length`                                   | `web/src/lib/widgets/__tests__/registry.test.ts`    |
| Default layout integrity        | Every `DEFAULT_LAYOUT.cells[i].type` exists in `WIDGETS_BY_ID`; grid bounds all valid                     | same                                                |
| Layout JSON round-trip          | Rust `dashboard_layout_roundtrip` mirroring `settings_roundtrip` - camelCase keys, atomic write, no `.tmp` | `src-tauri/src/dashboard_layout.rs`                 |
| Schema mismatch -> `.v1.bak`    | Mirrors `settings_load_schema_mismatch_overwrites_with_defaults` and `..._creates_backup`                  | same                                                |
| Unknown widget type             | Loading a layout referencing `type: "ghost"` drops the cell, logs once, does not throw                    | `web/src/lib/widgets/__tests__/layout.test.ts`      |
| Grid bounds validation (Rust)   | Cell with `col=11, colSpan=3` rejected by `save_dashboard_layout`                                         | `src-tauri/src/dashboard_layout.rs`                 |
| `supports()` gating             | Frame missing `fuel` -> `FuelStrip` not rendered, placeholder is                                           | `web/src/lib/widgets/__tests__/frame.test.ts`       |
| Editor: add/remove/resize/move  | Headless DOM tests on `DashboardEditor` mutating store                                                     | `web/src/lib/widgets/editor/__tests__/*.test.ts`    |
| Default-layout visual snapshot  | DOM snapshot of `TelemetryDashboard` with `DEFAULT_LAYOUT` and a synthetic full frame matches today's tree | `web/src/lib/components/__tests__/dashboard.test.ts` |

`bun run check` and `cargo clippy --workspace --all-targets -- -D warnings` stay 0/0.

### Q10. Out of scope for Phase D

Explicitly NOT in this phase (each is a worthy follow-up; calling them out so the engineer doesn't grow scope):

- **Per-widget settings UI.** The `config` plumbing exists end-to-end (typed, persisted) but no widget exposes a settings panel in v1. Configs default-construct.
- **Multiple named dashboards / profiles** (per-game, per-car). Single layout per install.
- **Import/export of layouts** as JSON.
- **Custom themes / per-widget colour overrides.**
- **Drag-and-drop polish** (ghost previews, multi-select, keyboard reordering, undo/redo). HTML5 drag with grid snap is the v1 ceiling.
- **Palette drag-from-sidebar.** Click-to-add only.
- **Mobile/Steam-Deck layout authoring.** Responsive *rendering* collapses, but the editor itself is desktop-only.
- **Widget marketplace / plugin loading.** All widgets ship in the bundle.

---

## Decision Outcome

| Question                | Decision                                                                                |
| ----------------------- | --------------------------------------------------------------------------------------- |
| Registry shape          | Static manifest array (`WIDGETS`) with derived `WIDGETS_BY_ID` map                      |
| Widget contract         | `{ frame, config, size }`; `supports(frame)` predicate; default + min/max grid units    |
| Layout model            | 12-col CSS Grid, fixed row height, `@container`-based collapse to 6 / 1                 |
| Persistence             | Separate `dashboard.json` with own `SettingsService`-shaped module + 2 Tauri commands   |
| Editor UX               | In-place mode toggle, palette drawer, ×-remove, corner-drag resize, body-drag move      |
| Live data in edit       | Keep flowing                                                                            |
| Subsystem boundary      | New `web/src/lib/widgets/` tree; `TelemetryDashboard.svelte` shrinks to ~60-line renderer |
| Migration               | 11 widgets, 1-to-1, plus extracting inline gear into `Gear.svelte` and `slipMag` into `TrackMap.svelte` |

### Load-bearing trade-off

We chose a **static manifest + 12-col CSS Grid + separate layout file** over auto-discovery / freeform pixel layout / merged settings file because we accept slightly more boilerplate per new widget (one import line) and slightly less placement freedom (snap-to-grid only) in exchange for: compile-time completeness checking, deterministic palette ordering, sane responsive behaviour without JS, and a persistence file whose edit cadence does not contaminate adapter settings.

### Add-a-new-widget developer experience (concrete)

To add a **fuel temperature** gauge, the developer writes ONE new file and edits ONE existing file.

**1. New file `web/src/lib/widgets/defs/fuel-temp.ts`:**

```ts
import type { WidgetDefinition } from '../types';
import FuelTempGauge from '../../components/FuelTempGauge.svelte'; // their new component

interface FuelTempConfig {
  unit: 'c' | 'f';
}

export const FuelTempWidget: WidgetDefinition<FuelTempConfig> = {
  id: 'fuel-temp',
  displayName: 'Fuel Temperature',
  description: 'Gauge showing current fuel temperature.',
  component: FuelTempGauge,
  defaultConfig: { unit: 'c' },
  defaultSize: { w: 2, h: 3 },
  minSize: { w: 2, h: 2 },
  maxSize: { w: 4, h: 4 },
  supports: (f) => f?.fuel?.tempC !== undefined, // assuming a future TelemetryFrame field
};
```

**2. One-line edit to `web/src/lib/widgets/registry.ts`:**

```diff
 import { FuelWidget } from './defs/fuel';
+import { FuelTempWidget } from './defs/fuel-temp';
 ...
 export const WIDGETS = [
   ...
   FuelWidget,
+  FuelTempWidget,
 ] as const satisfies readonly AnyWidgetDefinition[];
```

That's it. The widget appears in the palette automatically. No layout edit needed (users add it via the palette). To make it appear by default, also append a cell to `DEFAULT_LAYOUT`.

### Key type signatures

```ts
// web/src/lib/widgets/types.ts
import type { Component } from 'svelte';
import type { TelemetryFrame } from '$lib/telemetry';

/** Grid units (columns wide / rows tall), not pixels. The dashboard's CSS grid
 * resolves these into px at render time. */
export interface WidgetSize {
  w: number;
  h: number;
}

export interface WidgetCell {
  /** Stable per-cell uuid v4; survives widget-type renames within a cell. */
  id: string;
  /** Widget definition id (matches WidgetDefinition.id), kebab-case. */
  type: string;
  col: number;      // 1..12
  row: number;      // 1..
  colSpan: number;
  rowSpan: number;
  config: unknown;  // typed at the widget edge via WidgetDefinition<TConfig>
}

// Note: colSpan/rowSpan on WidgetCell are per-instance placement; defaultSize/
// minSize/maxSize on WidgetDefinition use WidgetSize { w, h } in grid units.
// This is intentional - the cell carries the user's chosen span; the definition
// carries the widget author's constraints.

export interface WidgetProps<TConfig> {
  frame: TelemetryFrame | null;
  config: TConfig;
  size: WidgetSize;
}

export interface WidgetDefinition<TConfig> {
  id: string;
  displayName: string;
  description: string;
  component: Component<WidgetProps<TConfig>>;
  defaultConfig: TConfig;
  defaultSize: WidgetSize;
  minSize: WidgetSize;
  maxSize: WidgetSize;
  /** Adapter-aware gate. False -> wrapper renders "unavailable" placeholder. */
  supports: (frame: TelemetryFrame | null) => boolean;
}

/** Storage type for the registry; per-widget config typing happens at the
 * definition edge via WidgetDefinition<TConfig>. */
export type AnyWidgetDefinition = WidgetDefinition<unknown>;

export interface DashboardLayout {
  schemaVersion: number;
  cells: WidgetCell[];
}
```

```rust
// src-tauri/src/dashboard_layout.rs (sketch)
pub const DASHBOARD_LAYOUT_SCHEMA_VERSION: u32 = 1;
pub const DASHBOARD_LAYOUT_FILE_NAME: &str = "dashboard.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GridCell {
    pub id: String,
    #[serde(rename = "type")]
    pub widget_type: String,
    pub col: u32,
    pub row: u32,
    pub col_span: u32,
    pub row_span: u32,
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DashboardLayout {
    pub schema_version: u32,
    pub cells: Vec<GridCell>,
}
```

### Consequences

- **Good, because** adding a widget is a one-file diff with full type-safety on its config.
- **Good, because** the layout file's schema can evolve (hard-reset+backup) without touching settings.
- **Good, because** `TelemetryDashboard.svelte` collapses from a 205-line bespoke layout to a ~60-line renderer; future visual changes happen in the editor and CSS, not the renderer.
- **Good, because** `supports(frame)` makes per-adapter degradation a first-class declaration instead of ad-hoc `{#if}` chains.
- **Bad, because** users get one shared layout; per-game / per-car layouts are deferred. A user who races both F1 and Forza will see "unavailable" tiles when switching games until they edit.
- **Bad, because** drag/resize with HTML5 native + grid snap will feel utilitarian, not Grafana-smooth. We accept this for v1.
- **Bad, because** the inline gear extraction touches the only piece of `TelemetryDashboard.svelte` with delicate fade-keying; the engineer must preserve that behaviour in `Gear.svelte`.
- **Neutral, because** the registry's "one import line per widget" boilerplate is deliberate - it's the forcing function that makes the palette order intentional.

### Confirmation

- `web/src/lib/widgets/__tests__/registry.test.ts` asserts id uniqueness and default-layout reference integrity (catches typos and orphans).
- `src-tauri/src/dashboard_layout.rs` `#[test]`s mirror the four settings tests (roundtrip, missing file, schema mismatch overwrite, backup creation).
- The default-layout DOM snapshot test catches accidental drift from today's visible dashboard.
- `bun run check` 0/0, `cargo clippy --workspace --all-targets -- -D warnings` 0/0.

---

## Phase Breakdown

Each sub-phase is independently shippable and leaves the app working.

### D1 - Registry + contract scaffolding (no behaviour change)

- Create `web/src/lib/widgets/{types.ts, registry.ts, default-layout.ts}`.
- Create empty `defs/` files for all 11 current widgets that simply re-export the existing components with `WidgetDefinition` wrappers; default config `{}`.
- Add `WidgetFrame.svelte` (no edit overlay yet) that renders `def.component` inside `.card` chrome and handles the `supports()` placeholder.
- Add registry + default-layout tests.
- **`TelemetryDashboard.svelte` is NOT yet refactored.** No user-visible change.
- **Accept:** `bun run check` 0/0; new tests green; `WIDGETS_BY_ID.size === 11`.

### D2 - Renderer cut-over

- Rewrite `TelemetryDashboard.svelte` to iterate `DEFAULT_LAYOUT` through `WidgetFrame` (still no edit mode, no persistence).
- Extract inline gear -> `Gear.svelte`; move `slipMag` derivation into `TrackMap.svelte`.
- Default-layout DOM snapshot test green (the dashboard looks pixel-similar to today).
- **Accept:** visual parity by inspection on Sim adapter; snapshot test green; no Smoothed/animation regressions.

### D3 - Layout persistence (backend)

- New `src-tauri/src/dashboard_layout.rs` (mirrors `settings.rs`: atomic write, schema mismatch -> `.v1.bak`, four tests).
- New commands `get_dashboard_layout`, `save_dashboard_layout` with grid-bounds + cell-id-uniqueness validation.
- New `DashboardLayoutStore` runes class in `web/src/lib/widgets/layout.svelte.ts`; loaded at app boot beside `SettingsStore`.
- `TelemetryDashboard.svelte` switches from `DEFAULT_LAYOUT` to `layout.cells`.
- **Accept:** roundtrip + mismatch + backup tests green; first launch writes `dashboard.json` containing `DEFAULT_LAYOUT`; unknown-widget-id test green.

### D4 - Editor

- `DashboardEditor.svelte` mode toggle button (header), drag-to-move, corner-drag-resize with grid snap, ×-remove overlay in edit mode.
- `WidgetPalette.svelte` drawer listing un-placed widgets; click appends at next free slot.
- "Reset to defaults" and "Done" (persist) buttons.
- Headless editor interaction tests.
- **Accept:** user can add/remove/move/resize; layout persists across app restart; live frames continue flowing during edit; `bun run check` 0/0; `cargo clippy` clean.

### D5 - Polish + responsive

- `@container`-driven 12 -> 6 -> 1 column collapse rules in `app.css`.
- "Unavailable for this adapter" placeholder polish (icon + tooltip naming the missing field).
- Doc update in `README.md` (or wherever Phase R was documented) describing the new file layout.
- **Accept:** dashboard usable at 600 / 900 / 1600 px container widths; switching from F1 25 to Sim does not crash any widget.

---

## More Information

- Prior: `.deliverables/tech-lead/2026-05-30-milestone-2-adapters-and-settings.md` (settings persistence pattern this layout file mirrors).
- Prior: `.deliverables/tech-lead/2026-05-30-phase-r-session-recording-replay.md` (subsystem decomposition precedent).
- Pattern citations: **Registry pattern** (static manifest variant), **Strategy pattern** (per-widget `supports` predicate), **Hard-reset migration** (reused from settings - intentional, pre-1.0).

## Open Questions

1. **Per-widget `config` editing surface** is out of scope for Phase D - confirm that's acceptable. If a future widget genuinely needs config to be useful at all (e.g. a "custom telemetry field watcher"), we'd need to bring forward at least a JSON-edit fallback.
2. **Cell `id`**: UUID v4 generated frontend-side (confirmed in D1).
3. **Grid row height** is proposed at 60 px. If you want a different unit (e.g. 48 px to fit more on 1080p), say so before D2 so the snapshot test bakes in the right value.
