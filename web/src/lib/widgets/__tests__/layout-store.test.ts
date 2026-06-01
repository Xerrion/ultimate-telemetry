import { describe, it, expect, beforeEach, vi } from 'vitest';

const invoke = vi.fn();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

const { DashboardLayoutStore } = await import('../layout-store.svelte');
const { DEFAULT_LAYOUT, DASHBOARD_LAYOUT_SCHEMA_VERSION } = await import('../default-layout');
const { getWidget } = await import('../registry');
const { BENTO_GRID_COLUMNS } = await import('../bento');

const EMPTY_BACKEND_LAYOUT = {
  schemaVersion: DASHBOARD_LAYOUT_SCHEMA_VERSION,
  cells: [],
};

describe('DashboardLayoutStore', () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  // load / save -----------------------------------------------------------

  it('load() with empty backend seeds DEFAULT_LAYOUT', async () => {
    invoke.mockResolvedValueOnce(EMPTY_BACKEND_LAYOUT);
    const store = new DashboardLayoutStore();
    await store.load();

    expect(invoke).toHaveBeenCalledWith('get_dashboard_layout');
    expect(store.loaded).toBe(true);
    expect(store.error).toBeNull();
    expect(store.layout.cells.map((c) => c.type)).toEqual(
      DEFAULT_LAYOUT.cells.map((c) => c.type),
    );
    // Seeded layout must be a fresh clone, not the singleton - guards
    // against a later mutator silently mutating DEFAULT_LAYOUT.
    expect(store.layout).not.toBe(DEFAULT_LAYOUT);
    expect(store.layout.cells).not.toBe(DEFAULT_LAYOUT.cells);
  });

  it('load() with populated backend adopts the backend cells verbatim', async () => {
    const populated = {
      schemaVersion: DASHBOARD_LAYOUT_SCHEMA_VERSION,
      cells: [
        { id: 'persisted-cell-1', type: 'speed', col: 1, row: 1, colSpan: 8, rowSpan: 4, config: {} },
        { id: 'persisted-cell-2', type: 'rpm',   col: 9, row: 1, colSpan: 8, rowSpan: 4, config: {} },
      ],
    };
    invoke.mockResolvedValueOnce(populated);

    const store = new DashboardLayoutStore();
    await store.load();

    expect(store.layout.cells).toEqual(populated.cells);
  });

  it('load() failure surfaces the error and leaves the initial clone in place', async () => {
    invoke.mockRejectedValueOnce(new Error('backend down'));
    const store = new DashboardLayoutStore();
    await store.load();

    expect(store.loaded).toBe(false);
    expect(store.error).toBe('backend down');
    expect(store.layout.cells.length).toBe(DEFAULT_LAYOUT.cells.length);
  });

  it('save invokes save_dashboard_layout with the current layout', async () => {
    invoke.mockResolvedValueOnce(undefined);
    const store = new DashboardLayoutStore();
    await store.save();

    expect(invoke).toHaveBeenCalledWith('save_dashboard_layout', { layout: store.layout });
    expect(store.error).toBeNull();
  });

  it('save failure surfaces error and does not mutate the layout', async () => {
    const store = new DashboardLayoutStore();
    const before = store.layout;
    invoke.mockRejectedValueOnce(new Error('disk full'));
    await store.save();

    expect(store.error).toBe('disk full');
    expect(store.layout).toBe(before);
  });

  // addCell ---------------------------------------------------------------

  it('addCell appends a cell with widget defaults at the given (col,row)', () => {
    const store = new DashboardLayoutStore();
    const before = store.layout.cells.length;
    const def = getWidget('speed')!;

    store.addCell('speed', 3, 25);

    expect(store.layout.cells.length).toBe(before + 1);
    const added = store.layout.cells.at(-1)!;
    expect(added.type).toBe('speed');
    expect(added.col).toBe(3);
    expect(added.row).toBe(25);
    expect(added.colSpan).toBe(def.defaultColSpan);
    expect(added.rowSpan).toBe(def.defaultRowSpan);
  });

  it('addCell throws on an unknown widget type', () => {
    const store = new DashboardLayoutStore();
    expect(() => store.addCell('not-a-real-widget', 1, 1)).toThrow(/unknown widget type/);
  });

  it('addCell clamps col below 1 up to 1', () => {
    const store = new DashboardLayoutStore();
    store.addCell('speed', -3, 5);
    expect(store.layout.cells.at(-1)!.col).toBe(1);
  });

  it('addCell clamps col above BENTO_GRID_COLUMNS down to the rightmost column', () => {
    const store = new DashboardLayoutStore();
    store.addCell('gear', 999, 5);
    const added = store.layout.cells.at(-1)!;
    expect(added.col).toBe(BENTO_GRID_COLUMNS);
    // ColSpan must clamp to remaining width (1) - the widget's min is 3, so
    // the clamp lifts it back to the min; the cell will overflow the grid
    // until the editor (Round 2) catches it, but the clamp itself respects
    // the min span over the grid bound.
    expect(added.colSpan).toBeGreaterThanOrEqual(getWidget('gear')!.minColSpan);
  });

  it('addCell shrinks colSpan to fit when starting column is near the right edge', () => {
    const store = new DashboardLayoutStore();
    // speed has defaultColSpan 6, minColSpan 4. Starting at col 20 leaves 5
    // columns of room, so the colSpan must clamp from 6 down to 5.
    store.addCell('speed', 20, 1);
    const added = store.layout.cells.at(-1)!;
    expect(added.col).toBe(20);
    expect(added.colSpan).toBe(5);
  });

  // removeCell ------------------------------------------------------------

  it('removeCell removes the named cell', () => {
    const store = new DashboardLayoutStore();
    const target = store.layout.cells[0];
    const before = store.layout.cells.length;

    store.removeCell(target.id);

    expect(store.layout.cells.length).toBe(before - 1);
    expect(store.layout.cells.find((c) => c.id === target.id)).toBeUndefined();
  });

  it('removeCell throws on an unknown cell id', () => {
    const store = new DashboardLayoutStore();
    expect(() => store.removeCell('not-a-cell')).toThrow(/unknown cell id/);
  });

  // placeCell -------------------------------------------------------------

  it('placeCell updates col and row verbatim within the grid', () => {
    const store = new DashboardLayoutStore();
    const target = store.layout.cells.find((c) => c.type === 'speed')!;

    store.placeCell(target.id, 10, 30);

    const after = store.layout.cells.find((c) => c.id === target.id)!;
    expect(after.col).toBe(10);
    expect(after.row).toBe(30);
  });

  it('placeCell clamps col to grid bounds', () => {
    const store = new DashboardLayoutStore();
    const target = store.layout.cells[0];

    store.placeCell(target.id, 0, 0);

    const after = store.layout.cells.find((c) => c.id === target.id)!;
    expect(after.col).toBe(1);
    expect(after.row).toBe(1);
  });

  it('placeCell re-clamps colSpan when the new column would overflow', () => {
    const store = new DashboardLayoutStore();
    // shift spans 24; moving it right of col 1 would overflow. The clamp
    // shrinks colSpan to remaining width, bounded below by minColSpan.
    const shift = store.layout.cells.find((c) => c.type === 'shift')!;
    const minSpan = getWidget('shift')!.minColSpan;

    store.placeCell(shift.id, 20, 1);

    const after = store.layout.cells.find((c) => c.id === shift.id)!;
    expect(after.col).toBe(20);
    expect(after.colSpan).toBe(Math.max(minSpan, BENTO_GRID_COLUMNS - 20 + 1));
  });

  it('placeCell throws on an unknown cell id', () => {
    const store = new DashboardLayoutStore();
    expect(() => store.placeCell('not-a-cell', 1, 1)).toThrow(/unknown cell id/);
  });

  // resizeCell ------------------------------------------------------------

  it('resizeCell sets colSpan and rowSpan verbatim within bounds', () => {
    const store = new DashboardLayoutStore();
    const target = store.layout.cells.find((c) => c.type === 'speed')!;

    store.resizeCell(target.id, 10, 6);

    const after = store.layout.cells.find((c) => c.id === target.id)!;
    expect(after.colSpan).toBe(10);
    expect(after.rowSpan).toBe(6);
  });

  it('resizeCell clamps colSpan to the widget minimum', () => {
    const store = new DashboardLayoutStore();
    const speed = store.layout.cells.find((c) => c.type === 'speed')!;
    const min = getWidget('speed')!.minColSpan;

    store.resizeCell(speed.id, 1, 4);

    const after = store.layout.cells.find((c) => c.id === speed.id)!;
    expect(after.colSpan).toBe(min);
  });

  it('resizeCell clamps colSpan so the cell does not overflow the grid', () => {
    const store = new DashboardLayoutStore();
    // shift starts at col 1 colSpan 24; ask for 99 and the clamp must keep
    // it at 24 (1 + 24 - 1 = 24 = BENTO_GRID_COLUMNS).
    const shift = store.layout.cells.find((c) => c.type === 'shift')!;

    store.resizeCell(shift.id, 99, 1);

    const after = store.layout.cells.find((c) => c.id === shift.id)!;
    expect(after.colSpan).toBe(BENTO_GRID_COLUMNS);
  });

  it('resizeCell clamps rowSpan to the widget minimum', () => {
    const store = new DashboardLayoutStore();
    const speed = store.layout.cells.find((c) => c.type === 'speed')!;
    const min = getWidget('speed')!.minRowSpan;

    store.resizeCell(speed.id, 6, 0);

    const after = store.layout.cells.find((c) => c.id === speed.id)!;
    expect(after.rowSpan).toBe(min);
  });

  it('resizeCell throws on an unknown cell id', () => {
    const store = new DashboardLayoutStore();
    expect(() => store.resizeCell('not-a-cell', 4, 4)).toThrow(/unknown cell id/);
  });

  // resizeCellWithDisplacement -------------------------------------------

  // Helper: install a hand-built layout via setLayout. Avoids relying on
  // DEFAULT_LAYOUT geometry for tests that need a precise occupancy.
  function installLayout(store: InstanceType<typeof DashboardLayoutStore>, cells: Array<{ id: string; type: string; col: number; row: number; colSpan: number; rowSpan: number }>): void {
    store.setLayout({
      schemaVersion: DASHBOARD_LAYOUT_SCHEMA_VERSION,
      cells: cells.map((c) => ({ ...c, config: {} })),
    });
  }

  it('resizeCellWithDisplacement commits a non-colliding grow without moving siblings', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 4, rowSpan: 2 },
      { id: 'B', type: 'rpm', col: 1, row: 10, colSpan: 4, rowSpan: 2 },
    ]);

    store.resizeCellWithDisplacement('A', 6, 3);
    const a = store.layout.cells.find((c) => c.id === 'A')!;
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    expect(a.colSpan).toBe(6);
    expect(a.rowSpan).toBe(3);
    expect(b.col).toBe(1);
    expect(b.row).toBe(10);
  });

  it('resizeCellWithDisplacement relocates a single collider to free space', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 4, rowSpan: 2 },
      // B sits one row below A; growing A's rowSpan to 3 overlaps B.
      { id: 'B', type: 'rpm', col: 1, row: 3, colSpan: 4, rowSpan: 2 },
    ]);

    store.resizeCellWithDisplacement('A', 4, 3);
    const a = store.layout.cells.find((c) => c.id === 'A')!;
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    expect(a.rowSpan).toBe(3);
    // B moved somewhere that no longer overlaps A's new (1,1,4,3) rect.
    expect(b.row >= 4 || b.col >= 5).toBe(true);
  });

  it('resizeCellWithDisplacement relocates two colliders when both fit', () => {
    const store = new DashboardLayoutStore();
    // B and C tile the row immediately under A; growing A to rowSpan=3
    // overlaps both within A's column band.
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 6, rowSpan: 2 },
      { id: 'B', type: 'rpm', col: 1, row: 3, colSpan: 3, rowSpan: 1 },
      { id: 'C', type: 'gear', col: 4, row: 3, colSpan: 3, rowSpan: 1 },
    ]);

    store.resizeCellWithDisplacement('A', 6, 3);
    const a = store.layout.cells.find((c) => c.id === 'A')!;
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    const c = store.layout.cells.find((c) => c.id === 'C')!;
    expect(a.rowSpan).toBe(3);
    const overlapsA = (cell: typeof b) =>
      cell.col <= 6 && cell.col + cell.colSpan - 1 >= 1 &&
      cell.row <= 3 && cell.row + cell.rowSpan - 1 >= 1;
    expect(overlapsA(b)).toBe(false);
    expect(overlapsA(c)).toBe(false);
    // Atomic: every original cell id is still present exactly once.
    expect(store.layout.cells.map((x) => x.id).sort()).toEqual(['A', 'B', 'C']);
  });

  it('resizeCellWithDisplacement shrinking never collides and never displaces', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 8, rowSpan: 6 },
      { id: 'B', type: 'rpm', col: 1, row: 10, colSpan: 8, rowSpan: 4 },
    ]);

    // Shrink to the widget's stated minimum (4x3 for speed) so the clamp
    // does not silently inflate the requested span and mask the no-collide
    // path under test.
    store.resizeCellWithDisplacement('A', 4, 3);
    const a = store.layout.cells.find((c) => c.id === 'A')!;
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    expect(a.colSpan).toBe(4);
    expect(a.rowSpan).toBe(3);
    // B is byte-identical to before - shrink path must not touch siblings.
    expect(b.col).toBe(1);
    expect(b.row).toBe(10);
    expect(b.colSpan).toBe(8);
    expect(b.rowSpan).toBe(4);
  });

  // No-fit-anywhere case: firstFit currently auto-grows below the layout's
  // max row, so every collider finds a slot in this codebase. The bool
  // return + abort path in resizeCellWithDisplacement is defense-in-depth
  // for a future tightening of firstFit's contract. Testing it today would
  // require either mocking firstFit (testing implementation, not behaviour)
  // or extending firstFit with a bounded variant (out of scope per brief).

  it('resizeCellWithDisplacement displaces all colliders, not just the first', () => {
    const store = new DashboardLayoutStore();
    // B (row 3) and C (row 4) both fall under A when A grows to rowSpan 4.
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 4, rowSpan: 2 },
      { id: 'B', type: 'rpm',   col: 1, row: 3, colSpan: 4, rowSpan: 1 },
      { id: 'C', type: 'gear',  col: 1, row: 4, colSpan: 4, rowSpan: 1 },
    ]);

    store.resizeCellWithDisplacement('A', 4, 4);
    const a = store.layout.cells.find((c) => c.id === 'A')!;
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    const c = store.layout.cells.find((c) => c.id === 'C')!;
    expect(a.rowSpan).toBe(4);
    // A now spans rows 1-4; both B and C must have moved out of that band.
    const inAColBand = (cell: typeof b) =>
      cell.col <= 4 && cell.col + cell.colSpan - 1 >= 1;
    expect(b.row >= 5 || !inAColBand(b)).toBe(true);
    expect(c.row >= 5 || !inAColBand(c)).toBe(true);
  });

  it('resizeCellWithDisplacement: displaced cells never overlap any other cell', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 6, rowSpan: 2 },
      { id: 'B', type: 'rpm',   col: 1, row: 3, colSpan: 3, rowSpan: 1 },
      { id: 'C', type: 'gear',  col: 4, row: 3, colSpan: 3, rowSpan: 1 },
      // Pre-existing tenant beneath the colliders to make displacement
      // non-trivial - relocated cells must dodge it.
      { id: 'D', type: 'shift', col: 1, row: 4, colSpan: 6, rowSpan: 1 },
    ]);

    store.resizeCellWithDisplacement('A', 6, 3);
    // Pairwise: no two cells in the final layout overlap.
    const cells = store.layout.cells;
    for (let i = 0; i < cells.length; i++) {
      for (let j = i + 1; j < cells.length; j++) {
        const a = cells[i];
        const b = cells[j];
        const overlap =
          a.col <= b.col + b.colSpan - 1 &&
          a.col + a.colSpan - 1 >= b.col &&
          a.row <= b.row + b.rowSpan - 1 &&
          a.row + a.rowSpan - 1 >= b.row;
        expect(overlap, `${a.id} overlaps ${b.id}`).toBe(false);
      }
    }
  });

  it('resizeCellWithDisplacement: grow into one collider with free space below moves only that collider', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 4, rowSpan: 2 },
      { id: 'B', type: 'rpm',   col: 1, row: 3, colSpan: 4, rowSpan: 1 },
      // C lives far away in column space, untouched by A's growth.
      { id: 'C', type: 'gear',  col: 20, row: 1, colSpan: 4, rowSpan: 4 },
    ]);

    store.resizeCellWithDisplacement('A', 4, 3);
    const c = store.layout.cells.find((cell) => cell.id === 'C')!;
    // C was not a collider; its geometry must be byte-identical to before.
    expect(c.col).toBe(20);
    expect(c.row).toBe(1);
    expect(c.colSpan).toBe(4);
    expect(c.rowSpan).toBe(4);
    const b = store.layout.cells.find((cell) => cell.id === 'B')!;
    // B was the only collider; it must have moved out of A's new (1,1,4,3) rect.
    const overlapsA =
      b.col <= 4 && b.col + b.colSpan - 1 >= 1 &&
      b.row <= 3 && b.row + b.rowSpan - 1 >= 1;
    expect(overlapsA).toBe(false);
  });

  // Directional displacement -----------------------------------------------

  // Pairwise non-overlap helper. Reads the final layout and asserts no two
  // cells overlap. Reused by the directional tests below.
  function expectNoPairwiseOverlap(
    cells: ReadonlyArray<{ col: number; row: number; colSpan: number; rowSpan: number; id: string }>,
  ): void {
    for (let i = 0; i < cells.length; i++) {
      for (let j = i + 1; j < cells.length; j++) {
        const a = cells[i];
        const b = cells[j];
        const overlap =
          a.col <= b.col + b.colSpan - 1 &&
          a.col + a.colSpan - 1 >= b.col &&
          a.row <= b.row + b.rowSpan - 1 &&
          a.row + a.rowSpan - 1 >= b.row;
        expect(overlap, `${a.id} overlaps ${b.id}`).toBe(false);
      }
    }
  }

  it('resizeCellWithDisplacement: vertical grow pushes colliders down, not sideways', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 3, rowSpan: 2 },
      { id: 'B', type: 'rpm',   col: 1, row: 3, colSpan: 3, rowSpan: 2 },
      // C is in the same row as B but far right - not a collider, must stay put.
      { id: 'C', type: 'gear',  col: 7, row: 3, colSpan: 3, rowSpan: 2 },
    ]);

    store.resizeCellWithDisplacement('A', 3, 4);
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    const c = store.layout.cells.find((c) => c.id === 'C')!;
    expect(b.col).toBe(1);
    expect(b.row).toBeGreaterThanOrEqual(5);
    // C was not a collider; geometry untouched.
    expect(c.col).toBe(7);
    expect(c.row).toBe(3);
    expectNoPairwiseOverlap(store.layout.cells);
  });

  it('resizeCellWithDisplacement: horizontal grow pushes colliders right, not down', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 3, rowSpan: 3 },
      { id: 'B', type: 'rpm',   col: 4, row: 1, colSpan: 3, rowSpan: 3 },
      // C is below B - not a collider when A grows horizontally.
      { id: 'C', type: 'gear',  col: 4, row: 5, colSpan: 3, rowSpan: 3 },
    ]);

    store.resizeCellWithDisplacement('A', 6, 3);
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    const c = store.layout.cells.find((c) => c.id === 'C')!;
    expect(b.row).toBe(1);
    expect(b.col).toBeGreaterThanOrEqual(7);
    expect(c.col).toBe(4);
    expect(c.row).toBe(5);
    expectNoPairwiseOverlap(store.layout.cells);
  });

  it('resizeCellWithDisplacement: falls back to firstFit when preferred direction is blocked', () => {
    const store = new DashboardLayoutStore();
    // Horizontal grow → direction=right. B sits at the rightmost columns
    // with no room to its right (col 22 + colSpan 3 already touches col 24),
    // so firstFitInRow returns null and the fallback to firstFit kicks in.
    installLayout(store, [
      { id: 'A', type: 'shift', col: 1,  row: 1, colSpan: 21, rowSpan: 3 },
      { id: 'B', type: 'gear',  col: 22, row: 1, colSpan: 3,  rowSpan: 3 },
    ]);

    store.resizeCellWithDisplacement('A', 22, 3);
    const a = store.layout.cells.find((c) => c.id === 'A')!;
    const b = store.layout.cells.find((c) => c.id === 'B')!;
    expect(a.colSpan).toBe(22);
    // B can no longer sit at (22, 1) - fallback placed it somewhere else.
    expect(b.col === 22 && b.row === 1).toBe(false);
    expectNoPairwiseOverlap(store.layout.cells);
  });

  it('resizeCellWithDisplacement: equal grow defaults to down direction', () => {
    const store = new DashboardLayoutStore();
    installLayout(store, [
      { id: 'A', type: 'speed', col: 1, row: 1, colSpan: 2, rowSpan: 2 },
      { id: 'B', type: 'rpm',   col: 1, row: 3, colSpan: 2, rowSpan: 2 },
      { id: 'C', type: 'gear',  col: 3, row: 1, colSpan: 2, rowSpan: 2 },
    ]);

    store.resizeCellWithDisplacement('A', 3, 3);
    const a = store.layout.cells.find((c) => c.id === 'A')!;
    // 'speed' widget has minColSpan 4, so the requested 3 inflates - the
    // raw-arg direction (dCol=1, dRow=1) still resolves to 'down' regardless.
    expect(a.colSpan).toBeGreaterThanOrEqual(3);
    expect(a.rowSpan).toBe(3);
    // No pairwise overlap regardless of where B and C land.
    expectNoPairwiseOverlap(store.layout.cells);
  });

  // setLayout / reset -----------------------------------------------------

  it('setLayout replaces the layout when schemaVersion matches', () => {
    const store = new DashboardLayoutStore();
    const next = {
      schemaVersion: DASHBOARD_LAYOUT_SCHEMA_VERSION,
      cells: [
        { id: 'a', type: 'speed', col: 1, row: 1, colSpan: 6, rowSpan: 4, config: {} },
      ],
    };

    store.setLayout(next);

    // Svelte's $state proxy wraps the object, so identity is lost - assert
    // structural equality instead.
    expect(store.layout).toEqual(next);
  });

  it('setLayout throws on a schemaVersion mismatch', () => {
    const store = new DashboardLayoutStore();
    expect(() =>
      store.setLayout({
        // Cast through unknown: the runtime guard is the whole point of the test.
        schemaVersion: 2,
        cells: [],
      } as unknown as Parameters<typeof store.setLayout>[0]),
    ).toThrow(/schema mismatch/);
  });

  it('reset returns the layout to a fresh DEFAULT_LAYOUT clone', () => {
    const store = new DashboardLayoutStore();
    store.removeCell(store.layout.cells[0].id);
    expect(store.layout.cells.length).toBe(DEFAULT_LAYOUT.cells.length - 1);

    store.reset();

    expect(store.layout.cells.map((c) => c.type)).toEqual(
      DEFAULT_LAYOUT.cells.map((c) => c.type),
    );
    expect(store.layout).not.toBe(DEFAULT_LAYOUT);
    expect(store.layout.cells).not.toBe(DEFAULT_LAYOUT.cells);
  });
});
