import { invoke } from '@tauri-apps/api/core';
import { BENTO_GRID_COLUMNS } from './bento';
import { DASHBOARD_LAYOUT_SCHEMA_VERSION, DEFAULT_LAYOUT } from './default-layout';
import { firstFit, firstFitInColumn, firstFitInRow, wouldCollide } from './editor/bento-geometry';
import { getWidget } from './registry';
import type { DashboardLayout, WidgetCell } from './types';

// Backend `DashboardLayoutSchema` widens `schemaVersion` to `number` on the
// wire. The frontend `DashboardLayout` keeps the literal `3` so the default
// layout typechecks; we widen at the boundary and re-narrow when assigning.
interface BackendLayout {
  schemaVersion: number;
  cells: WidgetCell[];
}

const GET_LAYOUT_CMD = 'get_dashboard_layout';
const SAVE_LAYOUT_CMD = 'save_dashboard_layout';

function cloneDefaultLayout(): DashboardLayout {
  // Deep-clone so the singleton `DEFAULT_LAYOUT` is never mutated by a
  // subsequent mutator or `reset` cycle. JSON is sufficient because every
  // field is JSON-serializable by contract (cells include `config: unknown`
  // which the type contract pins as JSON).
  return JSON.parse(JSON.stringify(DEFAULT_LAYOUT)) as DashboardLayout;
}

function clampCol(col: number): number {
  return Math.max(1, Math.min(BENTO_GRID_COLUMNS, Math.trunc(col)));
}

function clampRow(row: number): number {
  // No upper bound on row - the grid auto-grows. Floor at 1 only.
  return Math.max(1, Math.trunc(row));
}

function clampColSpan(col: number, colSpan: number, minColSpan: number): number {
  // ColSpan must (a) honour the widget's stated minimum and (b) keep the
  // cell within the 24-col grid given its current `col`. Round 2's editor
  // will surface this as a snap-clamp; for Round 1 the renderer never
  // calls resize and the seeded layout is hand-verified, so this is a
  // belt-and-braces guard against future mutator misuse.
  const maxByGrid = BENTO_GRID_COLUMNS - col + 1;
  return Math.max(minColSpan, Math.min(maxByGrid, Math.trunc(colSpan)));
}

function clampRowSpan(rowSpan: number, minRowSpan: number): number {
  return Math.max(minRowSpan, Math.trunc(rowSpan));
}

export class DashboardLayoutStore {
  layout = $state<DashboardLayout>(cloneDefaultLayout());
  loaded = $state(false);
  error = $state<string | null>(null);
  // Edit-mode lives on the singleton because the topbar toggle, the dashboard
  // renderer, and the (Round 2) editor overlay all read it; lifting it here
  // avoids a separate shared-state module just for one boolean.
  editMode = $state(false);

  async load(): Promise<void> {
    try {
      const backend = await invoke<BackendLayout>(GET_LAYOUT_CMD);
      // First-run / post-reset seeding: backend returns an empty layout when
      // the file did not exist or was reset by a schema-mismatch backup. The
      // user-facing default lives on the frontend, so we hydrate from there
      // rather than render an empty dashboard.
      // Known limitation: first-run-empty and user-emptied-everything are
      // indistinguishable across the wire shape, so a user who removes every
      // cell then reloads will see the default reappear. Accepted in v3.
      if (backend.cells.length === 0) {
        this.layout = cloneDefaultLayout();
      } else {
        this.layout = {
          schemaVersion: DASHBOARD_LAYOUT_SCHEMA_VERSION,
          cells: backend.cells,
        };
      }
      this.loaded = true;
      this.error = null;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }
  }

  async save(): Promise<void> {
    try {
      await invoke(SAVE_LAYOUT_CMD, { layout: this.layout });
      this.error = null;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }
  }

  // Mutators below clamp to grid bounds and the widget's min spans but do
  // NOT enforce non-overlap; that policy belongs to the Round 2 editor,
  // which previews placement against existing cells and refuses a drop on
  // collision. Saving an overlapping layout will fail loud in the Rust
  // validator.

