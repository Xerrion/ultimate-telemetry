<script lang="ts">
  import type { TelemetryFrame, WheelState } from '../telemetry';
  import { surfaceTempColor } from '../viz/color';
  import { Smoothed, clamp01 } from '../animation.svelte';
  import SmoothedReadout from './SmoothedReadout.svelte';

  interface Props {
    frame: TelemetryFrame | null;
  }

  const { frame }: Props = $props();

  type Corner = 'fl' | 'fr' | 'rl' | 'rr';
  const CORNERS: Corner[] = ['fl', 'fr', 'rl', 'rr'];
  const LABEL: Record<Corner, string> = {
    fl: 'Front Left',
    fr: 'Front Right',
    rl: 'Rear Left',
    rr: 'Rear Right'
  };

  const SURFACE_HOT_C = 110;

  // One Smoothed per corner for the slip overbar; the SmoothedReadout below
  // handles the temperature text on its own halflife.
  // svelte-ignore state_referenced_locally
  const slipSmoothers: Record<Corner, Smoothed> = {
    fl: new Smoothed(0, 120),
    fr: new Smoothed(0, 120),
    rl: new Smoothed(0, 120),
    rr: new Smoothed(0, 120)
  };

  $effect(() => {
    const wheels = frame?.wheels;
    for (const c of CORNERS) {
      const slip = Math.abs(wheels?.[c]?.slipRatio ?? 0);
      slipSmoothers[c].target(clamp01(slip * 4));
    }
  });

  $effect(() => () => {
    for (const c of CORNERS) slipSmoothers[c].dispose();
  });

  function cellOf(c: Corner): WheelState | undefined {
    return frame?.wheels?.[c];
  }

  // Temperature color is no longer the cell's full background (that washed
  // the panel into bright cyan/blue at cold temps and broke the dashboard's
  // dark-card visual language). Instead the color drives a thin top-accent
  // strip - same data signal, but the corner reads as a dashboard panel
  // first and a viz second.
  function accentOf(c: Corner): string {
    const t = cellOf(c)?.surfaceTempC;
    if (t === undefined) return 'var(--border)';
    return surfaceTempColor(t);
  }
  function isHot(c: Corner): boolean {
    const t = cellOf(c)?.surfaceTempC;
    return t !== undefined && t > SURFACE_HOT_C;
  }
</script>

{#if frame?.wheels}
  <div class="panel">
    <div class="panel-label">Surface °C</div>
    <div class="grid">
      {#each CORNERS as c (c)}
        {@const w = cellOf(c)}
        <div
          class="cell"
          class:empty={w === undefined}
          class:pulse={isHot(c)}
          style:--accent-color={accentOf(c)}
        >
          <div class="corner">{LABEL[c]}</div>
          <div class="big mono">
            {#if w?.surfaceTempC !== undefined}
              <SmoothedReadout
                value={w.surfaceTempC}
                halflifeMs={200}
                unit="°C"
                format={(n) => n.toFixed(0)}
              />
            {:else}
              <span class="muted">—</span>
            {/if}
          </div>
          {#if w?.tirePressureKpa !== undefined}
            <div class="sub mono">
              <SmoothedReadout
                value={w.tirePressureKpa * 0.145}
                halflifeMs={200}
                unit="psi"
                format={(n) => n.toFixed(1)}
              />
            </div>
          {/if}
          <div class="slipbar" style:width="{slipSmoothers[c].value * 100}%"></div>
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    min-height: 0;
    height: 100%;
  }
  .panel-label {
    font-family: var(--font-display);
    font-size: var(--text-caption);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-mute);
    line-height: 1;
  }
  .grid {
    flex: 1;
    display: grid;
    grid-template-columns: 1fr 1fr;
    grid-template-rows: 1fr 1fr;
    gap: var(--space-2);
    min-height: 0;
  }
  .cell {
    position: relative;
    padding: var(--space-2) var(--space-3) var(--space-3);
    border-radius: 8px;
    background-color: var(--surface-elev);
    border: 1px solid var(--border);
    color: var(--text);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 0.05rem;
    min-height: 0;
    min-width: 0;
  }
  /* Temperature color as a 3px top strip - the only place the viz hue
     shows. Empty corners fall back to --border so the strip is invisible. */
  .cell::before {
    content: '';
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 3px;
    background-color: var(--accent-color, var(--border));
    transition: background-color 220ms var(--ease-out);
  }
  .cell.empty { color: var(--text-mute); }
  .corner {
    font-family: var(--font-display);
    font-size: clamp(0.5rem, 2cqi, 0.75rem);
    line-height: 1;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--text-dim);
    white-space: nowrap;
  }
  .empty .corner { color: var(--text-mute); }
  .big {
    font-size: clamp(0.85rem, 5cqi, 1.6rem);
    font-weight: 700;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }
  .big :global(.mono) { font-weight: 700; }
  .big :global(.unit) { color: var(--text-mute); }
  .sub {
    margin-top: 0.15rem;
    font-size: var(--text-xs);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }
  .sub :global(.unit) { color: var(--text-mute); }
  .muted { opacity: 0.5; }
  .slipbar {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 3px;
    background-color: var(--accent);
    transition: width var(--dur-fast) linear;
  }
  .pulse { animation: tire-glow 1.4s ease-in-out infinite; }
  @keyframes tire-glow {
    0%, 100% { filter: drop-shadow(0 0 0 rgba(255, 59, 46, 0)); }
    50%      { filter: drop-shadow(0 0 6px rgba(255, 59, 46, 0.9)); }
  }
  @media (prefers-reduced-motion: reduce) {
    .pulse { animation: none; }
    .cell::before, .slipbar { transition: none; }
  }
</style>
