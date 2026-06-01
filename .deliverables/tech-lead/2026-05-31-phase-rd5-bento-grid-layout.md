# Phase RD5 - Bento Grid Dashboard Layout

- **Date**: 2026-05-31
- **Status**: Proposed
- **Request**: Replace the RD3 rows-of-weighted-flex layout with a free-form bento grid where any widget occupies `(col, row, colSpan, rowSpan)` and two widgets can stack vertically inside the visual footprint of a single neighbour. Schema bump v2 -> v3.
- **Supersedes**: `2026-05-31-phase-rd3-row-editor.md` (renderer + editor only; widget registry, `WidgetDefinition` contract, persistence service shape, and `dragDropEnabled: false` decision all stand).
- **Related**: `2026-05-31-phase-d-dashboard-customization.md` (original 12-col grid; deleted in RD1).

---

## Recommendation (lift verbatim into the plan)

1. **Grid: 24 columns × auto rows of 40 px, gap = `var(--space-3)`.** CSS Grid with explicit `grid-template-columns: repeat(24, 1fr)` and `grid-auto-rows: 40px`. Each cell placed via `grid-column: <col> / span <colSpan>; grid-row: <row> / span <rowSpan>`.
2. **Schema v3 = flat list of placed cells.** `WidgetCell { id, type, col, row, colSpan, rowSpan, config }`. No rows. No weight. No per-cell height. Hard-reset migration: existing `dashboard.json` is renamed to `dashboard.json.v2.bak` and replaced with the v3 default layout. No auto-translate.
3. **Renderer = real CSS Grid, not absolute positioning.** Below `min-width = 960 px` viewport, fall back to a single stacked column ordered by `(row, col)` - no horizontal scroll.
4. **Editor = HTML5 drag (Tauri `dragDropEnabled: false` reused) + ghost preview overlay + snap-to-grid on drop.** Resize via three handles per cell: E, S, SE. **Collision policy: reject overlap.** Invalid drop shows a red ghost and is a no-op on release.
5. **Palette unchanged.** Drag a chip onto the grid -> ghost previews at snap position with the widget's `defaultSize`; click-to-add still appends to a synthesized free slot (scan top-to-bottom for first fitting region).
6. **Editor risk mitigations are first-class: ghost-before-commit, pointer-events shielding on inner widget content (already proven in `WidgetFrame.svelte:174`), single-source pointer math via `getBoundingClientRect` on the grid container.**

The load-bearing trade-off: **we accept rejecting overlapping drops (no auto-push, no swap) in exchange for a deterministic editor with zero ambiguous gestures.** Push-neighbours was the second-system mistake the original 12-col editor made and is the reason RD1 tore it out.

---

## 1. Schema (v3)

### Rust (`src-tauri/src/dashboard_layout.rs`)

```rust
pub const DASHBOARD_LAYOUT_SCHEMA_VERSION: u32 = 3;
pub const DASHBOARD_GRID_COLUMNS: u32 = 24;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutCell {
    pub id: String,
    #[serde(rename = "type")]
    pub widget_type: String,
    pub col: u32,       // 1-indexed, 1..=24
    pub row: u32,       // 1-indexed, 1..
    pub col_span: u32,  // 1..=24, col + col_span - 1 <= 24
    pub row_span: u32,  // 1..
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DashboardLayoutSchema {
    #[serde(rename = "schemaVersion")]
    pub version: u32,
    pub cells: Vec<LayoutCell>,
}
```

The v2 `LayoutRow` type is **deleted** wholesale. `weight` and `height` are gone - they were row-flex artefacts. The `height` field added late in v2 (`dashboard_layout.rs:31-32`) is not migrated; row-span replaces it semantically.

### TypeScript (`web/src/lib/widgets/types.ts`)

```ts
export interface WidgetCell {
  id: string;
  type: string;
  col: number;       // 1..24
  row: number;       // 1..
  colSpan: number;
  rowSpan: number;
  config: unknown;
}

export interface DashboardLayout {
  schemaVersion: 3;
  cells: WidgetCell[];
}
```

`WidgetDefinition` gains `defaultColSpan: number; defaultRowSpan: number; minColSpan: number; minRowSpan: number;` and **loses** `defaultWeight` and `minWidthPx`. The `minWidthPx` knob does not transfer: span × column-width replaces it.

### Why 24 columns, 40 px rows