  addCell(type: string, col: number, row: number): void {
    const def = getWidget(type);
    if (def === undefined) {
      // Creating a cell of an unregistered type would render as a missing-
      // widget placeholder and survive saves - fail loud at the mutator so
      // editor bugs surface immediately instead of after a reload.
      throw new Error(`unknown widget type: ${type}`);
    }
    const startCol = clampCol(col);
    const cell: WidgetCell = {
      id: crypto.randomUUID(),
      type,
      col: startCol,
      row: clampRow(row),
      colSpan: clampColSpan(startCol, def.defaultColSpan, def.minColSpan),
      rowSpan: clampRowSpan(def.defaultRowSpan, def.minRowSpan),
      // Structured-clone keeps `defaultConfig` immutable across additions -
      // otherwise two cells of the same type would share a config object.
      config: structuredClone(def.defaultConfig),
    };
    this.layout = { ...this.layout, cells: [...this.layout.cells, cell] };
  }

  removeCell(cellId: string): void {
    const next = this.layout.cells.filter((c) => c.id !== cellId);
    if (next.length === this.layout.cells.length) {
      throw new Error(`unknown cell id: ${cellId}`);
    }
    this.layout = { ...this.layout, cells: next };
  }

  placeCell(cellId: string, col: number, row: number): void {
    let found = false;
    const startCol = clampCol(col);
    const cells = this.layout.cells.map((c) => {
      if (c.id !== cellId) return c;
      found = true;
      const def = getWidget(c.type);
      // Re-clamp colSpan against the new starting column so a placed cell
      // never silently runs off the right edge after a move.
      const minColSpan = def?.minColSpan ?? 1;
      return {
        ...c,
        col: startCol,
        row: clampRow(row),
        colSpan: clampColSpan(startCol, c.colSpan, minColSpan),
      };
    });
    if (!found) throw new Error(`unknown cell id: ${cellId}`);
    this.layout = { ...this.layout, cells };
  }

  resizeCell(cellId: string, colSpan: number, rowSpan: number): void {
    let found = false;
    const cells = this.layout.cells.map((c) => {
      if (c.id !== cellId) return c;
      found = true;
      const def = getWidget(c.type);
      const minColSpan = def?.minColSpan ?? 1;
      const minRowSpan = def?.minRowSpan ?? 1;
      return {
        ...c,
        colSpan: clampColSpan(c.col, colSpan, minColSpan),
        rowSpan: clampRowSpan(rowSpan, minRowSpan),
      };
    });
    if (!found) throw new Error(`unknown cell id: ${cellId}`);
    this.layout = { ...this.layout, cells };
  }

