<script lang="ts">
  import type { WidgetProps } from '../types';
  import RadialGauge from '../../components/RadialGauge.svelte';

  const { frame }: WidgetProps<unknown> = $props();
  // Fallback when the adapter never publishes maxRpm; keeps the dial range
  // sensible rather than collapsing the needle against 0.
  const maxRpm = $derived(frame?.maxRpm ?? 8000);
  const redline = $derived(maxRpm * 0.9);
</script>

<RadialGauge
  label="RPM"
  value={frame?.rpm}
  min={0}
  max={maxRpm}
  unit="rpm"
  redline={redline}
/>
