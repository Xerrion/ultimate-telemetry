<script lang="ts">
    import { untrack } from "svelte";
    import { gForceColor } from "../viz/color";
    import SmoothedReadout from "./SmoothedReadout.svelte";

    interface Props {
        accelX: number | undefined;
        accelZ: number | undefined;
        accelY?: number | undefined;
        envelopeG?: number;
        size?: number;
    }

    const {
        accelX,
        accelZ,
        accelY,
        envelopeG = 1.6,
        size = 240,
    }: Props = $props();

    const G = 9.81;

    // SVG layout constants. Z axis convention: +Z = forward acceleration (engine
    // pushes you), so it must appear at the BOTTOM of the dial; -Z = braking, at
    // the top. X: +X = rightward cornering force, appears on the right.
    const radius = $derived(size / 2 - 16);
    const cx = $derived(size / 2);
    const cy = $derived(size / 2);
    const pxPerG = $derived(radius / envelopeG);

    // Axis labels (BRAKE / ACCEL / LEFT / RIGHT) sit outside the envelope at
    // `cx ± radius ± 6` / `cy ± radius ± offset`, which is OUTSIDE the
    // [0, size] viewBox at narrow widths. Pad the viewBox by LABEL_PAD on
    // every side so the labels render inside the SVG and survive the
    // `overflow: hidden` clip. Computed at render time so the SVG shape is
    // padded once below; coordinate math elsewhere stays size-relative.
    const LABEL_PAD = 24;
    const vbMin = $derived(-LABEL_PAD);
    const vbSize = $derived(size + LABEL_PAD * 2);

    interface Sample {
        id: number;
        x: number;
        z: number;
        tMs: number;
        mag: number;
    }
    interface PeakSlot {
        x: number;
        z: number;
        mag: number;
        tMs: number;
    }

    const gX = $derived((accelX ?? 0) / G);
    const gZ = $derived((accelZ ?? 0) / G);
    const gY = $derived((accelY ?? 0) / G);
    const gMag = $derived(Math.hypot(gX, gZ, gY));

    let trail = $state.raw<Sample[]>([]);
    // Peaks indexed by dominant axis quadrant: 0 = +X, 1 = -X, 2 = +Z, 3 = -Z.
    let peaks = $state.raw<Array<PeakSlot | null>>([null, null, null, null]);
    let now = $state(performance.now());
    // Monotonic id keeps the {#each} key unique even if two samples land on the
    // same `performance.now()` ms — which has happened under high reactivity load.
    let nextId = 0;

    const TRAIL_WINDOW_MS = 2000;
    const TRAIL_CAP = 240;
    const PEAK_WINDOW_MS = 5000;
    const PEAK_FADE_START_MS = 3000;
    const PEAK_DROP_MS = 5000;

    function dominantQuadrant(x: number, z: number): number {
        if (Math.abs(x) >= Math.abs(z)) return x >= 0 ? 0 : 1;
        return z >= 0 ? 2 : 3;
    }

    let rafId: number | null = null;
    let disposed = false;

    // Input-driven push: when the live g vector changes, append a sample and
    // refresh the relevant peak slot. `trail` and `peaks` reads are untracked
    // because this effect WRITES them — tracking would create a self-loop that
    // re-fires on every assignment and saturates the main thread.
    $effect(() => {
        if (accelX === undefined && accelZ === undefined) return;
        const t = performance.now();
        const id = nextId++;
        const sample: Sample = { id, x: gX, z: gZ, tMs: t, mag: gMag };

        const currentTrail = untrack(() => trail);
        const nextTrail = currentTrail.filter(
            (s) => t - s.tMs <= TRAIL_WINDOW_MS,
        );
        nextTrail.push(sample);
        if (nextTrail.length > TRAIL_CAP)
            nextTrail.splice(0, nextTrail.length - TRAIL_CAP);
        trail = nextTrail;

        const q = dominantQuadrant(gX, gZ);
        const currentPeaks = untrack(() => peaks);
        const slot = currentPeaks[q];
        const expired = slot === null || t - slot.tMs > PEAK_WINDOW_MS;
        const axisMag = q < 2 ? Math.abs(gX) : Math.abs(gZ);
        const slotMag = slot
            ? q < 2
                ? Math.abs(slot.x)
                : Math.abs(slot.z)
            : -1;
        if (expired || axisMag > slotMag) {
            const nextPeaks = currentPeaks.slice();
            nextPeaks[q] = { x: gX, z: gZ, mag: gMag, tMs: t };
            peaks = nextPeaks;
        }
    });

    // RAF tick: time-based decay. The callback runs OUTSIDE the effect's
    // reactive scope (it fires later via requestAnimationFrame), so reads of
    // `trail`/`peaks` inside `tick` are not tracked by Svelte — no self-loop.
    // The outer effect intentionally has no reactive deps so it only sets up
    // the RAF loop once.
    $effect(() => {
        const tick = (t: number) => {
            if (disposed) return;
            now = t;
            let mutated = false;
            const nextPeaks = peaks.slice();
            for (let i = 0; i < 4; i++) {
                const p = nextPeaks[i];
                if (p !== null && t - p.tMs > PEAK_DROP_MS) {
                    nextPeaks[i] = null;
                    mutated = true;
                }
            }
            if (mutated) peaks = nextPeaks;

            const cutoff = t - TRAIL_WINDOW_MS;
            if (trail.length > 0 && trail[0].tMs < cutoff) {
                trail = trail.filter((s) => s.tMs >= cutoff);
            }
            rafId = requestAnimationFrame(tick);
        };
        rafId = requestAnimationFrame(tick);
        return () => {
            disposed = true;
            if (rafId !== null) cancelAnimationFrame(rafId);
        };
    });

    function toPx(x: number, z: number): { px: number; py: number } {
        // Clamp the position vector to the envelope edge so crash-level g
        // (which exceeds envelopeG) cannot paint outside the SVG bounds and
        // bleed into sibling widgets. Uniform scale preserves direction;
        // per-axis clamping would distort the angle at high g.
        const mag = Math.hypot(x, z);
        const scale = mag > envelopeG ? envelopeG / mag : 1;
        return { px: cx + x * scale * pxPerG, py: cy + z * scale * pxPerG };
    }

    function trailOpacity(sampleTMs: number): number {
        const age = now - sampleTMs;
        if (age <= 0) return 1;
        if (age >= TRAIL_WINDOW_MS) return 0;
        return 1 - age / TRAIL_WINDOW_MS;
    }

    function peakOpacity(p: PeakSlot): number {
        const age = now - p.tMs;
        if (age < PEAK_FADE_START_MS) return 1;
        if (age >= PEAK_DROP_MS) return 0;
        return (
            1 - (age - PEAK_FADE_START_MS) / (PEAK_DROP_MS - PEAK_FADE_START_MS)
        );
    }

    const referenceRings = $derived(
        [0.5, 1.0, 1.5, 2.0]
            .filter((g) => g <= envelopeG)
            .map((g) => g * pxPerG),
    );

    const livePos = $derived(toPx(gX, gZ));
    const liveColor = $derived(gForceColor(gMag));
