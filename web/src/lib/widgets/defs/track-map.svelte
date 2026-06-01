<script lang="ts">
  import type { WidgetProps } from '../types';

  const { frame }: WidgetProps<unknown> = $props();
  // Worst-corner |slipRatio| so a single locked wheel still surfaces visually
  // in the segment color; mean would average a spike away.
  const slipMag = $derived.by(() => {
    const wheels = frame?.wheels;
    if (wheels === undefined) return undefined;
    const vals = [wheels.fl?.slipRatio, wheels.fr?.slipRatio, wheels.rl?.slipRatio, wheels.rr?.slipRatio]
      .filter((v): v is number => v !== undefined)
      .map(Math.abs);
    return vals.length === 0 ? undefined : Math.max(...vals);
  });

  // Three.js + Threlte pull in ~600 kB of JS; defer the chunk so the
  // critical bundle stays small for dashboards that don't include this
  // widget. The promise is created once at module load — Svelte's {#await}
  // resolves it on first render and reuses the cached module thereafter.
  const trackMapModule = import('../../components/TrackMap.svelte');
</script>

{#if frame?.position !== undefined}
  {#await trackMapModule}
    <div class="track-map-placeholder"></div>
  {:then m}
    <m.default position={frame.position} lap={frame.session?.lap} slipMag={slipMag} />
  {/await}
{/if}

<style>
  .track-map-placeholder {
    width: 100%;
    aspect-ratio: 1 / 1;
    max-height: 60vh;
  }
</style>
