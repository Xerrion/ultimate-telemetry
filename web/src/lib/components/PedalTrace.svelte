<script lang="ts">
  interface Sample { t: number; v: number; }

  interface Props {
    throttle: number | undefined;
    brake: number | undefined;
    clutch: number | undefined;
    windowMs?: number;
  }

  const { throttle, brake, clutch, windowMs = 6000 }: Props = $props();

  // ~60 Hz × 6 s upper bound; the time-window cull keeps memory bounded on
  // high-refresh monitors too.
  const TRACE_CAP = 360;
  const VB_W = 600;
  const VB_H = 120;

  let throttleBuf = $state.raw<Sample[]>([]);
  let brakeBuf = $state.raw<Sample[]>([]);
  let clutchBuf = $state.raw<Sample[]>([]);
  let rafId: number | null = null;
  let disposed = false;

  // EMA smoothing per channel. tau picked so a hard stab still resolves in a
  // couple of frames while micro-jitter on a held pedal flattens out. Seeded
  // lazily from the first sample to avoid a ramp-up from 0 on mount.
  const TAU_S = 0.06;
  let throttleEma: number | null = null;
  let brakeEma: number | null = null;
  let clutchEma: number | null = null;
  let lastT: number | null = null;

  function smooth(prev: number | null, raw: number, dt: number): number {
    if (prev === null) return raw;
    const alpha = 1 - Math.exp(-dt / TAU_S);
    return prev + alpha * (raw - prev);
  }

  function cull(buf: Sample[], cutoff: number, push: Sample): Sample[] {
    const next: Sample[] = [];
    for (const s of buf) if (s.t >= cutoff) next.push(s);
    next.push(push);
    if (next.length > TRACE_CAP) next.splice(0, next.length - TRACE_CAP);
    return next;
  }

  // rAF-driven so the time axis keeps moving even when a pedal value is
  // held constant (e.g. throttle pinned at 1.0). Reads of the buffer state
  // and props inside `tick` are NOT reactive — the callback runs outside
  // any effect scope, so writes cannot retrigger this loop.
  function tick(t: number) {
    if (disposed) return;
    const cutoff = t - windowMs;
    const dt = lastT === null ? 0 : (t - lastT) / 1000;
    lastT = t;
    throttleEma = smooth(throttleEma, throttle ?? 0, dt);
    brakeEma = smooth(brakeEma, brake ?? 0, dt);
    clutchEma = smooth(clutchEma, clutch ?? 0, dt);
    throttleBuf = cull(throttleBuf, cutoff, { t, v: throttleEma });
    brakeBuf = cull(brakeBuf, cutoff, { t, v: brakeEma });
    clutchBuf = cull(clutchBuf, cutoff, { t, v: clutchEma });
    rafId = requestAnimationFrame(tick);
  }

  // Setup effect has zero tracked deps; runs once on mount, tears down on
  // unmount.
  $effect(() => {
    rafId = requestAnimationFrame(tick);
    return () => {
      disposed = true;
      if (rafId !== null) cancelAnimationFrame(rafId);
    };
  });

  function buildPaths(buf: Sample[]): { stroke: string; fill: string } {
    // Trace always spans full viewBox width; oldest sample at x=0, newest
    // at x=VB_W. The time-window cull in `tick` still bounds how much
    // history is retained, but x-mapping rescales across the actual buffer
    // span so the graph never has dead space on the left.
    if (buf.length < 2) return { stroke: '', fill: '' };
    const tFirst = buf[0].t;
    const tLast = buf[buf.length - 1].t;
    const span = tLast - tFirst;
    if (span <= 0) return { stroke: '', fill: '' };
    const pts: { x: number; y: number }[] = [];
    for (const s of buf) {
      const x = ((s.t - tFirst) / span) * VB_W;
      const clamped = s.v < 0 ? 0 : s.v > 1 ? 1 : s.v;
      const y = VB_H - clamped * VB_H;
      pts.push({ x, y });
    }
    // Catmull-Rom -> cubic Bezier (tension 0.5). Endpoints duplicated so the
    // curve passes through the first and last samples without overshoot.
    const segs: string[] = [];
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[i - 1] ?? pts[i];
      const p1 = pts[i];
      const p2 = pts[i + 1];
      const p3 = pts[i + 2] ?? p2;
      const cp1x = p1.x + (p2.x - p0.x) / 6;
      const cp1y = p1.y + (p2.y - p0.y) / 6;
      const cp2x = p2.x - (p3.x - p1.x) / 6;
      const cp2y = p2.y - (p3.y - p1.y) / 6;
      segs.push(
        `C ${cp1x.toFixed(2)} ${cp1y.toFixed(2)} ${cp2x.toFixed(2)} ${cp2y.toFixed(2)} ${p2.x.toFixed(2)} ${p2.y.toFixed(2)}`
      );
    }
    const first = `${pts[0].x.toFixed(2)} ${pts[0].y.toFixed(2)}`;
    const curve = segs.join(' ');
    const stroke = `M ${first} ${curve}`;
    const fill = `M 0 ${VB_H} L ${first} ${curve} L ${VB_W} ${VB_H} Z`;
    return { stroke, fill };
  }

  const throttlePaths = $derived(buildPaths(throttleBuf));
  const brakePaths = $derived(buildPaths(brakeBuf));
  const clutchPaths = $derived(buildPaths(clutchBuf));
