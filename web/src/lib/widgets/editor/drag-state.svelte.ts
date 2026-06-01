// In-flight drag intent shared between the drag source (palette chip or
// cell) and the dashboard's drop target. DataTransfer would seem the
// natural home for this, but browsers suppress `getData()` on every event
// except `drop`, so the dashboard's `dragover` handler cannot read the
// payload it needs to render an honest ghost (real footprint, real type,
// correct self-exclusion). A module-level singleton keeps the two ends
// in sync without piping props through the registry.
class DragState {
  paletteType = $state<string | null>(null);
  cellId = $state<string | null>(null);
  // Grab offset in grid units: how many cols/rows INTO the source widget
  // the cursor was when the drag began. The dashboard subtracts these
  // from the cursor's cell so the ghost (and final drop) anchor to the
  // widget's original top-left, not to wherever inside the widget the
  // user grabbed. Palette drags grab at (0,0) by definition - the chip
  // is the size of one cell - so both paths use the same math.
  grabColOffset = $state(0);
  grabRowOffset = $state(0);

  startPalette(type: string): void {
    this.paletteType = type;
    this.cellId = null;
    this.grabColOffset = 0;
    this.grabRowOffset = 0;
  }

  startCell(id: string, grabColOffset: number, grabRowOffset: number): void {
    this.cellId = id;
    this.paletteType = null;
    this.grabColOffset = grabColOffset;
    this.grabRowOffset = grabRowOffset;
  }

  end(): void {
    this.paletteType = null;
    this.cellId = null;
    this.grabColOffset = 0;
    this.grabRowOffset = 0;
  }
}

export const dragState = new DragState();
