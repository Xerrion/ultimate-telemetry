<script lang="ts">
  import { Smoothed, clamp01 } from '../animation.svelte';
  import { shiftUrgency } from '../shift';
  import SmoothedReadout from './SmoothedReadout.svelte';

  interface Props {
    rpm: number | undefined;
    maxRpm: number | undefined;
    gear: number | undefined;
    throttle: number | undefined;
  }

  const { rpm, maxRpm, gear, throttle }: Props = $props();

  const COLOR_OFF = 'var(--border-strong)';
  const COLOR_SOON = 'var(--good)';
  const COLOR_READY = 'var(--warn)';
  const COLOR_URGENT = 'var(--bad)';
  const COLOR_DOWN = 'var(--info)';

  const rpmFrac = $derived(
    rpm === undefined || maxRpm === undefined || maxRpm <= 0
      ? undefined
      : clamp01(rpm / maxRpm)
  );

  const upTier = $derived(shiftUrgency(rpm, maxRpm, gear, throttle));

  const downActive = $derived(
    rpmFrac !== undefined &&
      gear !== undefined &&
      throttle !== undefined &&
      gear >= 2 &&
      rpmFrac < 0.30 &&
      throttle > 0.3
  );

  const upColor = $derived(
    upTier === 'urgent' ? COLOR_URGENT
      : upTier === 'ready' ? COLOR_READY
      : upTier === 'soon' ? COLOR_SOON
      : COLOR_OFF
  );

  const downColor = $derived(downActive ? COLOR_DOWN : COLOR_OFF);

  const centerLabel = $derived(
    upTier !== 'off' ? 'UPSHIFT'
      : downActive ? 'DOWNSHIFT'
      : '—'
  );

  const centerColor = $derived(
    upTier !== 'off' ? upColor
      : downActive ? COLOR_DOWN
      : 'var(--text-mute)'
  );

  // Marker is smoothed because rpm jitter at idle reads as twitchy needles.
  // svelte-ignore state_referenced_locally
  const markerSmoothed = new Smoothed(rpmFrac ?? 0, 80);
  $effect(() => markerSmoothed.target(rpmFrac ?? 0));
  $effect(() => () => markerSmoothed.dispose());
</script>

<div class="shift card" class:dim={rpmFrac === undefined}>
  <div
    class="chev down"
    class:pulse-soon={false}
    class:pulse-active={downActive}
    style:color={downColor}
    aria-hidden="true"
  >&lt;</div>

  <div class="center">
    <span class="label mono" style:color={centerColor}>{centerLabel}</span>
    <span class="pct mono">
      {#if rpmFrac === undefined}
        <span class="muted">—</span>
      {:else}
        <SmoothedReadout value={rpmFrac * 100} halflifeMs={80} unit="%" format={(n) => n.toFixed(0)} />
      {/if}
    </span>
  </div>

  <div
    class="chev up"
    class:pulse-soon={upTier === 'soon'}
    class:pulse-ready={upTier === 'ready'}
    class:pulse-urgent={upTier === 'urgent'}
    style:color={upColor}
    aria-hidden="true"
  >&gt;</div>

  <div class="band">
    <div class="band-track">
      <div class="band-down"></div>
      <div class="band-power"></div>
      <div class="band-red"></div>
      <div
        class="band-blink"
        class:active-ready={upTier === 'ready'}
        class:active-urgent={upTier === 'urgent'}
        aria-hidden="true"
      ></div>
      <div class="marker" style:left="{(markerSmoothed.value * 100).toFixed(2)}%"></div>
    </div>
  </div>
</div>

<style>
  .shift {
    /* Override .card's symmetric padding - the band sits closer to the
       bottom edge than the chevron row to the top. */
    padding: var(--space-2) var(--card-pad-x) var(--space-3);
    display: grid;
    grid-template-columns: auto 1fr auto;
    grid-template-rows: auto auto;
    gap: var(--space-1) var(--space-3);
    align-items: center;
    box-sizing: border-box;
    width: 100%;
    min-width: 0;
    min-height: 84px;
  }
  .shift.dim { opacity: 0.55; }

  .chev {
    font-family: var(--font-mono);
    font-size: clamp(1rem, 5cqi, 2rem);
    font-weight: 700;
    line-height: 1;
    color: var(--border-strong);
    transition: color 180ms var(--ease-out);
    user-select: none;
  }
  .down { justify-self: start; }
  .up   { justify-self: end; }

  .center {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    min-width: 0;
  }
  .label {
    font-size: clamp(0.7rem, 3cqi, 1rem);
    letter-spacing: 0.22em;
    text-transform: uppercase;
    font-weight: 700;
    transition: color 180ms var(--ease-out);
  }
  .pct {
    font-size: clamp(0.6rem, 2.5cqi, 0.85rem);
    color: var(--text-mute);
    font-variant-numeric: tabular-nums;
  }
  .muted { color: var(--text-mute); }

  .band {
    grid-column: 1 / -1;
    width: 100%;
  }
  .band-track {
    position: relative;
    height: 6px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.05);
    overflow: hidden;
  }
  /* Static reference bands underneath the marker - they read as a powerband
     legend so the driver can see where the meter is heading. */
  .band-down {
    position: absolute;
    inset: 0 70% 0 0;
    background: rgba(62, 160, 255, 0.08);
  }
  .band-power {
    position: absolute;
    inset: 0 5% 0 85%;
    background: linear-gradient(90deg, rgba(74, 222, 128, 0.18), rgba(255, 181, 71, 0.18));
  }
  .band-red {
    position: absolute;
    inset: 0 0 0 95%;
    background: rgba(255, 59, 46, 0.22);
  }
  /* Full-track blink overlay - primary attention signal when an upshift is
     the optimal action. Sits above the static reference bands but below the
     marker so the needle stays readable. */
  .band-blink {
    position: absolute;
    inset: 0;
    background: rgba(62, 160, 255, 0.35);
    opacity: 0;
    pointer-events: none;
  }
  .band-blink.active-ready  { animation: band-blink-pulse 0.7s ease-in-out infinite; }
  .band-blink.active-urgent { animation: band-blink-pulse 0.35s ease-in-out infinite; }
  @keyframes band-blink-pulse {
    0%, 100% { opacity: 0; }
    50%      { opacity: 1; }
  }
  .marker {
    position: absolute;
    top: -2px;
    width: 2px;
    height: 10px;
    background: var(--accent);
    box-shadow: 0 0 4px var(--accent-glow);
    transform: translateX(-1px);
    transition: left var(--dur-fast) linear;
  }

  .pulse-soon    { animation: chev-pulse 1.4s ease-in-out infinite; }
  .pulse-ready   { animation: chev-pulse 0.7s ease-in-out infinite; }
  .pulse-urgent  { animation: chev-pulse 0.35s ease-in-out infinite; }
  .pulse-active  { animation: chev-pulse 1.0s ease-in-out infinite; }
  @keyframes chev-pulse {
    0%, 100% { opacity: 1; transform: scale(1); }
    50%      { opacity: 0.5; transform: scale(0.92); }
  }
  @media (prefers-reduced-motion: reduce) {
    .pulse-soon, .pulse-ready, .pulse-urgent, .pulse-active { animation: none; }
    .band-blink.active-ready, .band-blink.active-urgent {
      animation: none;
      opacity: 0.25;
    }
    .marker { transition: none; }
  }
</style>
