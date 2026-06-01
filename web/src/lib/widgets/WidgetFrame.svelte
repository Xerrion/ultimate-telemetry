<script lang="ts">
  import type { TelemetryFrame } from '../telemetry';
  import type { WidgetCell } from './types';
  import { getWidget } from './registry';
  import { dashboardLayout } from './layout-store.svelte';
  import { BENTO_GRID_COLUMNS } from './bento';
  import { pointToCell, gridContentRect, gridRowHeight } from './editor/bento-geometry';
  import { dragState } from './editor/drag-state.svelte';
  import { WIDGET_CELL_DRAG_TYPE } from './drag-types';

  interface Props {
    cell: WidgetCell;
    frame: TelemetryFrame | null;
  }

  const { cell, frame }: Props = $props();

  const def = $derived(getWidget(cell.type));
  const isAvailable = $derived(def?.supports(frame) ?? false);
  const editing = $derived(dashboardLayout.editMode);
  const minColSpan = $derived(def?.minColSpan ?? 1);
  const minRowSpan = $derived(def?.minRowSpan ?? 1);

  function onDragStart(event: DragEvent) {
    if (event.dataTransfer === null) return;
    event.dataTransfer.setData(WIDGET_CELL_DRAG_TYPE, cell.id);
    event.dataTransfer.effectAllowed = 'move';

    // Cell-to-cell drags grab somewhere INSIDE the widget (often the
    // middle). Without an offset, the dashboard would treat the cursor
    // as the new top-left and the ghost would leap (cell.colSpan/2,
    // cell.rowSpan/2) away from the original origin on first nudge.
    // Capture how many cols/rows into the source the cursor was, in
    // grid units, so the dashboard can subtract it from pointToCell.
    let grabColOffset = 0;
    let grabRowOffset = 0;
    const frameEl = event.currentTarget;
    if (frameEl instanceof HTMLElement) {
      const gridEl = frameEl.closest<HTMLElement>('.dashboard');
      if (gridEl !== null) {
        const frameRect = frameEl.getBoundingClientRect();
        const gridRect = gridContentRect(gridEl);
        const gap = parseFloat(getComputedStyle(gridEl).gap) || 0;
        const rowH = gridRowHeight(gridEl);
        const trackW =
          (gridRect.width - (BENTO_GRID_COLUMNS - 1) * gap) /
          BENTO_GRID_COLUMNS;
        const inCellX = event.clientX - frameRect.left;
        const inCellY = event.clientY - frameRect.top;
        // Clamp to [0, span-1]: a grab on the rightmost column of the
        // widget yields colSpan-1, never colSpan, so the subtraction
        // never produces a negative target col.
        grabColOffset = Math.max(
          0,
          Math.min(
            cell.colSpan - 1,
            Math.floor(inCellX / (trackW + gap)),
          ),
        );
        grabRowOffset = Math.max(
          0,
          Math.min(cell.rowSpan - 1, Math.floor(inCellY / (rowH + gap))),
        );
      }
    }
    dragState.startCell(cell.id, grabColOffset, grabRowOffset);
  }

  function onDragEnd() {
    dragState.end();
  }

  function onRemove() {
    dashboardLayout.removeCell(cell.id);
  }

  // Resize: per-axis intent comes from the handle (E / S / SE). On every
  // pointermove we recompute the proposed span from the cursor's grid cell;
  // if the result collides with a sibling we freeze at the last valid size
  // (reject-on-collision policy from the design brief) - the user can drag
  // back the other way to resume. setPointerCapture routes subsequent
  // pointermove/up events to the handle even when the cursor leaves it.
  function startResize(event: PointerEvent, axis: 'e' | 's' | 'se') {
    // preventDefault + stopPropagation suppress the HTML5 dragstart race -
    // without this the resize handle's pointerdown propagates up to the
    // cell, which has draggable=true in editMode, and the browser starts
    // a drag operation instead of a resize.
    event.preventDefault();
    event.stopPropagation();
    const rawTarget = event.currentTarget;
    if (!(rawTarget instanceof HTMLElement)) return;
    // Re-bind to a non-null const so the closures below see the narrowed
    // type without TS re-widening through the let-binding capture.
    const handle: HTMLElement = rawTarget;
    const rawGrid = handle.closest<HTMLElement>('.dashboard');
    if (rawGrid === null) return;
    const grid: HTMLElement = rawGrid;
    const gap = parseFloat(getComputedStyle(grid).gap) || 0;
    const rowH = gridRowHeight(grid);
    handle.setPointerCapture(event.pointerId);

    function onMove(ev: PointerEvent) {
      const rect = gridContentRect(grid);
      const { col, row } = pointToCell(
        ev.clientX,
        ev.clientY,
        rect,
        gap,
        rowH,
      );
      let nextColSpan = cell.colSpan;
      let nextRowSpan = cell.rowSpan;
      if (axis === 'e' || axis === 'se') {
        nextColSpan = Math.max(
          minColSpan,
          Math.min(BENTO_GRID_COLUMNS - cell.col + 1, col - cell.col + 1),
        );
      }
      if (axis === 's' || axis === 'se') {
        nextRowSpan = Math.max(minRowSpan, row - cell.row + 1);
      }
      if (nextColSpan === cell.colSpan && nextRowSpan === cell.rowSpan) return;
      // Resize with auto-displacement: colliders get relocated to free
      // slots; if displacement fails the gesture stays alive (no-op this
      // frame) so the user can drag back without losing their grip.
      dashboardLayout.resizeCellWithDisplacement(
        cell.id,
        nextColSpan,
        nextRowSpan,
      );
    }

    function onEnd(ev: PointerEvent) {
      handle.releasePointerCapture(ev.pointerId);
      handle.removeEventListener('pointermove', onMove);
      handle.removeEventListener('pointerup', onEnd);
      handle.removeEventListener('pointercancel', onEnd);
    }

    handle.addEventListener('pointermove', onMove);
    handle.addEventListener('pointerup', onEnd);
    handle.addEventListener('pointercancel', onEnd);
  }
