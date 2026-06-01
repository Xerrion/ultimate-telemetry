import type { DashboardLayout } from './types';

export const DASHBOARD_LAYOUT_SCHEMA_VERSION = 3 as const;

// Hard-coded uuid v4s so reloads keep cells stable across upgrades. Generated
// once and frozen; never regenerated. The spans here are deliberately not
// every widget's `defaultColSpan / defaultRowSpan` - the defaults describe
// "when adding fresh from the palette," while the seeded layout balances the
// 24-col grid into a coherent first-run dashboard.
//
// Layout intent (24 cols × 21 rows at 40 px each ~ 840 px tall):
//   Row 1            shift bar across the top
//   Rows 2-5         primary gauges: speed, gear, rpm, steering
//   Rows 6-9         secondary readouts: gforce, lap-history, fuel
//   Rows 10-13       full-width pedal trace
//   Rows 14-21       track map (8x8) flanked by stacked tire panels
export const DEFAULT_LAYOUT: DashboardLayout = {
  schemaVersion: DASHBOARD_LAYOUT_SCHEMA_VERSION,
  cells: [
    { id: '4e2a1c5b-0e62-4f1a-9b8b-0a8a1f6c3e10', type: 'shift',         col: 1,  row: 1,  colSpan: 24, rowSpan: 1, config: {} },
    { id: '7d3b9a2e-1d34-4b8c-9e1f-2c4b6d7a8e91', type: 'speed',         col: 1,  row: 2,  colSpan: 6,  rowSpan: 4, config: {} },
    { id: 'b9f4c1a7-5e26-4c0d-8a3b-9f1c2d3e4a52', type: 'gear',          col: 7,  row: 2,  colSpan: 4,  rowSpan: 4, config: {} },
    { id: '1c8e7d6f-3a45-4b29-9c1d-0e2f3a4b5c63', type: 'rpm',           col: 11, row: 2,  colSpan: 6,  rowSpan: 4, config: {} },
    { id: '5e1d2c3b-4a9f-4e8d-9b7c-6a5b4c3d2e16', type: 'steering',      col: 17, row: 2,  colSpan: 6,  rowSpan: 4, config: {} },
    { id: 'a6f7e8d9-0c1b-4a2d-9e3f-4b5c6d7e8f29', type: 'gforce',        col: 1,  row: 6,  colSpan: 6,  rowSpan: 4, config: {} },
    { id: 'f2d1e0a3-7b48-4c6e-9d0f-3a1b2c4d5e74', type: 'lap-history',   col: 7,  row: 6,  colSpan: 8,  rowSpan: 4, config: {} },
    { id: '8a3b4c5d-9e6f-4a1b-9c8d-7e6f5a4b3c25', type: 'fuel',          col: 15, row: 6,  colSpan: 8,  rowSpan: 4, config: {} },
    { id: '3b4c5d6e-7f81-4a92-9b0c-1d2e3f4a5b68', type: 'pedal-trace',   col: 1,  row: 10, colSpan: 24, rowSpan: 4, config: {} },
    { id: 'd0e1f2a3-4b5c-4d6e-9f70-8a9b0c1d2e3f', type: 'track-map',     col: 1,  row: 14, colSpan: 8,  rowSpan: 8, config: {} },
    { id: 'e4f5a6b7-c8d9-4e0a-9b1c-2d3e4f5a6b7c', type: 'surface-temps', col: 9,  row: 14, colSpan: 12, rowSpan: 4, config: {} },
    { id: 'c1b2a3d4-e5f6-4a7b-9c8d-1e2f3a4b5c6d', type: 'brake-temps',   col: 9,  row: 18, colSpan: 12, rowSpan: 4, config: {} },
  ],
};
