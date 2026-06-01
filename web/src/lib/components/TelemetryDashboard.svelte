<script lang="ts">
    import type { TelemetryFrame } from "../telemetry";
    import WidgetFrame from "../widgets/WidgetFrame.svelte";
    import { BENTO_GRID_COLUMNS, BENTO_ROW_HEIGHT_PX } from "../widgets/bento";
    import { dashboardLayout } from "../widgets/layout-store.svelte";
    import BentoGridLines from "../widgets/editor/BentoGridLines.svelte";
    import BentoGhost from "../widgets/editor/BentoGhost.svelte";
    import WidgetPalette from "../widgets/editor/WidgetPalette.svelte";
    import {
        pointToCell,
        wouldCollide,
        gridContentRect,
        gridRowHeight,
    } from "../widgets/editor/bento-geometry";
    import { dragState } from "../widgets/editor/drag-state.svelte";
    import {
        WIDGET_CELL_DRAG_TYPE,
        WIDGET_TYPE_DRAG_TYPE,
    } from "../widgets/drag-types";
    import { getWidget } from "../widgets/registry";

    interface Props {
        frame: TelemetryFrame | null;
    }
    const { frame }: Props = $props();

    let gridEl = $state<HTMLElement | null>(null);

    interface Ghost {
        col: number;
        row: number;
        colSpan: number;
        rowSpan: number;
        valid: boolean;
    }
    let ghost = $state<Ghost | null>(null);

    const maxRow = $derived(
        dashboardLayout.layout.cells.reduce(
            (m, c) => Math.max(m, c.row + c.rowSpan - 1),
            0,
        ),
    );

    $effect(() => {
        // Fire-and-forget: load errors surface via dashboardLayout.error; the
        // seeded default-clone keeps the dashboard renderable.
        void dashboardLayout.load();
    });

    // Narrow-viewport collapse forces edit mode off because the single-column
    // fallback (container query below) cannot honour col/row spans - editing
    // would mutate state the user cannot see. Observe the grid (the
    // container-type owner), not the host, so the auto-collapse threshold
    // matches the @container query at the same 960px boundary.
    $effect(() => {
        if (gridEl === null) return;
        const obs = new ResizeObserver((entries) => {
            for (const entry of entries) {
                if (
                    entry.contentRect.width < 960 &&
                    dashboardLayout.editMode
                ) {
                    dashboardLayout.editMode = false;
                }
            }
        });
        obs.observe(gridEl);
        return () => obs.disconnect();
    });

    function resolveFootprint(): {
        colSpan: number;
        rowSpan: number;
        ignoreId: string | undefined;
    } | null {
        // Cell drag: footprint = the dragged cell's own size, self-excluded
        // from collision so the source slot does not block its own move.
        if (dragState.cellId !== null) {
            const c = dashboardLayout.layout.cells.find(
                (x) => x.id === dragState.cellId,
            );
            if (c === undefined) return null;
            return { colSpan: c.colSpan, rowSpan: c.rowSpan, ignoreId: c.id };
        }
        // Palette drag: footprint = the registry default for that type.
        if (dragState.paletteType !== null) {
            const def = getWidget(dragState.paletteType);
            if (def === undefined) return null;
            return {
                colSpan: def.defaultColSpan,
                rowSpan: def.defaultRowSpan,
                ignoreId: undefined,
            };
        }
        return null;
    }

    function onDragOver(event: DragEvent) {
        if (!dashboardLayout.editMode || gridEl === null) return;
        const fp = resolveFootprint();
        if (fp === null) return;
        // preventDefault is what unlocks the drop event downstream; the
        // browser cancels the drop entirely without it.
        event.preventDefault();

        // Use the content rect (padding + border stripped); the grid tracks
        // start inside the host's padding, so measuring from the border edge
        // would shift every snap by padding-left horizontally and padding-top
        // vertically - the exact misalignment the user reported.
        const rect = gridContentRect(gridEl);
        const gap = parseFloat(getComputedStyle(gridEl).gap) || 0;
        const { col, row } = pointToCell(
            event.clientX,
            event.clientY,
            rect,
            gap,
            gridRowHeight(gridEl),
        );
        // Subtract grab offset so the ghost anchors to the source widget's
        // original top-left, not to wherever inside the widget the cursor
        // was when the drag began. Palette drags carry (0, 0), so this is
        // a no-op for them and the cursor stays the top-left.
        const anchoredCol = col - dragState.grabColOffset;
        const anchoredRow = row - dragState.grabRowOffset;
        // Right-edge clamp so the ghost never previews an out-of-grid drop.
        const clampedCol = Math.max(
            1,
            Math.min(anchoredCol, BENTO_GRID_COLUMNS - fp.colSpan + 1),
        );
        // Rows grow downward; only the top is clamped.
        const clampedRow = Math.max(1, anchoredRow);
        const valid = !wouldCollide(
            {
                col: clampedCol,
                row: clampedRow,
                colSpan: fp.colSpan,
                rowSpan: fp.rowSpan,
            },
            dashboardLayout.layout.cells,
            fp.ignoreId,
        );

        ghost = {
            col: clampedCol,
            row: clampedRow,
            colSpan: fp.colSpan,
            rowSpan: fp.rowSpan,
            valid,
        };
        if (event.dataTransfer !== null) {
            // dropEffect must be set on every dragover - the browser resets
            // it to its default each tick, so a single dragstart effectAllowed
            // is not enough to render the right cursor.
            event.dataTransfer.dropEffect = valid
                ? dragState.cellId !== null
                    ? "move"
                    : "copy"
                : "none";
        }
    }

    function onDragLeave(event: DragEvent) {
        // dragleave bubbles from descendants; relatedTarget tells us where
        // the pointer is going. Clear ghost only when the pointer is exiting
        // the grid entirely - testing event.target===gridEl flickered on
        // every child boundary crossing and leaked when the pointer left
        // via a child element.
        if (gridEl === null) return;
        const next = event.relatedTarget;
        if (
            next === null ||
            !(next instanceof Node) ||
            !gridEl.contains(next)
        ) {
            ghost = null;
        }
    }

    function onDrop(event: DragEvent) {
        event.preventDefault();
        const g = ghost;
        ghost = null;
        const dt = event.dataTransfer;
        if (
            g === null ||
            !g.valid ||
            !dashboardLayout.editMode ||
            dt === null
        ) {
            dragState.end();
            return;
        }
        const cellId = dt.getData(WIDGET_CELL_DRAG_TYPE);
        const widgetType = dt.getData(WIDGET_TYPE_DRAG_TYPE);
        if (cellId !== "") {
            dashboardLayout.placeCell(cellId, g.col, g.row);
        } else if (widgetType !== "") {
            dashboardLayout.addCell(widgetType, g.col, g.row);
        }
        dragState.end();
    }

    function onDragEnd() {
        ghost = null;
        dragState.end();
    }
