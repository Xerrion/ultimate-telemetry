<script lang="ts">
  import type { WidgetProps } from '../types';
  import ShiftOptimizer from '../../components/ShiftOptimizer.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

<ShiftOptimizer
  rpm={frame?.rpm}
  maxRpm={frame?.maxRpm ?? 8000}
  gear={frame?.gear}
  throttle={frame?.throttle}
/>
