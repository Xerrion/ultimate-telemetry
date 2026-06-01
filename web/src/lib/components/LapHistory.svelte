<script lang="ts">
  import { untrack } from 'svelte';
  import type { Session } from '../telemetry';
  import { fmtLap } from '../format';
  import SmoothedReadout from './SmoothedReadout.svelte';

  interface Props {
    session: Session | undefined;
  }

  const { session }: Props = $props();

  interface Lap { lap: number; lapTimeMs: number; }

  let history = $state<Lap[]>([]);
  let prevLastLapMs = $state<number | undefined>(undefined);

  const PURPLE = 'var(--purple)';
  const GREEN = 'var(--good)';
  const RED = 'var(--bad)';
  const HISTORY_CAP = 20;
  const SPARK_MAX = 10;

  // Lap-completion signal: `lastLapMs` changes value (any defined → different
  // defined, or undefined → defined) on every lap rollover. We gate on
  // value-change rather than the one-shot `prevLastLapMs === undefined` because
  // the latter only fires on the first lap of the session. Reads of `history`
  // and `prevLastLapMs` are untracked because this effect writes them.
  $effect(() => {
    const last = session?.lastLapMs;
    const lap = session?.lap;
    const prev = untrack(() => prevLastLapMs);
    if (last !== undefined && last !== prev && lap !== undefined) {
      const lapNo = lap - 1;
      const current = untrack(() => history);
      const tail = current[current.length - 1];
      if (tail === undefined || tail.lap !== lapNo) {
        const next = current.concat({ lap: lapNo, lapTimeMs: last });
        history = next.length > HISTORY_CAP ? next.slice(-HISTORY_CAP) : next;
      }
    }
    prevLastLapMs = last;
  });

  interface Row { lap: number; lapTimeMs: number; delta: number; isBest: boolean; }

  const rows = $derived.by<Row[]>(() => {
    if (history.length === 0) return [];
    let runningBest = Infinity;
    let globalBest = Infinity;
    for (const h of history) if (h.lapTimeMs < globalBest) globalBest = h.lapTimeMs;

    const out: Row[] = [];
    for (const h of history) {
      const priorBest = runningBest;
      const delta = priorBest === Infinity ? 0 : h.lapTimeMs - priorBest;
      const isBest = h.lapTimeMs === globalBest;
      out.push({ lap: h.lap, lapTimeMs: h.lapTimeMs, delta, isBest });
      if (h.lapTimeMs < runningBest) runningBest = h.lapTimeMs;
    }
    return out.reverse();
  });

  function fmtDelta(deltaMs: number): string {
    const sign = deltaMs >= 0 ? '+' : '-';
    return `${sign}${(Math.abs(deltaMs) / 1000).toFixed(3)}`;
  }

  function deltaColor(r: Row): string {
    if (r.isBest) return PURPLE;
    return r.delta < 0 ? GREEN : RED;
  }

  const spark = $derived(history.slice(-SPARK_MAX).map((h) => h.lapTimeMs));

  const sparkPath = $derived.by(() => {
    if (spark.length < 2) return '';
    const min = Math.min(...spark);
    const max = Math.max(...spark);
    const span = Math.max(1, max - min);
    const W = 200;
    const H = 36;
    let d = '';
    for (let i = 0; i < spark.length; i++) {
      const x = (i / (spark.length - 1)) * W;
      const y = H - ((spark[i] - min) / span) * H;
      d += (i === 0 ? 'M ' : ' L ') + x.toFixed(1) + ' ' + y.toFixed(1);
    }
    return d;
  });

  const consistency = $derived.by(() => {
    const sample = history.slice(-5).map((h) => h.lapTimeMs);
    if (sample.length < 2) return null;
    const mean = sample.reduce((a, b) => a + b, 0) / sample.length;
    const variance = sample.reduce((acc, v) => acc + (v - mean) ** 2, 0) / sample.length;
    return Math.sqrt(variance);
  });

  function consistencyGlyph(sigmaMs: number): string {
    if (sigmaMs < 200) return '●●●';
    if (sigmaMs < 500) return '●●○';
    return '●○○';
  }

  const lastLap = $derived(history[history.length - 1]);
