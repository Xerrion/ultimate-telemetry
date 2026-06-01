# Phase RD3 - Row-based Dashboard Editor

- **ADR**: 2026-05-31-rd3
- **Date**: 2026-05-31
- **Status**: Proposed
- **Request**: Rebuild the dashboard editor on top of the RD1/RD2 row-of-weighted-flex-cells model. The old 12-col grid editor was deleted; `editMode` flag and store API already exist and are unused.
- **Supersedes**: 2026-05-31-phase-d-dashboard-customization (editor sections only; registry/persistence/contract decisions stand).

---

## Context

Layout is now `rows: WidgetRow[]` with `cells: WidgetCell[]` and per-cell `weight` driving `flex: var(--cell-weight) 1 var(--cell-min-width)`. The store `DashboardLayoutStore` (singleton `dashboardLayout`) owns all mutations and clamps weight to `[0.1, 10]`. `TelemetryDashboard.svelte` is a vertical flex column iterating rows; each row is currently inlined as a `<div class="dashboard-row">` of `WidgetFrame` cells. `editMode = $state(false)` is parked on the singleton waiting for a UI.

Two drag MIME types already declared: `WIDGET_CELL_DRAG_TYPE` (existing cell, payload `{rowId, cellId}` JSON), `WIDGET_TYPE_DRAG_TYPE` (palette new, payload `widgetType` string).

The editor must be a transparent overlay: live frame flow through every cell continues unaffected when `editMode` is true.

## Decision Drivers

- Lighter than the deleted grid editor: rows + flex weights are simpler than 12-col placements; the chrome should reflect that.
- All mutations route through the existing store; the editor is a thin gesture-to-mutator layer.
- Drop targets must be unambiguous: two distinct visual zones (into-row vs between-rows) eliminate the "did I drop into the row or between rows?" question.
- Divider drag must conserve total row weight so resizing one pair does not silently re-flow every other cell in the row.
- Pre-1.0; defer row reorder UI and per-cell config editing.

---

## Component Decomposition

Three new files; one existing modify; two small store additions.

```
web/src/lib/widgets/
  DashboardRow.svelte              NEW   - row renderer; owns intra-row drop zones + dividers
  WidgetFrame.svelte               MOD   - add edit-mode chrome: draggable, x-remove overlay
  layout-store.svelte.ts           MOD   - extend two methods (see "Store deltas")
  editor/
    InterRowDropZone.svelte        NEW   - horizontal strip between/above/below rows
    WidgetPalette.svelte           NEW   - right-side drawer of draggable widget chips
web/src/
  App.svelte                       MOD   - add edit-toggle button next to gear
  components/TelemetryDashboard.svelte
                                   MOD   - replace inline row div with `<DashboardRow>`;
                                           interleave `<InterRowDropZone>` in edit mode;
                                           mount `<WidgetPalette>` when edit mode is on
```

No new top-level "editor controller" component. Each piece reads `dashboardLayout.editMode` directly and calls store mutators directly - the store IS the controller. This is intentionally flatter than the deleted `DashboardEditor.svelte`.

### Why promote rows into `DashboardRow.svelte`

Intra-row drop zones and divider handles are row-local concerns (they need the row's cells array, the row id, and the row's `clientWidth` for divider math). Keeping them inlined inside `TelemetryDashboard.svelte` would force that file to grow back into the 200-line bespoke layout we just deleted. The row component absorbs all per-row editor scaffolding behind a clean `{ row, frame }` prop.

### Why NOT a separate `EditorOverlay` component

An absolute-positioned overlay would have to mirror the row/cell geometry of the underlying flex layout to align drop zones and dividers. Inlining the editor chrome into the row + frame components lets the browser do the geometry. The overlay approach was a grid-editor pattern; it does not earn its keep here.

---

## Store Deltas (minimal)

Two methods need broadening so drop zones can land without compose-tricks that lose cell identity:

```ts
addCellToRow(rowId: string, type: string, atIndex?: number): void
  // Append by default (back-compat); insert at atIndex when provided. Used by
  // intra-row drop zones for palette drops at a position.

moveCellToNewRow(cellId: string, atIndex: number): void
  // Pull cell from its current row, create a new row containing only that
  // cell, splice into rows[atIndex]. Source row pruned if it becomes empty.
  // Used by inter-row drop zones for moving existing cells.
```

Both fail loud on unknown ids (mirror existing mutators). Without `moveCellToNewRow`, the only path for "drag existing cell into inter-row gap" is `removeCell` + `addCellAsNewRow(type)`, which loses the cell's `id` and `config`. That data loss is unacceptable; the new mutator is the smaller diff.

No other store changes.

---

## Drop Zone Strategy

Exactly two kinds. Both are siblings of the cells they sit between; neither is an overlay.

### A. Intra-row drop zones (inside `DashboardRow.svelte`)