</script>

<div class="card pedal-trace">
  <div class="legend">
    <span class="key"><span class="swatch throttle"></span>Throttle</span>
    <span class="key"><span class="swatch brake"></span>Brake</span>
    <span class="key"><span class="swatch clutch"></span>Clutch</span>
  </div>
  <svg
    viewBox="0 0 {VB_W} {VB_H}"
    preserveAspectRatio="none"
    class="trace"
    aria-label="Pedal history"
  >
    <line x1="0" y1={VB_H / 2} x2={VB_W} y2={VB_H / 2} class="midline" />
    <line x1="0" y1={VB_H} x2={VB_W} y2={VB_H} class="baseline" />

    {#if clutchPaths.fill !== ''}
      <path d={clutchPaths.fill} fill="var(--c-clutch)" fill-opacity="0.12" stroke="none" />
      <path d={clutchPaths.stroke} fill="none" stroke="var(--c-clutch)" stroke-width="1.2" stroke-linejoin="round" vector-effect="non-scaling-stroke" />
    {/if}
    {#if brakePaths.fill !== ''}
      <path d={brakePaths.fill} fill="var(--c-brake)" fill-opacity="0.12" stroke="none" />
      <path d={brakePaths.stroke} fill="none" stroke="var(--c-brake)" stroke-width="1.2" stroke-linejoin="round" vector-effect="non-scaling-stroke" />
    {/if}
    {#if throttlePaths.fill !== ''}
      <path d={throttlePaths.fill} fill="var(--c-throttle)" fill-opacity="0.12" stroke="none" />
      <path d={throttlePaths.stroke} fill="none" stroke="var(--c-throttle)" stroke-width="1.2" stroke-linejoin="round" vector-effect="non-scaling-stroke" />
    {/if}
  </svg>
</div>

<style>
  .pedal-trace {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    /* Channel tokens scoped on the card so swatches inherit the same palette
       as the SVG paths without depending on outside cascade. */
    --c-throttle: var(--good);
    --c-brake: var(--bad);
    --c-clutch: var(--info);
  }
  .legend {
    display: flex;
    gap: var(--space-4);
    font-family: var(--font-display);
    font-size: clamp(0.55rem, 2cqi, 0.8rem);
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--text-mute);
  }
  .key {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }
  .swatch {
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 50%;
    display: inline-block;
  }
  .swatch.throttle { background: var(--c-throttle); }
  .swatch.brake    { background: var(--c-brake); }
  .swatch.clutch   { background: var(--c-clutch); }
  .trace {
    display: block;
    width: 100%;
    height: 100%;
    /* Flex into available cell height instead of pinning at 120px. The
       SVG's preserveAspectRatio="none" stretches the path geometry to
       fill whatever box flex hands us; min-height keeps the trace
       readable in cells the user has shrunk vertically. */
    flex: 1 1 auto;
    min-height: 60px;
  }
  .baseline {
    stroke: rgba(255, 255, 255, 0.12);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .midline {
    stroke: rgba(255, 255, 255, 0.06);
    stroke-width: 1;
    stroke-dasharray: 4 4;
    vector-effect: non-scaling-stroke;
  }
</style>
