<script lang="ts">
  import type { WidgetProps } from '../types';
  import Gear from '../../components/Gear.svelte';

  const { frame }: WidgetProps<unknown> = $props();
</script>

<Gear gear={frame?.gear} />