</script>

<div class="gforce card">
    <div class="gforce-square">
        <svg viewBox="{vbMin} {vbMin} {vbSize} {vbSize}" preserveAspectRatio="xMidYMid meet">
        <!-- Envelope -->
        <circle {cx} {cy} r={radius} class="envelope" />

        <!-- Reference rings -->
        {#each referenceRings as r}
            <circle {cx} {cy} {r} class="ref-ring" />
        {/each}

        <!-- Cross-hairs -->
        <line
            x1={cx - radius}
            y1={cy}
            x2={cx + radius}
            y2={cy}
            class="crosshair"
        />
        <line
            x1={cx}
            y1={cy - radius}
            x2={cx}
            y2={cy + radius}
            class="crosshair"
        />

        <!-- Axis labels. BRAKE/ACCEL fit easily because the viewBox is wider
             than their rendered width; LEFT/RIGHT do not, so they're anchored
             at the viewBox edge and grow INWARD (text-anchor start/end) - that
             guarantees the full word fits inside the SVG at any render scale. -->
        <text x={cx} y={cy - radius - 4} text-anchor="middle" class="axis"
            >BRAKE</text
        >
        <text x={cx} y={cy + radius + 12} text-anchor="middle" class="axis"
            >ACCEL</text
        >
        <text x={vbMin + 4} y={cy + 3} text-anchor="start" class="axis"
            >LEFT</text
        >
        <text x={vbMin + vbSize - 4} y={cy + 3} text-anchor="end" class="axis"
            >RIGHT</text
        >

        <!-- Trail dots -->
        {#each trail as s (s.id)}
            {@const p = toPx(s.x, s.z)}
            <circle
                cx={p.px}
                cy={p.py}
                r="2"
                class="trail-dot"
                fill-opacity={trailOpacity(s.tMs) * 0.45}
            />
        {/each}

        <!-- Peak markers -->
        {#each peaks as p, i (i)}
            {#if p !== null}
                {@const pp = toPx(p.x, p.z)}
                <circle
                    cx={pp.px}
                    cy={pp.py}
                    r="4"
                    class="peak"
                    fill-opacity={peakOpacity(p)}
                />
            {/if}
        {/each}

        <!-- Live halo (1 g) -->
        <circle cx={livePos.px} cy={livePos.py} r={pxPerG} class="halo" />

        <!-- Live dot -->
        <circle
            cx={livePos.px}
            cy={livePos.py}
            r="6"
            fill={liveColor}
            class="live"
        />
    </svg>

        <div class="readout">
            <span class="label">G</span>
            <SmoothedReadout
                value={gMag}
                halflifeMs={80}
                unit="g"
                format={(n) => n.toFixed(1)}
            />
        </div>
    </div>
</div>

<style>
    .gforce {
        position: relative;
        display: flex;
        align-items: center;
        justify-content: center;
        width: 100%;
        height: 100%;
        min-width: 0;
        min-height: 0;

        /* Override .card's compact padding - the dial needs breathing room
           around its 0..envelopeG ring so axis labels don't crowd the rim. */
        padding: var(--space-4);
        box-sizing: border-box;
    }
    svg {
        /* Fills the square wrapper; the wrapper enforces the round-graphic
           aspect ratio so axis labels and the readout anchor to the dial
           rather than the cell. */
        display: block;
        width: 100%;
        height: 100%;
        overflow: hidden;
    }
    .gforce-square {
        /* Round-graphic pattern: square sized to the smaller cell dimension
           so the dial stays circular and grows with the cell without
           overflowing on either axis. Establishes the positioning context
           for `.readout` so the corner overlay anchors to the dial, not the
           (potentially wider) cell. */
        position: relative;
        width: min(100cqw, 100cqh);
        height: min(100cqw, 100cqh);
        margin: 0 auto;
    }
    .envelope {
        fill: none;
        stroke: var(--border-strong);
        stroke-width: 1.5;
    }
    .ref-ring {
        fill: none;
        stroke: var(--border);
        stroke-width: 1;
        stroke-dasharray: 3 4;
    }
    .crosshair {
        stroke: var(--border);
        stroke-width: 1;
    }
    .axis {
        font-family: var(--font-display);
        font-size: clamp(0.55rem, 2cqi, 0.8rem);
        letter-spacing: var(--tracking-caption);
        text-transform: uppercase;
        fill: var(--text-mute);
    }
    .peak {
        fill: var(--purple);
        stroke: rgba(192, 132, 252, 0.45);
        stroke-width: 1;
    }
    .trail-dot {
        fill: var(--accent);
    }
    .halo {
        fill: rgba(255, 122, 24, 0.06);
        stroke: rgba(255, 122, 24, 0.2);
        stroke-width: 1;
        pointer-events: none;
    }
    .live {
        filter: drop-shadow(0 0 6px var(--accent-glow));
    }
    .readout {
        position: absolute;
        bottom: var(--space-2);
        right: var(--space-3);
        display: flex;
        flex-direction: column;
        align-items: flex-end;
        line-height: 1.05;
    }
    .label {
        font-family: var(--font-display);
        font-size: clamp(0.55rem, 2cqi, 0.8rem);
        letter-spacing: var(--tracking-caption);
        text-transform: uppercase;
        color: var(--text-mute);
        line-height: 1;
    }
    .readout :global(.mono) {
        font-size: clamp(0.9rem, 5cqi, 1.75rem);
        color: var(--text);
        font-weight: 600;
    }
</style>
