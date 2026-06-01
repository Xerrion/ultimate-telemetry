<script lang="ts">
  import type { WidgetProps } from '../types';
  import FuelStrip from '../../components/FuelStrip.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

{#if frame?.fuel}
  <FuelStrip fuel={frame.fuel} lastLapMs={frame.session?.lastLapMs} />
{/if}
