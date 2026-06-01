<script lang="ts">
  import { BENTO_GRID_COLUMNS, BENTO_ROW_HEIGHT_PX } from '../bento';

  interface Props {
    /** Highest row currently occupied; the overlay extends `maxRow + 4` rows
     *  so an empty drop zone is always visible below the existing layout. */
    maxRow: number;
  }
  const { maxRow }: Props = $props();

  let host = $state<HTMLDivElement | null>(null);
  let width = $state(0);
  let height = $state(0);
  let gap = $state(0);

  const rows = $derived(Math.max(maxRow, 4) + 4);

  // Read live geometry so the gridlines snap to actual cell boundaries. A
  // unit-stride viewBox (0..24) stretched non-uniformly would drift up to
  // `gap` pixels in the middle because `trackWidth + gap != trackWidth` -
  // the only way to land on real cell edges is to draw in pixel units.
  // Observe the host (size changes when the dashboard reflows) AND the
  // parent grid (gap changes if a theme rebuilds the token).
  $effect(() => {
    const el = host;
    if (el === null) return;
    const parent = el.parentElement;
    if (parent === null) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      width = r.width;
      height = r.height;
      gap = parseFloat(getComputedStyle(parent).gap) || 0;
    };
    update();
    const obs = new ResizeObserver(update);
    obs.observe(el);
    obs.observe(parent);
    return () => obs.disconnect();
  });

  const trackWidth = $derived(
    width > 0
      ? (width - (BENTO_GRID_COLUMNS - 1) * gap) / BENTO_GRID_COLUMNS
      : 0,
  );
  // Vertical line i (1..cols-1) sits in the middle of gap i so the line
  // visually separates the two adjacent tracks without biasing either side.
  const verticals = $derived(
    trackWidth > 0
      ? Array.from(
          { length: BENTO_GRID_COLUMNS - 1 },
          (_, i) => (i + 1) * trackWidth + (i + 0.5) * gap,
        )
      : [],
  );
  // Horizontal line j (1..rows-1) sits in the middle of row-gap j.
  const horizontals = $derived(
    Array.from(
      { length: rows - 1 },
      (_, j) => (j + 1) * BENTO_ROW_HEIGHT_PX + (j + 0.5) * gap,
    ),
  );
</script>

<!-- Host inset matches .dashboard's own padding so the SVG sits exactly
     over the grid's content area. Hardcoding the tokens here is acceptable
     because this component is editor-internal and used only inside
     .dashboard - if dashboard padding changes both move together. -->
<div class="gridlines" bind:this={host} aria-hidden="true">
  {#if width > 0 && height > 0}
    <svg
      width="100%"
      height="100%"
      viewBox="0 0 {width} {height}"
      preserveAspectRatio="none"
    >
      {#each verticals as x (x)}
        <line x1={x} y1={0} x2={x} y2={height} />
      {/each}
      {#each horizontals as y (y)}
        <line x1={0} y1={y} x2={width} y2={y} />
      {/each}
    </svg>
  {/if}
</div>

<style>
  .gridlines {
    position: absolute;
    top: var(--space-4);
    right: var(--space-6);
    bottom: var(--space-5);
    left: var(--space-6);
    pointer-events: none;
    z-index: 1;
  }
  .gridlines svg {
    display: block;
    overflow: hidden;
  }
  .gridlines line {
    stroke: var(--border);
    stroke-width: 1;
    stroke-dasharray: 1 3;
    vector-effect: non-scaling-stroke;
  }
</style>
