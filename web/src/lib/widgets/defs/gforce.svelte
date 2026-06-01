<script lang="ts">
  import type { WidgetProps } from '../types';
  import GForceCircle from '../../components/GForceCircle.svelte';

  const { frame }: WidgetProps<unknown> = $props();
  const motion = $derived(frame?.motion);
  const hasMotion = $derived(
    motion?.accelX !== undefined || motion?.accelY !== undefined || motion?.accelZ !== undefined
  );
</script>

{#if hasMotion}
  <GForceCircle accelX={motion?.accelX} accelY={motion?.accelY} accelZ={motion?.accelZ} />
{/if}
