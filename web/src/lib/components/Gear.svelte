<script lang="ts">
  import { fade } from 'svelte/transition';
  import { gearLabel } from '../format';

  interface Props {
    gear: number | undefined;
  }

  const { gear }: Props = $props();
</script>

<div class="gear-stack">
  <div class="gear-slot">
    {#key gearLabel(gear)}
      <div class="gear mono" in:fade={{ duration: 180 }} out:fade={{ duration: 120 }}>
        {gearLabel(gear)}
      </div>
    {/key}
  </div>
  <div class="gear-label">Gear</div>
</div>

<style>
  .gear-stack {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    min-width: 7rem;
    height: 100%;
  }
  /* Single grid cell so the keyed in/out gear divs overlap during the fade
     crossover instead of stacking in flex flow and pushing the dashboard row. */
  .gear-slot {
    display: grid;
    grid-template-areas: 'g';
    justify-items: center;
  }
  .gear-slot > .gear {
    grid-area: g;
  }
  .gear {
    position: relative;
    /* Scales with the cell's inline-size: ~38% of cell width, floored at
       3rem (still legible in a 6-col cell) and capped at 9rem (so a
       full-row resize does not render a 200px glyph). */
    font-size: clamp(3rem, 38cqi, 9rem);
    font-weight: 600;
    line-height: 1;
    color: var(--accent);
    text-shadow: 0 0 24px var(--accent-glow-soft);
    letter-spacing: -0.05em;
  }
  .gear-label {
    font-family: var(--font-display);
    font-size: var(--text-caption);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-mute);
    line-height: 1;
  }
</style>