  /**
   * Resize a cell, displacing any colliders to the first free slot found by
   * the directional packer (with `firstFit` as a fallback).
   *
   * Returns void. The pairwise overlap guard rejects the gesture silently
   * if any helper produces an overlap - this is a defensive safety net, not
   * an expected outcome. With the current packers it is provably never
   * triggered; the guard exists so a future regression in the geometry
   * helpers cannot ship a corrupted layout.
   *
   * Atomicity: the entire next cell list is computed before any commit, so
   * a mid-loop failure cannot leave the store partially mutated.
   */
  resizeCellWithDisplacement(
    cellId: string,
    colSpan: number,
    rowSpan: number,
  ): void {
    const self = this.layout.cells.find((c) => c.id === cellId);
    if (self === undefined) throw new Error(`unknown cell id: ${cellId}`);

    const def = getWidget(self.type);
    const newColSpan = clampColSpan(self.col, colSpan, def?.minColSpan ?? 1);
    const newRowSpan = clampRowSpan(rowSpan, def?.minRowSpan ?? 1);

    const candidate = {
      col: self.col,
      row: self.row,
      colSpan: newColSpan,
      rowSpan: newRowSpan,
    };
    const others = this.layout.cells.filter((c) => c.id !== cellId);
    const colliders = others.filter((c) => wouldCollide(candidate, [c]));

    // Direction of intent: which axis the gesture grew more drives where
    // displaced cells travel. Vertical (or tied) grows push DOWN in the
    // collider's column; horizontal grows push RIGHT in the collider's row.
    // Computed from the raw requested args (not the clamped values) so the
    // direction tracks user intent even when minColSpan/minRowSpan inflates
    // the actually-applied delta.
    const dCol = colSpan - self.colSpan;
    const dRow = rowSpan - self.rowSpan;
    const direction: 'down' | 'right' = dCol > dRow ? 'right' : 'down';

    // Fast path: a shrink (or any non-colliding grow) skips the firstFit
    // scan entirely. Same observable result as the displacement path with
    // an empty collider set, but cheaper and easier to reason about.
    if (colliders.length === 0) {
      this.setLayout({
        schemaVersion: this.layout.schemaVersion,
        cells: this.layout.cells.map((c) =>
          c.id === cellId
            ? { ...c, colSpan: newColSpan, rowSpan: newRowSpan }
            : c,
        ),
      });
      return;
    }

    // Working occupancy: every non-collider cell, plus self at its
    // candidate size. firstFit reads this as "occupied tracks" - colliders
    // are deliberately excluded because we are about to relocate them.
    const colliderIds = new Set(colliders.map((c) => c.id));
    const nonColliders = others.filter((c) => !colliderIds.has(c.id));
    const selfAtCandidate: WidgetCell = {
      ...self,
      colSpan: newColSpan,
      rowSpan: newRowSpan,
    };
    const working: WidgetCell[] = [...nonColliders, selfAtCandidate];

    // Deterministic top-left-first order so repeated displacements settle to
    // the same arrangement regardless of the original cell array order.
    const sorted = [...colliders].sort(
      (a, b) => a.row - b.row || a.col - b.col,
    );
    const relocated: WidgetCell[] = [];
    for (const c of sorted) {
      // Try the directional packer first; on null (the column/row band has
      // no fit inside its bounded search range) fall back to general
      // `firstFit`, which auto-grows below the layout's max row.
      const preferred =
        direction === 'down'
          ? firstFitInColumn(working, c.col, c.colSpan, c.rowSpan, c.row)
          : firstFitInRow(working, c.row, c.colSpan, c.rowSpan, c.col);
      const pos = preferred ?? firstFit(c.colSpan, c.rowSpan, working);
      const moved: WidgetCell = { ...c, col: pos.col, row: pos.row };
      relocated.push(moved);
      working.push(moved);
    }

    const relocatedById = new Map(relocated.map((c) => [c.id, c]));
    const nextCells = this.layout.cells.map((c) => {
      if (c.id === cellId) return selfAtCandidate;
      return relocatedById.get(c.id) ?? c;
    });

    // Pairwise overlap guard: reject the entire commit if any two cells in
    // the proposed layout overlap. Reuses `wouldCollide` so the overlap
    // predicate stays single-sourced. Atomic - we mutate nothing on abort.
    for (let i = 0; i < nextCells.length; i++) {
      const a = nextCells[i];
      const rest = nextCells.slice(i + 1);
      if (wouldCollide(a, rest)) return;
    }

    this.setLayout({
      schemaVersion: this.layout.schemaVersion,
      cells: nextCells,
    });
  }

  setLayout(next: DashboardLayout): void {
    // Wholesale replace - used by tests and (Round 2) import flow. The
    // schemaVersion check guards against a stale v2 fixture sneaking in.
    if (next.schemaVersion !== DASHBOARD_LAYOUT_SCHEMA_VERSION) {
      throw new Error(
        `layout schema mismatch: expected ${DASHBOARD_LAYOUT_SCHEMA_VERSION}, got ${next.schemaVersion}`,
      );
    }
    this.layout = next;
  }

  reset(): void {
    // route through setLayout so every wholesale replacement passes the schema guard
    this.setLayout(cloneDefaultLayout());
  }
}

export const dashboardLayout = new DashboardLayoutStore();
