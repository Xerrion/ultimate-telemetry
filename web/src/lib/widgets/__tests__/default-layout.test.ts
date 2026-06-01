import { describe, it, expect } from 'vitest';
import { DEFAULT_LAYOUT, DASHBOARD_LAYOUT_SCHEMA_VERSION } from '../default-layout';
import { WIDGETS_BY_ID } from '../registry';
import { BENTO_GRID_COLUMNS } from '../bento';

describe('DEFAULT_LAYOUT', () => {
  it('declares the current schema version', () => {
    expect(DEFAULT_LAYOUT.schemaVersion).toBe(DASHBOARD_LAYOUT_SCHEMA_VERSION);
  });

  it('has unique cell ids', () => {
    const ids = DEFAULT_LAYOUT.cells.map((c) => c.id);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it('every cell.type references a registered widget id', () => {
    for (const cell of DEFAULT_LAYOUT.cells) {
      expect(WIDGETS_BY_ID.has(cell.type)).toBe(true);
    }
  });

  it('every cell stays within grid bounds and has positive spans', () => {
    for (const cell of DEFAULT_LAYOUT.cells) {
      expect(cell.col).toBeGreaterThanOrEqual(1);
      expect(cell.row).toBeGreaterThanOrEqual(1);
      expect(cell.colSpan).toBeGreaterThanOrEqual(1);
      expect(cell.rowSpan).toBeGreaterThanOrEqual(1);
      expect(cell.col + cell.colSpan - 1).toBeLessThanOrEqual(BENTO_GRID_COLUMNS);
    }
  });

  it('no two cells overlap on the grid', () => {
    // Pairwise rectangle intersection. O(n²) is trivial at n = 12 and gives
    // a deterministic failure with the offending pair if the seeded layout
    // is ever edited into a collision.
    const cells = DEFAULT_LAYOUT.cells;
    for (let i = 0; i < cells.length; i++) {
      const a = cells[i];
      const ax2 = a.col + a.colSpan - 1;
      const ay2 = a.row + a.rowSpan - 1;
      for (let j = i + 1; j < cells.length; j++) {
        const b = cells[j];
        const bx2 = b.col + b.colSpan - 1;
        const by2 = b.row + b.rowSpan - 1;
        const overlap = a.col <= bx2 && b.col <= ax2 && a.row <= by2 && b.row <= ay2;
        expect(overlap, `${a.type} (${a.id}) overlaps ${b.type} (${b.id})`).toBe(false);
      }
    }
  });

  it('matches the inline snapshot of widget ids in render order', () => {
    expect(DEFAULT_LAYOUT.cells.map((c) => c.type)).toMatchInlineSnapshot(`
      [
        "shift",
        "speed",
        "gear",
        "rpm",
        "steering",
        "gforce",
        "lap-history",
        "fuel",
        "pedal-trace",
        "track-map",
        "surface-temps",
        "brake-temps",
      ]
    `);
  });
});