- **24 cols** gives natural halves (12), thirds (8), quarters (6), sixths (4), eighths (3). 12 forces quarters/thirds only; 16 has no clean third. The cost of more columns is purely visual (more invisible grid lines in edit mode); rendering cost is identical.
- **40 px row track** is small enough to express "half a card" (two stacked widgets occupy `rowSpan: 5` + `rowSpan: 5` inside the 10-row footprint of one neighbour). 60 px (the Phase D figure) cannot stack-two-inside-one without one of them feeling cramped. 80 px loses sub-cell resolution.
- **Gap = `var(--space-3)` (12 px).** Matches today's `.dashboard-row` gap (`DashboardRow.svelte:165`) so the eye does not perceive a chrome regression.

Concrete sizing at 1600 px max-width (today's `.dashboard-host` cap, `TelemetryDashboard.svelte:60`): column width ≈ `(1600 - 23*12 - 2*24) / 24` ≈ 53 px. A `colSpan: 4` widget gets ~212 px + 3 internal gaps = ~248 px. That matches today's smaller cards.

---

## 2. Renderer Model

### CSS Grid, not absolute positioning

```svelte
<div class="dashboard" style="grid-template-rows: repeat({maxRow}, 40px);">
  {#each layout.cells as cell (cell.id)}
    <WidgetFrame {cell} {frame}
      style="grid-column: {cell.col} / span {cell.colSpan};
             grid-row:    {cell.row} / span {cell.rowSpan};" />
  {/each}
</div>
```

```css
.dashboard {
  display: grid;
  grid-template-columns: repeat(24, 1fr);
  grid-auto-rows: 40px;
  gap: var(--space-3);
}
```

`maxRow` is `max(cells.map(c => c.row + c.rowSpan - 1))`, computed once per layout change. The grid auto-grows when a cell extends past existing tracks - `grid-auto-rows` handles it without explicit row count, but pinning `grid-template-rows` makes the empty-cell overlay (edit mode) simpler.

**Rejected: absolute positioning over a grid.** Absolute positioning would require manual recompute of cell pixel coordinates on every viewport resize, would not honour `gap` natively, and would block the browser from being the source of truth on geometry - the same trap that bit the deleted 12-col editor. CSS Grid handles span placement, gaps, and auto-row growth for free.

### Responsiveness

The 24-col grid has a real minimum usable width: at < ~960 px the smallest meaningful span (`colSpan: 3`) collapses below ~80 px. Two viable behaviours below the threshold:

**Chosen: single-column stacked fallback.** Below `960 px` container width, a CSS container query collapses the layout to one column:

```css
@container dashboard (max-width: 960px) {
  .dashboard { grid-template-columns: 1fr; }
  .widget-cell { grid-column: 1 !important; grid-row: auto !important; }
}
```

Order: visual order = `(row asc, col asc)` - this is what CSS Grid does naturally when `grid-row: auto` reflows.

**Rejected: horizontal scroll.** Telemetry dashboards are glanceable; horizontal scroll defeats the purpose.

**Rejected: collapse to 12 then 6 then 1 (Phase D's plan).** Two intermediate stops add edge cases without solving the actual problem (handheld / narrow window). One threshold, one fallback, done.

The editor is **disabled** in the collapsed view - `dashboardLayout.editMode = false` is forced when the container query matches. Editing a single-column flow has no meaning when the underlying data is `(col, row, span)`.

---

## 3. Editor Gesture Model

This is the load-bearing section. RD3's editor took four rounds to make HTML5 drag work; that knowledge transfers verbatim.

### 3.1 Pickup: HTML5 drag, unchanged

Cells in edit mode set `draggable={true}` and emit `WIDGET_CELL_DRAG_TYPE` on `dragstart` (the existing pattern at `WidgetFrame.svelte:61-68`). Tauri must keep `dragDropEnabled: false` in `tauri.conf.json` - this is the empirically-verified flip that made RD3 drag work at all. **Do not touch it.**

Palette chips also use HTML5 drag with `WIDGET_TYPE_DRAG_TYPE`, unchanged from RD3.

### 3.2 Snap and ghost preview

A new transient overlay component `BentoGhost.svelte` lives as a child of `.dashboard` with `grid-column` / `grid-row` derived from current pointer position. Pointer-to-cell math is pure:

```ts
function pointerToCell(e: DragEvent, gridEl: HTMLElement): { col: number; row: number } {
  const rect = gridEl.getBoundingClientRect();
  const x = e.clientX - rect.left;
  const y = e.clientY - rect.top;
  const colWidth = (rect.width + GAP) / 24;     // gap inclusive
  const col = Math.max(1, Math.min(24, Math.floor(x / colWidth) + 1));
  const row = Math.max(1, Math.floor(y / (ROW_HEIGHT + GAP)) + 1);
  return { col, row };
}
```

On `dragover` the `.dashboard` element computes `(col, row)`, combines with the dragged cell's current `(colSpan, rowSpan)` (or the palette widget's `defaultSize`), and updates the ghost's placement. The ghost is two-tone: `--accent` when the target region is free, `--bad` when it would collide with any other cell (excluding the dragged cell itself in a same-grid move) or would overflow `col + colSpan - 1 > 24`.

The ghost is the **only** visual indicator. No drop-target strips like RD3's `.cell-gap` / `.drop-slot`. The grid IS the drop target; the ghost shows exactly where the cell will land.

### 3.3 Drop and commit

On `drop`:

- If the ghost is green (free): apply the new `(col, row)` via a new store mutator `placeCell(cellId, col, row)` (move) or `addCell(type, col, row)` (palette).
- If the ghost is red (collision or overflow): **no-op**. The cell stays where it was. No animation, no error toast - the user sees the red ghost vanish and the world is unchanged.

This is the **reject-overlap** collision policy. Alternatives considered and rejected:

| Policy | Why rejected |
| --- | --- |
| **Push neighbours** (displace cells to nearest free position) | Mass cascade on every drop, unpredictable, was the original 12-col editor's nightmare. |
| **Swap** (target and source exchange positions) | Only well-defined when `colSpan × rowSpan` matches exactly; degenerate otherwise. |
| **Free overlap with z-order** | Defeats the bento metaphor; widgets would draw over each other. The point of a grid is positional clarity. |
| **Reject overlap** (chosen) | Deterministic. User sees red, releases, no harm. Matches the store's fail-loud ethos (`layout-store.svelte.ts:109`). |

### 3.4 Resize handles

Three handles per cell in edit mode, positioned at the cell's E edge, S edge, and SE corner. Single-axis on E (changes `colSpan` only), single-axis on S (changes `rowSpan` only), two-axis on SE (changes both). No N/W handles - they would require also mutating `col`/`row`, which doubles the gesture's mental model for no ergonomic gain (the user can drag the whole cell to reposition then resize from SE).

Gesture: native pointer events with `setPointerCapture`, same shape as the existing `cell-resize-handle` (`WidgetFrame.svelte:34-59`):

```ts
pointerdown -> capture (startX, startY, startColSpan, startRowSpan, gridEl rect)
pointermove -> proposedColSpan = clamp(startColSpan + round(dx / colWidth), min, 24 - col + 1)
               proposedRowSpan = clamp(startRowSpan + round(dy / rowHeight), min, ∞)
               if (proposedColSpan, proposedRowSpan) collides with another cell: show ghost red, do not commit
               else: store.setCellSpan(cellId, proposedColSpan, proposedRowSpan)
pointerup -> release
```

Live-commit during resize is fine because every intermediate state is a valid layout (or rejected via collision check before write). No ghost is needed for resize - the cell itself is the visual feedback.

### 3.5 Empty cells / grid lines

In edit mode, render a single semi-transparent SVG overlay at `position: absolute; inset: 0; pointer-events: none;` inside `.dashboard` that draws a 24-column × `maxRow + 4`-row grid of 1 px dotted lines tinted `var(--border-strong)`. This is purely decorative; the underlying CSS Grid does the placement math, and the SVG just visualises the tracks.

In view mode the overlay is not rendered. No data lives here.

### 3.6 Palette interaction

- **Drag from palette:** identical to drag-existing-cell. Chip's `dragstart` writes `WIDGET_TYPE_DRAG_TYPE = widget.id`; ghost shows the widget's `defaultSize` at the pointer-derived cell; drop commits if free.
- **Click-to-add:** synthesise placement by scanning `(row=1, col=1)` downward, left-to-right, for the first `(col, row)` where `defaultSize` fits without collision. If `maxRow` is reached without finding a fit, place at `(1, maxRow + 1)`. Always succeeds.

---

## 4. Editor UX Risk Audit (what RD3 taught us)

Three concrete pitfalls and their mitigations:

### Pitfall A: Tauri drag interception
RD3 needed 4 rounds before the `dragDropEnabled: false` config flip made HTML5 drag fire at all - Tauri's native drag-and-drop handler was intercepting the events. **Mitigation:** do not touch `tauri.conf.json` drag settings. Reuse the proven flag. Document in a code comment near the dashboard root that this flag is load-bearing for the editor.

### Pitfall B: Inner widget content swallowing pointerdown
Threlte canvases (`TrackMap`, `GForceCircle`), pedal-trace `<canvas>`, and OrbitControls all capture pointer events and suppress the parent's `draggable` initiation. **Mitigation:** reuse the existing CSS guard (`WidgetFrame.svelte:173-176`): in edit mode, `pointer-events: none` on all inner content except the remove button and resize handles. This is already proven; carry it forward verbatim.

### Pitfall C: Ambiguous drop targets
RD3 originally had separate drop-slots and resize-gaps and the user had to aim a 4 px divider next to a 12 px drop strip; the fix was to merge them. The bento grid has the same risk in a different guise: "did the cell land at (5, 3) or (5, 4)?" **Mitigation:** the **ghost preview is the only affordance**. The user sees exactly where the cell will land before releasing. There are no drop strips, no gap targets, no decisions made on release - everything is visible during `dragover`.

### Pitfall D (additional): Mid-resize commit storms
A drag-resize fires `pointermove` at ~120 Hz; writing the store on every event triggers a Svelte reactivity flush. **Mitigation:** the store's `setCellSpan` is a single `$state` reassignment per move (already the pattern at `layout-store.svelte.ts:190-203`); the grid placement is a pure CSS update on one element. No remounts, no derived recompute on unrelated cells. Verified by RD3's divider-drag working at native pointer rate without complaints.

### Pitfall E (additional): Layout corruption on app restart
A v3 file with overlapping cells would render visually broken. **Mitigation:** Rust validates on `save_dashboard_layout`: `col + colSpan - 1 <= 24`, `colSpan >= 1`, `rowSpan >= 1`, and **no two cells overlap** (pairwise rectangle intersection check; O(n²) is fine for n < 50). Save fails loud; the frontend surfaces the error via the existing `dashboardLayout.error` channel. The editor's reject-overlap rule prevents this in normal use; the Rust check is a belt-and-braces guard against frontend bugs and hand-edited files.

---

## 5. Migration from v2

**Chosen: (a) hard-reset with `.v2.bak`.**

The existing `dashboard_layout.rs` already implements this exact pattern (`dashboard_layout.rs:105-148, 156-178`). Bumping `DASHBOARD_LAYOUT_SCHEMA_VERSION` from 2 to 3 triggers the existing mismatch path automatically; the v2 file is preserved as `dashboard.json.v2.bak`, the v3 default is written, the frontend reseeds from `DEFAULT_LAYOUT`.

### Why not (b) auto-translate

Per-row band translation sounds respectful but breaks down on every interesting case:

- A row of 3 cells with weights `[1, 0.5, 1]` does not map cleanly to integer column spans. Naive rounding (`round(weight / totalWeight * 24)`) yields `[10, 5, 10]` summing to 25, requiring an ad-hoc fixup.
- The `height` field added late in v2 has no row-span equivalent without measuring rendered pixels, which is impossible at Rust load time.
- Users who customised their layout once are inclined to customise again given a richer model - the auto-translated layout is unlikely to match what they actually want from bento.
- The translation code is non-trivial (weight normalisation, height-to-rowspan heuristic, overlap reconciliation) and adds a permanent v2-shaped Rust struct to the codebase for a one-shot migration. Cost too high for the user-respectful upside.

The pre-1.0 hard-reset policy is the established grain (settings file uses it, v1->v2 layout used it). RD5 follows the grain.

### What about the v2 `height` field

Discarded silently. Any user who used per-cell `height` will get the v3 default layout on first launch after the bump; they can re-customise with `rowSpan` which is strictly more expressive.

---

## 6. Non-Goals for v1 (explicit)

The temptation surface is large; everything below is **out** of RD5 unless explicitly added by a follow-up phase:

- **Multi-cell selection** (shift-click, marquee).
- **Copy/paste** of cell positions or whole layouts.
- **Undo/redo** of edit operations.
- **Named presets** / multiple layouts per install.
- **Lock cell** (prevent move/resize/remove on a specific cell).
- **Per-cell config UI** (`config` is still plumbed end-to-end; no widget exposes settings UI - same status as Phase D).
- **Keyboard nudge** (arrow keys to move/resize selected cell).
- **Touch / Steam Deck** drag tuning. Desktop pointer/mouse only.
- **Drag-from-palette to a specific slot with custom span** (palette drops use `defaultSize` only).
- **Auto-compact** ("snap up" cells when an empty band appears above).
- **Animated cell transitions** during edit (cells jump to new positions instantly).
- **Collision warnings** in view mode (the Rust validator catches it on save; view mode trusts the file).
- **Import/export** of layouts as JSON.
- **Row guides / alignment helpers** beyond the grid-line overlay.

---

## 7. Open Questions (need your call before D2 starts)

1. **Column count: 12 vs 16 vs 24.** Recommendation is 24 (cleanest divisors). 12 keeps Phase D parity. Vote?
2. **Row track height: 40 vs 60 vs 80 px.** Recommendation is 40 (smallest unit that lets two widgets stack inside one neighbour's footprint). 60 matches Phase D. 80 is "card-sized" but kills sub-cell expressiveness.
3. **Collision policy.** Recommendation is **reject overlap** (deterministic, matches RD3 ethos). The user's question mentioned "free-overlap-with-z-order" as a possibility - is bento for you "a tidy grid" (reject) or "a freeform pinboard" (free overlap)? This single answer dictates ~30 % of editor complexity.
4. **Viewport-too-narrow behaviour.** Recommendation is **collapse to single-column stack at < 960 px**. Alternative: horizontal scroll preserving the bento. Stack is more glanceable; scroll preserves authorial intent. Stack wins for a telemetry app where the screen is the dashboard, not a viewport into a larger document.
5. **Gap policy.** Empty cells are allowed (you can have a widget at row 1 and another at row 5 with rows 2-4 empty). Alternative: auto-compact on drop ("snap up" to first empty row). Recommendation: **allow empty rows**. Snap-up surprises the user mid-edit and is an undo magnet without an undo stack.
6. **`maxRow` cap.** Should there be a maximum row? Recommendation: **no hard cap**; let users scroll. The dashboard host already lives in a scrollable page. A cap (e.g. 30 rows) prevents runaway but adds a clamp-on-resize edge case.
7. **Migrate D3's `dashboardLayout.editMode` toggle UI as-is** (topbar pencil button, `App.svelte`)? Recommendation yes - the button is generic, only its handler payload changes.

---

## Consequences

- **Good, because** the data model maps 1-to-1 onto CSS Grid: no layout math in JS, no ResizeObservers, no per-resize recomputes. The browser is the geometry engine.
- **Good, because** the ghost-preview-with-reject-overlap editor eliminates ambiguous drops, which was the recurrent class of bugs in both the original 12-col editor and RD3.
- **Good, because** reusing `dragDropEnabled: false` and the inner-content `pointer-events: none` shield carries the two hardest-won lessons of RD3 directly into RD5.
- **Good, because** the schema is strictly simpler than v2 (one flat list, no rows, no weights, no per-cell heights) and the renderer collapses to one CSS rule on the parent + two grid properties per child.
- **Bad, because** rejecting overlap means a user can paint themselves into a corner: with the grid full and a widget they want to add, they must remove something first. There is no "make room for me" affordance.
- **Bad, because** the hard-reset migration discards every user's RD3 layout customisation. Pre-1.0 cost; the `.v2.bak` file gives them a reference to manually rebuild.
- **Bad, because** the 40 px row track will produce a wider visual variance between cells than the current row-flex model (one widget at `rowSpan: 3`, neighbour at `rowSpan: 8`); users with strong "uniform card height" aesthetic preferences will need to tune by hand.
- **Bad, because** the responsive collapse below 960 px disables the editor entirely; a user on a narrow window cannot customise without first widening.
- **Neutral, because** the static manifest registry, the `WidgetDefinition` + `supports(frame)` contract, and the `DashboardLayoutService` persistence shape all carry forward unchanged. Only the cell shape and the renderer change.

## Confirmation

- Rust unit tests in `dashboard_layout.rs`: v2-file -> `.v2.bak` + v3 empty replacement (mirror of the existing `load_v1_file_is_backed_up_and_replaced_with_empty_v2` test); v3 wire-format pin (mirror of `wire_format_pin_test`); overlap-rejection on save; bounds rejection (`col + colSpan - 1 > 24`).
- Frontend tests: `placeCell` collision detection (free, overlap, overflow-right, overflow-bottom-unlimited); `setCellSpan` collision detection; click-to-add free-slot scan finds the right cell on a populated grid; collapse threshold flips `editMode` off.
- Snapshot: `DEFAULT_LAYOUT` v3 renders into the same eleven widgets visible today, in roughly the same spatial arrangement.
- `bun --cwd web run check` 0/0; `cargo clippy --workspace --all-targets -- -D warnings` 0/0.

## More Information

- Pattern citations: **CSS Grid template-area placement** (industry-standard bento), **Ghost preview** (Figma / drawing-tool standard for drag-with-validation), **Reject-overlap collision** (canonical "tidy grid" policy; see Apple Springboard, iOS widget grid).
- Carries forward: registry pattern from Phase D, hard-reset migration from settings, fail-loud store mutators from RD1/RD3.
- Prior pain logged: RD3 doc §"Live Data Flow" and the 4-round drag debugging that produced `dragDropEnabled: false`.
