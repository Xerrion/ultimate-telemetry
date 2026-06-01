<script lang="ts">
  import { Smoothed, clamp01 } from '../animation.svelte';
  import SmoothedReadout from './SmoothedReadout.svelte';

  interface Props {
    label: string;
    value: number | undefined;
    min?: number;
    max?: number;
    unit?: string;
    format?: (n: number) => string;
  }

  const {
    label,
    value,
    min = 0,
    max = 1,
    unit = '',
    format
  }: Props = $props();

  // Bar fill needs its own smoother because the visual element transforms
  // continuously; SmoothedReadout owns the textual readout independently.
  // svelte-ignore state_referenced_locally
  const fillSmoothed = new Smoothed(value ?? min, 120);

  $effect(() => {
    fillSmoothed.target(value ?? min);
  });

  $effect(() => () => fillSmoothed.dispose());

  const range = $derived(Math.max(1e-9, max - min));
  const pct = $derived(clamp01((fillSmoothed.value - min) / range));
  const flashKey = $derived(value === undefined ? -1 : Math.floor(value));
</script>

<div class="gauge card">
  <div class="head">
    <span class="label">{label}</span>
    {#key flashKey}
      <span class="readout">
        <SmoothedReadout {value} {format} {unit} halflifeMs={120} />
      </span>
    {/key}
  </div>
  <div
    class="track"
    role="meter"
    aria-label={label}
    aria-valuemin={min}
    aria-valuemax={max}
    aria-valuenow={fillSmoothed.value}
  >
    <div class="fill" style:transform="scaleX({pct})"></div>
  </div>
</div>

<style>
  .gauge {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: var(--space-4);
  }
  .label {
    font-family: var(--font-display);
    font-size: clamp(0.55rem, 2.5cqi, 0.85rem);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-mute);
    line-height: 1;
  }
  .readout {
    font-size: clamp(0.8rem, 3.5cqi, 1.2rem);
    color: var(--text);
    font-variant-numeric: tabular-nums;
    animation: flash var(--dur-med) var(--ease-out);
  }
  .track {
    position: relative;
    width: 100%;
    height: clamp(6px, 3cqh, 20px);
    background: rgba(255, 255, 255, 0.05);
    border-radius: 3px;
    overflow: hidden;
  }
  .fill {
    position: absolute;
    inset: 0;
    transform-origin: left center;
    background: linear-gradient(90deg, var(--accent-dim), var(--accent));
    border-radius: 3px;
    transition: transform var(--dur-fast) linear;
  }
  @keyframes flash {
    0% { color: var(--accent); }
    100% { color: var(--text); }
  }
</style>
