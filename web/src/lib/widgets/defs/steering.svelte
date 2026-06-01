<script lang="ts">
  import type { WidgetProps } from '../types';
  import SteeringIndicator from '../../components/SteeringIndicator.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

<SteeringIndicator steering={frame?.steering} />
