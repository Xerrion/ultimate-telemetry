import { BENTO_GRID_COLUMNS, BENTO_ROW_HEIGHT_PX } from '../bento';
import type { WidgetCell } from '../types';

export interface GridPoint {
  col: number;
  row: number;
}

export interface GridFootprint {
  col: number;
  row: number;
  colSpan: number;
  rowSpan: number;
}

/**
 * Resolve a viewport-space point inside a CSS Grid container to a 1-indexed
 * (col, row). Reads `gap` from the caller (who already had to fetch computed
 * style) so this stays pure and unit-testable.
 *
 * IMPORTANT: `rect` must be the grid's CONTENT rect (padding + border
 * excluded) - see `gridContentRect` below. Passing `getBoundingClientRect()`
 * directly would treat the padding band as part of track 1, drifting the
 * snap by however much padding the host carries.
 *
 * Cursor anchoring policy: the returned point is where the cursor IS. The
 * caller treats it as the top-left of the dragged footprint; we do not
 * adjust for the cursor's grab-offset inside the cell. This is a documented
 * v1 rough edge - precise grab-offset anchoring would need the source-cell
 * geometry threaded through the dragover path.
 */
export function pointToCell(
  clientX: number,
  clientY: number,
  rect: DOMRect,
  gap: number,
  rowHeightPx: number,
): GridPoint {
  // 24 tracks with 23 inter-track gaps: trackWidth = (W - 23*gap) / 24.
  // One snap stride = trackWidth + gap; the trailing gap of the last track
  // is outside the grid box, so the +1 floor still produces 24 at the
  // right edge.
  const trackWidth = (rect.width - (BENTO_GRID_COLUMNS - 1) * gap) / BENTO_GRID_COLUMNS;
  const colStride = trackWidth + gap;
  const localX = clientX - rect.left;
  const rawCol = Math.floor(localX / colStride) + 1;
  const col = Math.max(1, Math.min(BENTO_GRID_COLUMNS, rawCol));

  const rowStride = rowHeightPx + gap;
  const localY = clientY - rect.top;
  // Rows auto-grow downward; only the top is clamped.
  const row = Math.max(1, Math.floor(localY / rowStride) + 1);

  return { col, row };
}

/**
 * Return the grid's content rectangle (border + padding stripped) in
 * viewport coordinates. `pointToCell` expects this, not the raw bounding
 * rect, because the grid tracks start inside whatever padding the host
 * carries - measuring from the border edge would shift every snap by
 * padding-left horizontally and padding-top vertically.
 */
export function gridContentRect(gridEl: HTMLElement): DOMRect {
  const rect = gridEl.getBoundingClientRect();
  const cs = getComputedStyle(gridEl);
  const padL = parseFloat(cs.paddingLeft) || 0;
  const padR = parseFloat(cs.paddingRight) || 0;
  const padT = parseFloat(cs.paddingTop) || 0;
  const padB = parseFloat(cs.paddingBottom) || 0;
  const bL = parseFloat(cs.borderLeftWidth) || 0;
  const bR = parseFloat(cs.borderRightWidth) || 0;
  const bT = parseFloat(cs.borderTopWidth) || 0;
  const bB = parseFloat(cs.borderBottomWidth) || 0;
  const left = rect.left + bL + padL;
  const top = rect.top + bT + padT;
  const width = rect.width - bL - bR - padL - padR;
  const height = rect.height - bT - bB - padT - padB;
  return {
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
    x: left,
    y: top,
    toJSON() {
      return {};
    },
  } as DOMRect;
}

/**
 * Resolve the grid's row height in pixels by reading the `--bento-row` CSS
 * custom property off the grid element, with `BENTO_ROW_HEIGHT_PX` as the
 * fallback. Single source of truth so the dragover snap and the resize
 * gesture cannot drift apart if the token is themed at runtime.
 */
export function gridRowHeight(gridEl: HTMLElement): number {
  const raw = parseFloat(
    getComputedStyle(gridEl).getPropertyValue('--bento-row'),
  );
  return Number.isFinite(raw) && raw > 0 ? raw : BENTO_ROW_HEIGHT_PX;
}