</script>

<div
    class="dashboard-host"
    class:editing={dashboardLayout.editMode}
>
    {#if dashboardLayout.editMode}
        <WidgetPalette />
    {/if}
    <div
        class="dashboard"
        role="region"
        aria-label="Telemetry dashboard"
        bind:this={gridEl}
        style:--bento-cols={BENTO_GRID_COLUMNS}
        style:--bento-row="{BENTO_ROW_HEIGHT_PX}px"
        ondragover={onDragOver}
        ondragleave={onDragLeave}
        ondrop={onDrop}
        ondragend={onDragEnd}
    >
        {#if dashboardLayout.editMode}
            <BentoGridLines {maxRow} />
        {/if}
        {#each dashboardLayout.layout.cells as cell (cell.id)}
            <WidgetFrame {cell} {frame} />
        {/each}
        {#if dashboardLayout.editMode && ghost !== null}
            <BentoGhost
                col={ghost.col}
                row={ghost.row}
                colSpan={ghost.colSpan}
                rowSpan={ghost.rowSpan}
                valid={ghost.valid}
            />
        {/if}
    </div>
</div>

<style>
    .dashboard-host {
        position: relative;
        width: 100%;
        display: flex;
        align-items: flex-start;
    }
    .dashboard {
        position: relative;
        display: grid;
        /* CSS Grid is the geometry engine: 24 equal tracks plus auto-grown
           40px rows. Per-cell `grid-column`/`grid-row` set in WidgetFrame is
           the entire placement story. */
        grid-template-columns: repeat(var(--bento-cols), 1fr);
        grid-auto-rows: var(--bento-row);
        gap: var(--space-3);
        padding: var(--space-4) var(--space-6) var(--space-5);
        width: 100%;
        max-width: 1600px;
        margin: 0 auto;
        border-radius: var(--card-radius);
        background-color: var(--shift-urgency-tint, transparent);
        transition: background-color var(--dur-med) ease;
        /* Container query target so the narrow-viewport collapse below is
           scoped to the dashboard's own width, not the viewport's - this lets
           the editor sidebar shrink the dashboard without flipping the rest
           of the chrome into single-column. */
        container-type: inline-size;
    }

    /* Edit mode extends the bottom padding by 4 buffer rows (matching
       BentoGridLines' maxRow+4 overlay) so the empty drop zone below the
       layout is physically allocated - otherwise the gridlines render over
       page chrome and drop hits below the last row land outside the host. */
    .dashboard-host.editing .dashboard {
        padding-bottom: calc(
            var(--space-5) + 4 * (var(--bento-row) + var(--space-3))
        );
    }

    /* Below the bento's usable width (24 cols × ~40 px minimum readable = ~960 px),
       collapse to a single-column flow. Every cell spans all 24 tracks and
       auto-flows to the next row, so the grid behaves as a vertical stack
       without us having to mutate `grid-template-columns` (which we cannot
       do from inside a container query the element itself establishes). Visual
       order falls back to (row asc, col asc), which is what CSS Grid does
       naturally for `grid-row: auto`. Keeping the override on the cells -
       rather than lifting `container-type` to a parent - avoids spreading
       container responsibility up the tree for a single collapse rule. */
    @container (max-width: 960px) {
        .dashboard > :global(.widget-cell) {
            grid-column: 1 / -1 !important;
            grid-row: auto !important;
            min-height: calc(var(--bento-row) * 4);
        }
    }

    @media (prefers-reduced-motion: reduce) {
        .dashboard {
            transition: none;
        }
    }
</style>
