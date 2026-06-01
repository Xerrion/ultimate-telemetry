<script lang="ts">
  import type { WidgetProps } from '../types';
  import PedalTrace from '../../components/PedalTrace.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

<PedalTrace throttle={frame?.throttle} brake={frame?.brake} clutch={frame?.clutch} />
