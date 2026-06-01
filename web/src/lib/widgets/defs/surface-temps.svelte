<script lang="ts">
  import type { WidgetProps } from '../types';
  import SurfaceTemps from '../../components/SurfaceTemps.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

<SurfaceTemps {frame} />
