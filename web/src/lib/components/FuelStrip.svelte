<script lang="ts">
  import { untrack } from 'svelte';
  import type { Fuel } from '../telemetry';
  import { fuelColor } from '../viz/color';
  import { Smoothed, clamp01 } from '../animation.svelte';
  import SmoothedReadout from './SmoothedReadout.svelte';

  interface Props {
    fuel: Fuel | undefined;
    lastLapMs: number | undefined;
  }

  const { fuel, lastLapMs }: Props = $props();

  let consumption = $state<number[]>([]);
  let fuelAtLapStart = $state<number | undefined>(undefined);
  let prevLastLapMs = $state<number | undefined>(undefined);

  const CONSUMPTION_CAP = 5;
  const DEFAULT_CAPACITY_L = 60;

  // Seed the per-lap baseline on the first frame that carries `usedL`.
  // Untracked read of `fuelAtLapStart` avoids self-loop on the assignment.
  $effect(() => {
    const used = fuel?.usedL;
    if (used !== undefined && untrack(() => fuelAtLapStart) === undefined) {
      fuelAtLapStart = used;
    }
  });

  // Lap rollover: trigger when `lastLapMs` changes value (any defined →
  // different defined, or undefined → defined). The one-shot
  // `prevLastLapMs === undefined` gate would only fire on the very first lap.
  // Untracked reads of `consumption`, `fuelAtLapStart`, `prevLastLapMs`
  // prevent self-loops on the assignments.
  $effect(() => {
    const prev = untrack(() => prevLastLapMs);
    if (lastLapMs !== undefined && lastLapMs !== prev) {
      const start = untrack(() => fuelAtLapStart);
      const usedNow = fuel?.usedL;
      if (start !== undefined && usedNow !== undefined) {
        const used = usedNow - start;
        if (used >= 0) {
          const current = untrack(() => consumption);
          const next = current.concat(used);
          consumption = next.length > CONSUMPTION_CAP ? next.slice(-CONSUMPTION_CAP) : next;
        }
        fuelAtLapStart = usedNow;
      }
    }
    prevLastLapMs = lastLapMs;
  });

  // svelte-ignore state_referenced_locally
  const barSmoothed = new Smoothed(fuel?.fraction ?? 0, 200);
  $effect(() => barSmoothed.target(clamp01(fuel?.fraction ?? 0)));
  $effect(() => () => barSmoothed.dispose());

  const avgPerLap = $derived(
    consumption.length < 2
      ? undefined
      : consumption.reduce((a, b) => a + b, 0) / consumption.length
  );

  const stdPerLap = $derived.by(() => {
    if (consumption.length < 2 || avgPerLap === undefined) return undefined;
    const variance = consumption.reduce((acc, v) => acc + (v - avgPerLap) ** 2, 0) / consumption.length;
    return Math.sqrt(variance);
  });

  const capacityL = $derived(fuel?.capacityL ?? DEFAULT_CAPACITY_L);
  const remainingL = $derived(fuel === undefined ? undefined : fuel.fraction * capacityL);

  const lapsRemaining = $derived(
    avgPerLap === undefined || avgPerLap <= 0 || remainingL === undefined
      ? undefined
      : remainingL / avgPerLap
  );

  // Relative-σ extrapolation: more variance in litres → wider lap-count band.
  const lapsBand = $derived.by<[number, number] | null>(() => {
    if (lapsRemaining === undefined || stdPerLap === undefined || avgPerLap === undefined || avgPerLap === 0) {
      return null;
    }
    const sigmaLaps = (stdPerLap / avgPerLap) * lapsRemaining;
    return [Math.max(0, lapsRemaining - sigmaLaps), lapsRemaining + sigmaLaps];
  });

  const tier = $derived<'crit' | 'warn' | 'ok'>(
    lapsRemaining === undefined ? 'ok' : lapsRemaining < 1 ? 'crit' : lapsRemaining < 2 ? 'warn' : 'ok'
  );

  const sparkPath = $derived.by(() => {
    if (consumption.length < 2) return '';
    const min = Math.min(...consumption);
    const max = Math.max(...consumption);
    const span = Math.max(0.01, max - min);
    const W = 200;
    const H = 24;
    let d = '';
    for (let i = 0; i < consumption.length; i++) {
      const x = (i / (consumption.length - 1)) * W;
      const y = H - ((consumption[i] - min) / span) * H;
      d += (i === 0 ? 'M ' : ' L ') + x.toFixed(1) + ' ' + y.toFixed(1);
    }
    return d;
  });
