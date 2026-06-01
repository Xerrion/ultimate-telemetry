<script lang="ts">
  import type { WidgetProps } from '../types';
  import BrakeTemps from '../../components/BrakeTemps.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

<BrakeTemps {frame} />
