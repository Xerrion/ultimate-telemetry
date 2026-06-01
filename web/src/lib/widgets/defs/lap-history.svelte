<script lang="ts">
  import type { WidgetProps } from '../types';
  import LapHistory from '../../components/LapHistory.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

{#if frame?.session}
  <LapHistory session={frame.session} />
{/if}
