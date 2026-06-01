<script lang="ts">
    import { Smoothed, clamp, clamp01 } from "../animation.svelte";
    import SmoothedReadout from "./SmoothedReadout.svelte";

    interface Props {
        label: string;
        value: number | undefined;
        min: number;
        max: number;
        unit?: string;
        redline?: number;
        format?: (n: number) => string;
    }

    const {
        label,
        value,
        min,
        max,
        unit = "",
        redline,
        format,
    }: Props = $props();

    const fmt = $derived(format ?? ((n: number) => n.toFixed(0)));

    // Arc sweep: 240° total, centered at bottom; -120° (start) to +120° (end).
    const ARC_START = -120;
    const ARC_END = 120;
    const ARC_SPAN = ARC_END - ARC_START;

    // Needle smoother is kept locally because the SVG transform animates
    // continuously; the textual readout is delegated to SmoothedReadout.
    // svelte-ignore state_referenced_locally
    const smoothed = new Smoothed(clamp(value ?? min, min, max), 90);

    $effect(() => {
        smoothed.target(clamp(value ?? min, min, max));
    });
    $effect(() => () => smoothed.dispose());

    const range = $derived(Math.max(1e-9, max - min));
    const pct = $derived(clamp01((smoothed.value - min) / range));
    const angleDeg = $derived(ARC_START + pct * ARC_SPAN);

    const redlinePct = $derived(
        redline === undefined ? null : clamp01((redline - min) / range),
    );
    const redlineActive = $derived(
        redline !== undefined && smoothed.value > redline,
    );

    // SVG arc helpers: viewBox is 200x200, gauge centered at (100,110), radius 80.
    const CX = 100;
    const CY = 110;
    const R = 80;

    function polar(
        angleDegrees: number,
        radius: number,
    ): { x: number; y: number } {
        const rad = (angleDegrees - 90) * (Math.PI / 180);
        return {
            x: CX + radius * Math.cos(rad),
            y: CY + radius * Math.sin(rad),
        };
    }

    function arcPath(fromDeg: number, toDeg: number, radius: number): string {
        const start = polar(fromDeg, radius);
        const end = polar(toDeg, radius);
        const largeArc = Math.abs(toDeg - fromDeg) > 180 ? 1 : 0;
        return `M ${start.x} ${start.y} A ${radius} ${radius} 0 ${largeArc} 1 ${end.x} ${end.y}`;
    }

    const trackPath = arcPath(ARC_START, ARC_END, R);
    const redlinePath = $derived(
        redlinePct === null
            ? null
            : arcPath(ARC_START + redlinePct * ARC_SPAN, ARC_END, R),
    );

    // Tick marks every 10% of span.
    const ticks = Array.from(
        { length: 11 },
        (_, i) => ARC_START + (i / 10) * ARC_SPAN,
    );
</script>

<div
    class="dial card"
    class:redline-active={redlineActive}
    role="meter"
    aria-label={label}
    aria-valuemin={min}
    aria-valuemax={max}
    aria-valuenow={Math.round(smoothed.value)}
>
    <svg viewBox="0 0 200 200" preserveAspectRatio="xMidYMid meet">
        <!-- Track -->
        <path d={trackPath} class="track" />

        <!-- Redline arc -->
        {#if redlinePath}
            <path d={redlinePath} class="redline" />
        {/if}

        <!-- Ticks -->
        {#each ticks as t, i}
            {@const inner = polar(t, R - 4)}
            {@const outer = polar(t, R + 4)}
            <line
                x1={inner.x}
                y1={inner.y}
                x2={outer.x}
                y2={outer.y}
                class="tick"
                class:major={i % 5 === 0}
            />
        {/each}

        <!-- Needle: rotates around hub -->
        <g
            class="needle-group"
            style:transform="rotate({angleDeg}deg)"
            style:transform-origin="{CX}px {CY}px"
        >
            <line x1={CX} y1={CY} x2={CX} y2={CY - R + 8} class="needle" />
        </g>

        <!-- Hub -->
        <circle cx={CX} cy={CY} r="6" class="hub" />

        <!-- Shift light -->
        {#if redline !== undefined}
            <circle
                cx={CX}
                cy={CY - R - 10}
                r="4"
                class="shift-light"
                class:on={redlineActive}
            />
        {/if}
    </svg>

    <div class="readout">
        <span class="value">
            <SmoothedReadout {value} format={fmt} halflifeMs={90} />
        </span>
        {#if unit}<span class="unit mono">{unit}</span>{/if}
        <span class="label">{label}</span>
    </div>
</div>

<style>
    .dial {
        position: relative;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        min-height: 0;
    }

    svg {
        /* Fill the cell. preserveAspectRatio="xMidYMid meet" on the <svg>
           keeps the dial square and centred inside whatever rectangle the
           cell hands us, so no width cap is needed. */
        flex: 1 1 auto;
        width: 100%;
        height: 100%;
        min-height: 0;
        display: block;
        overflow: visible;
    }

    .track {
        fill: none;
        stroke: rgba(255, 255, 255, 0.07);
        stroke-width: 8;
        stroke-linecap: round;
    }

    .redline {
        fill: none;
        stroke: var(--bad);
        stroke-width: 8;
        stroke-linecap: round;
        opacity: 0.55;
    }

    .tick {
        stroke: rgba(255, 255, 255, 0.25);
        stroke-width: 1;
    }
    .tick.major {
        stroke: rgba(255, 255, 255, 0.55);
        stroke-width: 1.6;
    }

    .needle-group {
        transition: transform 60ms linear;
    }

    .needle {
        stroke: var(--accent);
        stroke-width: 2.2;
        stroke-linecap: round;
        filter: drop-shadow(0 0 4px var(--accent-glow));
    }

    .hub {
        fill: var(--surface);
        stroke: var(--accent);
        stroke-width: 1.5;
    }

    .shift-light {
        fill: rgba(255, 59, 46, 0.15);
        stroke: rgba(255, 59, 46, 0.3);
        stroke-width: 1;
        transition: fill var(--dur-fast) linear;
    }
    .shift-light.on {
        fill: var(--bad);
        stroke: var(--bad);
        animation: shift-pulse 0.35s ease-in-out infinite alternate;
    }

    .readout {
        position: absolute;
        bottom: var(--space-3);
        left: 0;
        right: 0;
        text-align: center;
        pointer-events: none;
    }
    .value {
        font-size: clamp(1rem, 8cqi, 2.5rem);
        font-weight: 600;
        color: var(--text);
        letter-spacing: -0.02em;
        font-variant-numeric: tabular-nums;
    }
    .unit {
        margin-left: var(--space-1);
        color: var(--text-mute);
        font-size: clamp(0.55rem, 2.5cqi, 0.9rem);
    }
    .label {
        display: block;
        margin-top: var(--space-1);
        font-family: var(--font-display);
        font-size: clamp(0.55rem, 2.5cqi, 0.9rem);
        letter-spacing: var(--tracking-caption);
        text-transform: uppercase;
        color: var(--text-mute);
        line-height: 1;
    }

    .redline-active .value {
        color: var(--bad);
    }

    @keyframes shift-pulse {
        from {
            filter: drop-shadow(0 0 2px rgba(255, 59, 46, 0.5));
        }
        to {
            filter: drop-shadow(0 0 10px rgba(255, 59, 46, 1));
        }
    }
</style>