</script>

<div class="lap-history card">
  <div class="head">
    <div class="kv">
      <span class="k">Current</span>
      <span class="v mono">
        <SmoothedReadout value={session?.lapTimeMs} halflifeMs={60} format={fmtLap} />
      </span>
    </div>
    <div class="kv">
      <span class="k">Best</span>
      <span class="v mono best">{fmtLap(session?.bestLapMs)}</span>
    </div>
    <div class="kv">
      <span class="k">Last</span>
      <span class="v mono">{fmtLap(lastLap?.lapTimeMs)}</span>
    </div>
  </div>

  <div class="rows-scroll">
    {#if rows.length === 0}
      <div class="empty">No completed laps yet.</div>
    {:else}
      <table>
        <thead>
          <tr>
            <th class="lap">#</th>
            <th class="time">Time</th>
            <th class="delta">Δ</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as r (r.lap)}
            <tr class:best={r.isBest}>
              <td class="mono lap">#{String(r.lap).padStart(2, '0')}</td>
              <td class="mono time">{fmtLap(r.lapTimeMs)}</td>
              <td
                class="mono delta"
                style:color={deltaColor(r)}
                style:font-weight={r.isBest ? 700 : 400}
              >
                {r.isBest ? '—' : fmtDelta(r.delta)}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>

  <div class="footer">
    <svg class="spark" viewBox="0 0 200 36" preserveAspectRatio="none">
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
    <div class="consistency mono">
      {#if consistency === null}
        <span class="dim">σ —</span>
      {:else}
        <span class="dim">σ {consistency.toFixed(0)}ms</span>
        <span class="glyph">{consistencyGlyph(consistency)}</span>
      {/if}
    </div>
  </div>
</div>

<style>
  .lap-history {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }
  .head {
    display: grid;
    grid-template-columns: 1fr 1fr 1fr;
    gap: var(--space-3);
    padding-bottom: var(--space-2);
    border-bottom: 1px solid var(--border);
  }
  .kv { display: flex; flex-direction: column; gap: var(--space-1); min-width: 0; }
  .k {
    font-family: var(--font-display);
    font-size: var(--text-caption);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-mute);
    line-height: 1;
  }
  .v {
    font-size: var(--text-base);
    color: var(--text);
  }
  .v.best { color: var(--good); }

  .rows-scroll {
    max-height: 100%;
    overflow-y: auto;
    scrollbar-width: thin;
    scrollbar-color: rgba(255, 255, 255, 0.2) transparent;
  }
  .rows-scroll::-webkit-scrollbar { width: 6px; }
  .rows-scroll::-webkit-scrollbar-track { background: transparent; }
  .rows-scroll::-webkit-scrollbar-thumb {
    background: rgba(255, 255, 255, 0.18);
    border-radius: 3px;
  }
  table { width: 100%; border-collapse: collapse; }
  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--surface);
    padding: var(--space-1) var(--space-1);
    font-family: var(--font-display);
    font-size: clamp(0.8rem, 3cqi, 1.1rem);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-mute);
    text-align: left;
    border-bottom: 1px solid var(--border);
  }
  thead th.delta { text-align: right; }
  tr { border-bottom: 1px solid rgba(255, 255, 255, 0.03); }
  tr.best { background: rgba(192, 132, 252, 0.06); }
  td {
    padding: var(--space-1) var(--space-1);
    font-size: clamp(0.7rem, 2.5cqi, 1rem);
  }
  td.lap, th.lap { color: var(--text-mute); width: 3rem; }
  td.time { color: var(--text); }
  td.delta { text-align: right; }
  .empty {
    padding: var(--space-4) var(--space-1);
    color: var(--text-mute);
    font-size: var(--text-sm);
  }

  .footer {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: var(--space-2);
    align-items: center;
  }
  .spark { width: 100%; height: clamp(28px, 18cqh, 140px); }
  .consistency {
    font-size: var(--text-xs);
    color: var(--text-dim);
    display: inline-flex;
    gap: var(--space-1);
    align-items: baseline;
  }
  .consistency .dim { color: var(--text-mute); }
  .consistency .glyph { color: var(--accent); letter-spacing: 0.1em; }
</style>