- A zero-width slot rendered before each cell and one trailing slot after the last cell, count = `cells.length + 1`.
- Visible only when `editMode === true`. Default presentation: invisible interactive region (`width: var(--space-2)`, `cursor: copy` on dragover).
- On `dragenter`/`dragover`: `event.preventDefault()` (required to enable drop), `event.dataTransfer.dropEffect = 'move' | 'copy'` depending on which MIME is in `types`. Set a local `$state` `hovered` flag → CSS shows a vertical accent bar (`background: var(--accent)` with `outline: 2px solid var(--accent-glow)`).
- On `dragleave`: clear `hovered`.
- On `drop`:
  - If `WIDGET_CELL_DRAG_TYPE` present → `dashboardLayout.moveCell(cellId, row.id, slotIndex)`.
  - Else if `WIDGET_TYPE_DRAG_TYPE` present → `dashboardLayout.addCellToRow(row.id, type, slotIndex)`.
  - Else ignore (foreign drag).

### B. Inter-row drop zones (`InterRowDropZone.svelte`, rendered by `TelemetryDashboard.svelte`)

- Rendered at indices `0..rows.length` inclusive: one before every row plus one after the last row. Visible only in edit mode.
- Presentation: full-width horizontal strip, `min-height: var(--space-3)`, `cursor: copy` on dragover. On `hovered`: horizontal accent bar (`height: var(--space-1)`, `background: var(--accent)`).
- On `drop`:
  - `WIDGET_CELL_DRAG_TYPE` → `dashboardLayout.moveCellToNewRow(cellId, gapIndex)`.
  - `WIDGET_TYPE_DRAG_TYPE` → `dashboardLayout.addCellAsNewRow(type, gapIndex)`.

### Insertion-point hover affordance summary

| Zone kind | Idle (edit mode) | Hovered with valid drag |
| --------- | ---------------- | ----------------------- |
| Intra-row slot | thin transparent gap, `var(--space-2)` wide | vertical accent bar full row height |
| Inter-row strip | thin transparent strip, `var(--space-3)` tall | horizontal accent bar `var(--space-1)` tall, glow |

Hit-testing is left entirely to the browser via real DOM elements - no manual pointer-in-rect math.

---

## Weight Reshape (divider drag)

Divider handles live inside `DashboardRow.svelte`, rendered between every adjacent cell pair only when `editMode === true` (count = `cells.length - 1`). Each divider knows its left-cell id and right-cell id.

Gesture: native pointer events (NOT HTML5 drag, which would conflict with cell-drag).

```
pointerdown:
  - target.setPointerCapture(pointerId)
  - capture startX = e.clientX
  - capture rowWidth = row element's clientWidth (read from a $bindable ref or via the divider's parentElement)
  - capture leftStartWeight, rightStartWeight, totalRowWeight (sum of all cells)

pointermove:
  - dx = e.clientX - startX
  - weightDelta = (dx / rowWidth) * totalRowWeight
  - newLeft  = leftStartWeight  + weightDelta
  - newRight = rightStartWeight - weightDelta
  - dashboardLayout.setCellWeight(leftId,  newLeft)   // store clamps to [0.1, 10]
  - dashboardLayout.setCellWeight(rightId, newRight)

pointerup / pointercancel:
  - releasePointerCapture(pointerId)
```

Both neighbours are written each move so the row's total weight is conserved within the clamp envelope; this keeps every OTHER cell in the row visually stable while the user drags one boundary. Clamping is delegated to the store (single source of truth).

Cursor: `col-resize` over the handle. Visual: `var(--space-1)` wide, `background: var(--border-mute)` idle, `background: var(--accent)` on hover/active.

---

## Remove

`WidgetFrame.svelte` gains an absolutely-positioned `<button class="cell-remove">` in the top-right of the frame, rendered only when `dashboardLayout.editMode === true`. Click → `dashboardLayout.removeCell(cell.id)`. Store auto-prunes empty rows; no extra handling needed.

`aria-label="Remove {def.displayName}"`. Visual: small ✕ glyph on a translucent `var(--surface-2)` chip, hover `var(--danger)`.

---

## Palette

`WidgetPalette.svelte` mounts as a right-side drawer in `TelemetryDashboard.svelte`, rendered only when `editMode === true`. Fixed width (`min(320px, 30vw)`), full dashboard height, `position: sticky` inside `.dashboard-host` (host is already `position: relative`). Pushes the dashboard's right padding out via a CSS class on the host; no layout-shift animation in v1.

Content: vertical list of `WIDGETS` rendered as `<button class="palette-chip" draggable="true">` cards showing `def.label`. Each chip:

- `ondragstart`: `event.dataTransfer.setData(WIDGET_TYPE_DRAG_TYPE, def.id)`, `event.dataTransfer.effectAllowed = 'copy'`.
- `onclick` (no drag): default placement = `dashboardLayout.addCellAsNewRow(def.id)` (appended as the last row). Quick path for keyboard/click-only users.

Drawer footer: a single "Reset to defaults" button calling `dashboardLayout.reset()` with no confirmation dialog (pre-1.0; user can undo by re-customising). No search/filter in v1.

---

## Edit-Mode Toggle

Inline button in `App.svelte`'s topbar, immediately before the existing gear button:

```svelte
<button
  type="button"
  class="topbar-icon"
  aria-label={dashboardLayout.editMode ? 'Exit layout edit mode' : 'Edit dashboard layout'}
  aria-pressed={dashboardLayout.editMode}
  onclick={toggleEdit}
>
  <!-- pencil SVG -->
</button>
```

```ts
function toggleEdit() {
  const wasEditing = dashboardLayout.editMode;
  dashboardLayout.editMode = !wasEditing;
  // Persist on exit only; mid-edit drags would otherwise spam disk.
  if (wasEditing) void dashboardLayout.save();
}
```

When ON: drop zones visible, dividers visible, ✕ buttons visible, palette drawer mounted. When OFF: pure render path, zero editor DOM nodes - `{#if dashboardLayout.editMode}` guards in `DashboardRow`, `WidgetFrame`, and `TelemetryDashboard`.

Reuse the existing `.gear` topbar button style; rename the shared CSS class to `.topbar-icon` and have both buttons consume it. Smallest-sufficient-diff: one CSS rule renamed, both buttons styled identically.

---

## Row Reorder

**Deferred.** Store already exposes `moveRow`. The intended gesture (row-handle drag on the row's left gutter) needs row-level pointer capture distinct from cell drag and from divider drag, and would meaningfully expand RD3's scope. A row's cells can already be reorganised by moving them individually into inter-row gaps. Tracked as RD4 follow-up.

---

## Live Data Flow

Untouched. `WidgetFrame` still receives `{ frame }` as a prop and renders its widget component regardless of `editMode`. The drag/divider gestures live on sibling DOM nodes (drop zones, dividers, ✕ button) that do not wrap or shadow the widget component. No subscription change.

The one observable side-effect of editing on live rendering: divider drag triggers `$state` reassignment inside the layout, which re-runs derived `flex-basis`/weight on the row's cells. This is a CSS variable update, not a component remount; the widget's internal `$state` (e.g. `Smoothed` interpolators, peak trails in `GForceCircle`) survives intact.

---

## Component Surfaces

```ts
// DashboardRow.svelte
interface Props { row: WidgetRow; frame: TelemetryFrame | null; }

// InterRowDropZone.svelte
interface Props { gapIndex: number; }

// WidgetPalette.svelte
// No props; reads dashboardLayout singleton directly.
```

---

## Non-Goals / Explicit Deferrals

- **Row reorder UI** (gesture only; store method ready).
- **Per-cell config editing** (no widget exposes config UI yet; `config` is plumbed end-to-end and persists).
- **Undo / redo** of edit operations.
- **Keyboard-only drag-and-drop a11y.** Click-to-add-as-new-row + ✕ button cover keyboard add/remove; drag/resize remain pointer-only in v1.
- **Palette search / filter / categories.** Single flat list.
- **Drop-zone animations** (gap-expand on hover, ghost previews). Static accent bars only.
- **Multi-select** of cells.
- **Confirmation dialogs** for remove and reset (pre-1.0; cheap to redo).
- **Touch / Steam Deck handheld** drag tuning. Desktop pointer/mouse only in v1.

---

## Consequences

- **Good, because** the editor lives entirely in three new files + two existing modifications; nothing in the render path branches on edit mode beyond `{#if}` guards.
- **Good, because** divider weight conservation keeps unrelated cells stable during resize - users can tune one pair without surprise cascades.
- **Good, because** the two-zone drop model (into-row vs between-rows) maps 1-to-1 onto the row/cell data model and onto the two store mutators per direction.
- **Good, because** persisting only on edit-mode exit avoids per-drag disk thrash without needing a debouncer.
- **Bad, because** two new store mutators (`addCellToRow` atIndex, `moveCellToNewRow`) widen the store API. Both are obvious extensions and fail-loud, but they grow the test surface.
- **Bad, because** persist-on-exit means a crash mid-edit loses unsaved layout work. Acceptable pre-1.0.
- **Bad, because** absent row reorder, users who want to swap two rows must drag every cell out and rebuild. Documented limitation; RD4 closes it.

## Confirmation

- Unit tests on the two new store methods: `addCellToRow` index variants (0, mid, len, out-of-range clamps), and `moveCellToNewRow` (source-row prune, target-index clamp, unknown-id throws).
- `bun --cwd web run check` 0/0 after the diff.
- Smoke: enter edit mode → drag palette chip into inter-row gap → drop, drag existing cell across rows → drop, drag divider → resize, click ✕ → cell gone, last cell in row removed → row pruned, exit edit mode → reload → layout persists.

---

## Open Questions

1. **Palette drawer push vs overlay.** Sticky-push (proposed) shrinks the dashboard horizontally while editing; overlay would float over the rightmost cells. Push is honest about available space; overlay preserves visual stability. Confirm push is acceptable.
2. **Persist cadence.** Save-on-exit is proposed. Save-on-every-mutation (with the existing `void save()` fire-and-forget) is the alternative; would survive crashes but writes ~10 KB per drag. Confirm exit-only.
3. **Touch support timing.** If RD3 needs to ship to a Steam Deck tester, pointer events already work but drag thresholds are tuned for mouse. Defer or include?
