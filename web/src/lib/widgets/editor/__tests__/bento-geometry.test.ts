import { describe, it, expect } from 'vitest';
import { pointToCell, wouldCollide, firstFit } from '../bento-geometry';
import { BENTO_GRID_COLUMNS } from '../../bento';
import type { WidgetCell } from '../../types';

function rect(width = 1200, height = 800): DOMRect {
  return {
    left: 0,
    top: 0,
    width,
    height,
    right: width,
    bottom: height,
    x: 0,
    y: 0,
    toJSON() {
      return {};
    },
  } as DOMRect;
}

function makeCell(id: string, col: number, row: number, colSpan: number, rowSpan: number): WidgetCell {
  return { id, type: 'gear', col, row, colSpan, rowSpan, config: {} };
}

describe('pointToCell', () => {
  it('maps the top-left corner to (1, 1)', () => {
    expect(pointToCell(0, 0, rect(), 12, 40)).toEqual({ col: 1, row: 1 });
  });

  it('clamps a point past the right edge to the last column', () => {
    expect(pointToCell(999999, 0, rect(), 12, 40).col).toBe(BENTO_GRID_COLUMNS);
  });

  it('clamps a point above the top to row 1', () => {
    expect(pointToCell(0, -500, rect(), 12, 40).row).toBe(1);
  });

  it('does not clamp the row past the bottom (grid auto-grows)', () => {
    // 4000 px / (40 + 12) stride = 76.9 + 1 = 77; the assertion only cares
    // that no upper clamp kicks in, so a generous floor catches regressions.
    expect(pointToCell(0, 4000, rect(), 12, 40).row).toBeGreaterThan(50);
  });

  it('places the second column when x lands just inside the second track', () => {
    const r = rect(1200, 800);
    const trackWidth = (1200 - 23 * 12) / 24;
    const stride = trackWidth + 12;
    // 0.5 px into the second stride - unambiguously the second column.
    expect(pointToCell(stride + 0.5, 0, r, 12, 40).col).toBe(2);
  });

  it('places the second row when y lands just inside the second row stride', () => {
    const r = rect(1200, 800);
    // gap 12, row 40 -> stride 52.
    expect(pointToCell(0, 52.5, r, 12, 40).row).toBe(2);
  });
});

describe('wouldCollide', () => {
  const layout: readonly WidgetCell[] = [
    makeCell('a', 1, 1, 4, 4),
    makeCell('b', 10, 5, 6, 6),
  ];

  it('returns false for a footprint in empty space', () => {
    expect(wouldCollide({ col: 20, row: 1, colSpan: 4, rowSpan: 4 }, layout)).toBe(false);
  });

  it('returns true for a fully-overlapping footprint', () => {
    expect(wouldCollide({ col: 2, row: 2, colSpan: 2, rowSpan: 2 }, layout)).toBe(true);
  });

  it('returns true for an edge-inside footprint (a spans cols 1-4; col 4 is inside)', () => {
    expect(wouldCollide({ col: 4, row: 1, colSpan: 2, rowSpan: 2 }, layout)).toBe(true);
  });

  it('returns false for an adjacent footprint (col 5 starts immediately after a ends)', () => {
    expect(wouldCollide({ col: 5, row: 1, colSpan: 2, rowSpan: 2 }, layout)).toBe(false);
  });

  it('ignores the given id so a cell never collides with itself on resize', () => {
    expect(wouldCollide({ col: 1, row: 1, colSpan: 6, rowSpan: 6 }, layout, 'a')).toBe(false);
  });

  it('still detects collision against other cells when an id is ignored', () => {
    // Ignoring 'a' but the footprint also intrudes into 'b'.
    expect(wouldCollide({ col: 1, row: 1, colSpan: 24, rowSpan: 24 }, layout, 'a')).toBe(true);
  });
});

describe('firstFit', () => {
  it('returns (1, 1) for an empty layout', () => {
    expect(firstFit(4, 4, [])).toEqual({ col: 1, row: 1 });
  });

  it('finds the first gap to the right of an existing cell', () => {
    expect(firstFit(4, 4, [makeCell('a', 1, 1, 4, 4)])).toEqual({ col: 5, row: 1 });
  });

  it('overflows to a fresh row when nothing fits in the current extent', () => {
    const full = [makeCell('a', 1, 1, BENTO_GRID_COLUMNS, 4)];
    expect(firstFit(4, 4, full)).toEqual({ col: 1, row: 5 });
  });

  it('returns (1, 1) for an empty layout regardless of footprint width', () => {
    expect(firstFit(6, 2, [])).toEqual({ col: 1, row: 1 });
  });

  it('skips a partial gap that is narrower than the requested colSpan', () => {
    // Row 1: cells at cols 1-4 and 7-24. Gap is cols 5-6 (width 2). A
    // colSpan=4 request cannot fit there and must overflow.
    const layout = [
      makeCell('a', 1, 1, 4, 2),
      makeCell('b', 7, 1, 18, 2),
    ];
    expect(firstFit(4, 2, layout)).toEqual({ col: 1, row: 3 });
  });
});
