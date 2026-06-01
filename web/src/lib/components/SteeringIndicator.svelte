<script lang="ts">
  import { Smoothed, clamp } from '../animation.svelte';
  import SmoothedReadout from './SmoothedReadout.svelte';

  interface Props {
    steering: number | undefined;
    /** Visual rotation amplitude in degrees for steering = ±1. */
    lockToLockDeg?: number;
  }

  const { steering, lockToLockDeg = 450 }: Props = $props();

  const smoothed = new Smoothed(0, 70);
  $effect(() => {
    smoothed.target(clamp(steering ?? 0, -1, 1));
  });
  $effect(() => () => smoothed.dispose());

  const angleDeg = $derived(smoothed.value * lockToLockDeg);
</script>

<div class="wheel-wrap card">
  <div class="label">Steering</div>
  <svg
    viewBox="0 0 120 120"
    class="wheel"
    style:transform="rotate({angleDeg}deg)"
    aria-label="Steering wheel"
  >
    <circle cx="60" cy="60" r="50" class="rim" />
    <circle cx="60" cy="60" r="40" class="rim-inner" />
    <line x1="60" y1="60" x2="60" y2="14" class="spoke" />
    <line x1="60" y1="60" x2="22" y2="82" class="spoke" />
    <line x1="60" y1="60" x2="98" y2="82" class="spoke" />
    <circle cx="60" cy="60" r="10" class="hub" />
    <line x1="56" y1="14" x2="64" y2="14" class="top-marker" />
  </svg>
  <div class="value">
    <SmoothedReadout
      value={steering}
      format={(n) => (n * 100).toFixed(0)}
      unit="%"
      halflifeMs={70}
    />
  </div>
</div>

<style>
  .wheel-wrap {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    min-height: 0;
  }
  .label {
    font-family: var(--font-display);
    font-size: var(--text-caption);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-mute);
    line-height: 1;
  }
  /* Fill the remaining cell height between caption + readout. The SVG's
     default preserveAspectRatio="xMidYMid meet" keeps the wheel square
     and centred inside whatever rectangle flex hands it - no width cap
     needed. */
  .wheel {
    flex: 1;
    min-height: 0;
    width: 100%;
    height: 100%;
    transition: transform var(--dur-fast) linear;
  }
  .rim {
    fill: none;
    stroke: rgba(255, 255, 255, 0.5);
    stroke-width: 6;
  }
  .rim-inner {
    fill: none;
    stroke: rgba(255, 255, 255, 0.12);
    stroke-width: 1;
  }
  .spoke {
    stroke: rgba(255, 255, 255, 0.7);
    stroke-width: 5;
    stroke-linecap: round;
  }
  .hub {
    fill: var(--surface);
    stroke: var(--accent);
    stroke-width: 1.5;
  }
  .top-marker {
    stroke: var(--accent);
    stroke-width: 3;
    stroke-linecap: round;
  }
  .value {
    font-size: clamp(0.7rem, 4cqi, 1.25rem);
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }
</style>