</script>

<div class="fuel card" class:warn={tier === 'warn'} class:crit={tier === 'crit'}>
  <div class="head">
    <div class="kv">
      <span class="k">Fuel</span>
      <span class="v mono">
        {#if remainingL !== undefined}
          <SmoothedReadout value={remainingL} halflifeMs={180} unit="L" format={(n) => n.toFixed(1)} />
        {:else}
          <span class="dim">— L</span>
        {/if}
      </span>
    </div>
    <div class="kv right">
      <span class="k">%</span>
      <span class="v mono">
        {#if fuel !== undefined}
          <SmoothedReadout value={fuel.fraction * 100} halflifeMs={180} unit="%" format={(n) => n.toFixed(0)} />
        {:else}
          <span class="dim">—</span>
        {/if}
      </span>
    </div>
  </div>

  <div class="bar">
    <div
      class="bar-fill"
      style:width="{(barSmoothed.value * 100).toFixed(2)}%"
      style:background={fuelColor(fuel?.fraction ?? 0)}
    ></div>
  </div>

  <div class="laps">
    {#if lapsRemaining === undefined}
      <span class="laps-main">— laps</span>
      <span class="laps-sub">computing…</span>
    {:else}
      <span class="laps-main mono">≈ {lapsRemaining.toFixed(1)} laps</span>
      {#if lapsBand !== null}
        <span class="laps-sub mono">{lapsBand[0].toFixed(1)}–{lapsBand[1].toFixed(1)}</span>
      {/if}
    {/if}
  </div>

  <div class="pit mono">
    {#if lapsRemaining === undefined}
      pit · no data
    {:else}
      pit in {Math.ceil(lapsRemaining)} {Math.ceil(lapsRemaining) === 1 ? 'lap' : 'laps'}
    {/if}
  </div>

  <svg class="spark" viewBox="0 0 200 24" preserveAspectRatio="none">
    {#if sparkPath !== ''}
      <path
        d={sparkPath}
        fill="none"
        stroke="var(--accent)"
        stroke-width="1.5"
        vector-effect="non-scaling-stroke"
      />
    {/if}
  </svg>
</div>

<style>
  .fuel {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    transition: box-shadow 240ms var(--ease-out);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  .kv { display: flex; flex-direction: column; gap: var(--space-1); }
  .kv.right { align-items: flex-end; }
  .k {
    font-family: var(--font-display);
    font-size: var(--text-caption);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-mute);
    line-height: 1;
  }
  .v {
    font-size: clamp(0.7rem, 3cqi, 1.1rem);
    color: var(--text);
  }
  .dim { color: var(--text-mute); }

  .bar {
    width: 100%;
    height: clamp(16px, 6cqh, 40px);
    background: rgba(255, 255, 255, 0.05);
    border-radius: 4px;
    overflow: hidden;
  }
  .bar-fill {
    height: 100%;
    transition: width var(--dur-fast) linear, background-color var(--dur-slow) var(--ease-out);
  }

  .laps {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
  }
  .laps-main {
    font-size: clamp(0.85rem, 4cqi, 1.5rem);
    color: var(--purple);
    font-weight: 700;
    letter-spacing: -0.01em;
  }
  .laps-sub {
    font-size: var(--text-xs);
    color: var(--text-mute);
  }

  .pit {
    font-size: var(--text-xs);
    color: var(--text-dim);
    letter-spacing: 0.08em;
  }

  .spark { width: 100%; height: clamp(20px, 15cqh, 90px); }

  .warn {
    animation: fuel-warn 2s ease-in-out infinite;
  }
  .crit {
    animation: fuel-crit 1s ease-in-out infinite;
  }
  @keyframes fuel-warn {
    0%, 100% { box-shadow: 0 0 0 0 rgba(255, 181, 71, 0); }
    50%      { box-shadow: 0 0 12px 1px rgba(255, 181, 71, 0.45); }
  }
  @keyframes fuel-crit {
    0%, 100% { box-shadow: 0 0 0 0 rgba(255, 59, 46, 0); }
    50%      { box-shadow: 0 0 14px 2px rgba(255, 59, 46, 0.6); }
  }
  @media (prefers-reduced-motion: reduce) {
    .warn, .crit { animation: none; }
    .bar-fill { transition: none; }
  }
</style>
