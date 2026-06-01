// Bento grid geometry. Single source of truth shared by the static renderer
// in TelemetryDashboard and (Round 2) the editor's snap/collision math.
//
// 24 columns chosen as the LCM-friendly denominator for halves, thirds,
// quarters, sixths, and eighths - every realistic widget aspect lands on
// a clean column boundary without sub-pixel fractions.
export const BENTO_GRID_COLUMNS = 24;

// Row height in CSS pixels. Drives `grid-auto-rows`; cell rowSpan multiplies
// this to produce final cell height. 40px keeps a 4-row gauge readable at
// 1080p while still allowing 8+ rows of bento layering at 1440p.
export const BENTO_ROW_HEIGHT_PX = 40;