</script>

<!-- Outer cell carries placement + drag source. The inner widget content
     is pointer-events-shielded in edit mode (see CSS) so it cannot absorb
     the cell's drag/drop gestures; handles + remove button opt back in. -->
<div
  class="widget-cell"
  class:editing
  data-cell-id={cell.id}
  data-widget-id={cell.type}
  role="group"
  aria-label={def?.displayName ?? cell.type}
  style:grid-column="{cell.col} / span {cell.colSpan}"
  style:grid-row="{cell.row} / span {cell.rowSpan}"
  draggable={editing}
  ondragstart={onDragStart}
  ondragend={onDragEnd}
>
  {#if def === undefined}
    <div class="card card-placeholder missing">
      <span class="placeholder-label">unknown widget: {cell.type}</span>
    </div>
  {:else if !isAvailable}
    <div class="card card-placeholder unavailable">
      <span class="placeholder-label">{def.displayName}</span>
      <span class="placeholder-hint">no data</span>
    </div>
  {:else}
    {@const Comp = def.component}
    <Comp {frame} config={cell.config} />
  {/if}

  {#if editing}
    <button
      type="button"
      class="cell-remove"
      aria-label="Remove widget"
      title="Remove widget"
      onpointerdown={(e) => e.stopPropagation()}
      onclick={onRemove}>&times;</button
    >
    <div
      class="cell-resize cell-resize-e"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize horizontally"
      onpointerdown={(e) => startResize(e, 'e')}
    ></div>
    <div
      class="cell-resize cell-resize-s"
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize vertically"
      onpointerdown={(e) => startResize(e, 's')}
    ></div>
    <div
      class="cell-resize cell-resize-se"
      role="separator"
      aria-label="Resize"
      onpointerdown={(e) => startResize(e, 'se')}
    ></div>
  {/if}
</div>

<style>
  .widget-cell {
    position: relative;
    display: flex;
    min-width: 0;
    min-height: 0;
    /* Establishes a size container so descendants can size type and SVGs
       against the CELL (cqi/cqh) instead of the viewport. `size` contains
       both axes - `inline-size` would leave `cqh` resolving against the
       small viewport height per CSS Containment L3 §5.2, silently railing
       height-based clamps in widget internals. The cell has a definite
       block-size via `grid-row: x / span N` + `grid-auto-rows`, so `size`
       containment is satisfied. */
    container-type: size;
    container-name: widget-cell;
  }
  .widget-cell.editing {
    cursor: grab;
    outline: 1px dashed var(--border-strong);
    outline-offset: -1px;
    border-radius: var(--card-radius);
  }
  .widget-cell.editing:active {
    cursor: grabbing;
  }
  .widget-cell > :global(*) {
    flex: 1;
    min-width: 0;
    min-height: 0;
  }
  /* Pointer-events shield: in edit mode the inner widget must not absorb
     pointer events, otherwise the cell itself cannot be grabbed for drag.
     Handles and the remove button opt back in via their own rules below. */
  .widget-cell.editing > :global(*:not(.cell-remove):not(.cell-resize)) {
    pointer-events: none;
  }
  .card-placeholder {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    color: var(--text-mute);
    min-height: 0;
    text-align: center;
  }
  .placeholder-label {
    font-family: var(--font-display);
    font-size: var(--text-caption);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
  }
  .placeholder-hint {
    font-size: var(--text-caption);
    opacity: 0.7;
  }
  .cell-remove {
    position: absolute;
    top: var(--space-1);
    right: var(--space-1);
    width: 20px;
    height: 20px;
    display: grid;
    place-items: center;
    padding: 0;
    background-color: var(--surface-elev);
    color: var(--text-dim);
    border: 1px solid var(--border);
    border-radius: 50%;
    font-size: var(--text-sm);
    line-height: 1;
    cursor: pointer;
    pointer-events: auto;
    z-index: 3;
    transition:
      color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }
  .cell-remove:hover {
    color: var(--bad);
    border-color: var(--bad);
  }
  .cell-resize {
    position: absolute;
    pointer-events: auto;
    background-color: transparent;
    z-index: 2;
    transition: background-color var(--dur-fast) var(--ease-out);
  }
  .cell-resize-e {
    top: 0;
    right: -3px;
    width: 8px;
    height: 100%;
    cursor: ew-resize;
  }
  .cell-resize-s {
    left: 0;
    bottom: -3px;
    width: 100%;
    height: 8px;
    cursor: ns-resize;
  }
  /* SE corner above E and S so the corner hit zone is unambiguous. */
  .cell-resize-se {
    right: -4px;
    bottom: -4px;
    width: 14px;
    height: 14px;
    cursor: nwse-resize;
    z-index: 3;
    background-color: var(--border-strong);
    border-radius: 2px;
  }
  .widget-cell.editing .cell-resize:hover {
    background-color: var(--accent-glow-soft);
  }
</style>
