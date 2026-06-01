import { describe, it, expect } from 'vitest';
import { WIDGETS, WIDGETS_BY_ID, getWidget } from '../registry';
import { DEFAULT_LAYOUT, DASHBOARD_LAYOUT_SCHEMA_VERSION } from '../default-layout';
import { BENTO_GRID_COLUMNS } from '../bento';

describe('widget registry', () => {
  it('has one map entry per definition (id uniqueness)', () => {
    expect(WIDGETS_BY_ID.size).toBe(WIDGETS.length);
  });

  it('getWidget returns undefined for an unknown id', () => {
    expect(getWidget('definitely-not-a-real-widget')).toBeUndefined();
  });

  it('every definition declares positive default and min spans within grid bounds', () => {
    for (const def of WIDGETS) {
      expect(def.defaultColSpan).toBeGreaterThanOrEqual(1);
      expect(def.defaultRowSpan).toBeGreaterThanOrEqual(1);
      expect(def.minColSpan).toBeGreaterThanOrEqual(1);
      expect(def.minRowSpan).toBeGreaterThanOrEqual(1);
      expect(def.defaultColSpan).toBeGreaterThanOrEqual(def.minColSpan);
      expect(def.defaultRowSpan).toBeGreaterThanOrEqual(def.minRowSpan);
      expect(def.defaultColSpan).toBeLessThanOrEqual(BENTO_GRID_COLUMNS);
      expect(def.minColSpan).toBeLessThanOrEqual(BENTO_GRID_COLUMNS);
    }
  });

  it('every default-layout cell references a registered widget id', () => {
    for (const cell of DEFAULT_LAYOUT.cells) {
      expect(WIDGETS_BY_ID.has(cell.type)).toBe(true);
    }
  });

  it('default layout declares the current schema version', () => {
    expect(DEFAULT_LAYOUT.schemaVersion).toBe(DASHBOARD_LAYOUT_SCHEMA_VERSION);
  });
});