/**
 * Inclusive rectangle-overlap test between a proposed footprint and existing
 * cells. `ignoreId` lets a cell move/resize without colliding with itself.
 */
export function wouldCollide(
  proposed: GridFootprint,
  cells: readonly WidgetCell[],
  ignoreId?: string,
): boolean {
  const aLeft = proposed.col;
  const aRight = proposed.col + proposed.colSpan - 1;
  const aTop = proposed.row;
  const aBottom = proposed.row + proposed.rowSpan - 1;
  for (const c of cells) {
    if (c.id === ignoreId) continue;
    const bLeft = c.col;
    const bRight = c.col + c.colSpan - 1;
    const bTop = c.row;
    const bBottom = c.row + c.rowSpan - 1;
    if (aLeft <= bRight && aRight >= bLeft && aTop <= bBottom && aBottom >= bTop) {
      return true;
    }
  }
  return false;
}

/**
 * Top-down, left-to-right scan for the first (col, row) where the footprint
 * fits without collision. Used by palette click-to-add. If no in-grid slot
 * exists within the current row extent, returns (1, maxRow + 1) - a fresh
 * row past the bottom of the layout, which is always free because the grid
 * auto-grows.
 */
export function firstFit(
  colSpan: number,
  rowSpan: number,
  cells: readonly WidgetCell[],
): GridPoint {
  const maxRow = cells.reduce((m, c) => Math.max(m, c.row + c.rowSpan - 1), 0);
  const lastStartCol = BENTO_GRID_COLUMNS - colSpan + 1;
  for (let row = 1; row <= maxRow; row++) {
    for (let col = 1; col <= lastStartCol; col++) {
      if (!wouldCollide({ col, row, colSpan, rowSpan }, cells)) {
        return { col, row };
      }
    }
  }
  return { col: 1, row: maxRow + 1 };
}

/**
 * Directional packer: search downward in a fixed column for the first row
 * `>= fromRow` where the footprint fits without collision. Returns null if
 * the column is structurally unavailable (col + colSpan exceeds the grid)
 * or no slot fits inside `maxRow(cells) + rowSpan + 4` - the small slack
 * lets the search step just past the deepest existing cell without being
 * unbounded. Callers fall back to `firstFit` on null.
 */
export function firstFitInColumn(
  cells: readonly WidgetCell[],
  col: number,
  colSpan: number,
  rowSpan: number,
  fromRow: number,
): GridPoint | null {
  if (col < 1 || col + colSpan - 1 > BENTO_GRID_COLUMNS) return null;
  const maxRow = cells.reduce((m, c) => Math.max(m, c.row + c.rowSpan - 1), 0);
  const ceiling = maxRow + rowSpan + 4;
  const startRow = Math.max(1, fromRow);
  for (let row = startRow; row <= ceiling; row++) {
    if (!wouldCollide({ col, row, colSpan, rowSpan }, cells)) {
      return { col, row };
    }
  }
  return null;
}

/**
 * Directional packer: search rightward in a fixed row for the first col
 * `>= fromCol` where the footprint fits without collision. Returns null if
 * `fromCol` is already past the rightmost valid start column for the given
 * `colSpan`, or no slot fits inside that band. Callers fall back to
 * `firstFit` on null. The row axis is fixed - this never grows the layout
 * downward.
 */
export function firstFitInRow(
  cells: readonly WidgetCell[],
  row: number,
  colSpan: number,
  rowSpan: number,
  fromCol: number,
): GridPoint | null {
  if (row < 1) return null;
  const lastStartCol = BENTO_GRID_COLUMNS - colSpan + 1;
  const startCol = Math.max(1, fromCol);
  for (let col = startCol; col <= lastStartCol; col++) {
    if (!wouldCollide({ col, row, colSpan, rowSpan }, cells)) {
      return { col, row };
    }
  }
  return null;
}
