<script lang="ts">
  import { Smoothed } from '../animation.svelte';

  interface Props {
    value: number | undefined;
    halflifeMs?: number;
    format?: (n: number) => string;
    unit?: string;
    fallback?: string;
  }

  const {
    value,
    halflifeMs = 180,
    format = (n: number) => n.toFixed(0),
    unit,
    fallback = '—'
  }: Props = $props();

  // svelte-ignore state_referenced_locally
  const smoothed = new Smoothed(value ?? 0, halflifeMs);

  // Snap the smoother to the first defined sample so fields that arrive
  // after mount don't visibly ramp up from the placeholder seed.
  let hasSeeded = $state(false);

  // Keep the smoother's halflife in sync if the prop changes after mount.
  $effect(() => smoothed.setHalflife(halflifeMs));

  $effect(() => {
    if (value === undefined) return;
    if (!hasSeeded) {
      smoothed.snap(value);
      hasSeeded = true;
    } else {
      smoothed.target(value);
    }
  });

  $effect(() => () => smoothed.dispose());
</script>

<span class="mono">
  {#if value === undefined}
    {fallback}{#if unit}<span class="unit">{unit}</span>{/if}
  {:else}
    {format(smoothed.value)}{#if unit}<span class="unit">{unit}</span>{/if}
  {/if}
</span>

<style>
  .unit {
    margin-left: 0.18em;
    color: var(--fg-2);
    font-size: 0.78em;
  }
</style>
