<script lang="ts">
  import type { WidgetProps } from '../types';
  import RadialGauge from '../../components/RadialGauge.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

<RadialGauge
  label="Speed"
  value={frame?.speedMps}
  min={0}
  max={320}
  unit="km/h"
  format={(n) => (n * 3.6).toFixed(0)}
/>
