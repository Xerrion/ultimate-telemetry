<script lang="ts">
  import type { TelemetryFrame, WheelState } from '../telemetry';
  import { brakeTempColor } from '../viz/color';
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

  // F1 carbon-carbon brakes peak at 1000–1200°C under heavy braking; only
  // pulse at the upper end of that window so routine hot laps stay calm and
  // the glow signals a genuinely alarming temperature. The ~40°C dead band
  // between ON and OFF absorbs the ±10–30°C frame-to-frame jitter of
  // carbon-carbon temps under sustained braking, so the 1.4s tire-glow
  // keyframe doesn't restart mid-animation when readings hover at the edge.
  const BRAKE_HOT_ON_C = 1100;
  const BRAKE_HOT_OFF_C = 1060;

  const pulseOn = $state<Record<Corner, boolean>>({
    fl: false,
    fr: false,
    rl: false,
    rr: false
  });

  function cellOf(c: Corner): WheelState | undefined {
    return frame?.wheels?.[c];
  }

  // Brake-temp color drives a thin top-accent strip rather than the full
  // background; the cell itself reads as a dashboard panel first and a
  // viz second, restoring visual parity with every other widget.
  function accentOf(c: Corner): string {
    const t = cellOf(c)?.brakeTempC;
    if (t === undefined) return 'var(--border)';
    return brakeTempColor(t);
  }

  $effect(() => {
    for (const c of CORNERS) {
      const t = cellOf(c)?.brakeTempC;
      if (t === undefined) {
        pulseOn[c] = false;
      } else if (t > BRAKE_HOT_ON_C) {
        pulseOn[c] = true;
      } else if (t < BRAKE_HOT_OFF_C) {
        pulseOn[c] = false;
      }
    }
  });
</script>

{#if frame?.wheels}
  <div class="panel">
    <div class="panel-label">Brake °C</div>
    <div class="grid">
      {#each CORNERS as c (c)}
        {@const w = cellOf(c)}
        <div
          class="cell"
          class:empty={w === undefined}
          class:pulse={pulseOn[c]}
          style:--accent-color={accentOf(c)}
        >
          <div class="corner">{LABEL[c]}</div>
          <div class="big mono">
            {#if w?.brakeTempC !== undefined}
              <SmoothedReadout
                value={w.brakeTempC}
                halflifeMs={200}
                unit="°C"
                format={(n) => n.toFixed(0)}
              />
            {:else}
              <span class="muted">—</span>
            {/if}
          </div>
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
  .muted { opacity: 0.5; }
  .pulse { animation: tire-glow 1.4s ease-in-out infinite; }
  @keyframes tire-glow {
    0%, 100% { filter: drop-shadow(0 0 0 rgba(255, 59, 46, 0)); }
    50%      { filter: drop-shadow(0 0 6px rgba(255, 59, 46, 0.9)); }
  }
  @media (prefers-reduced-motion: reduce) {
    .pulse { animation: none; }
    .cell::before { transition: none; }
  }
</style>
