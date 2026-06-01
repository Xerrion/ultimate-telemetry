<script lang="ts">
  import { clamp01 } from '../animation.svelte';

  interface Props {
    rpm?: number;
    maxRpm?: number;
    gear?: number;
    revLightsPercent?: number;
    revLightsBitValue?: number;
    suggestedGear?: number;
  }

  const {
    rpm,
    maxRpm,
    gear,
    revLightsPercent,
    revLightsBitValue,
    suggestedGear,
  }: Props = $props();

  type LedColor = 'green' | 'red' | 'blue';

  // F1 25 native layout: 5 green (left), 5 red (middle), 5 blue (right).
  // Percent thresholds mirror the on-wheel sweep so the fallback path
  // (when only rpm/maxRpm are available) reads identically to the bitfield
  // path that the game would normally drive.
  const LEDS: ReadonlyArray<{ color: LedColor; activatePct: number }> = [
    { color: 'green', activatePct: 20 },
    { color: 'green', activatePct: 35 },
    { color: 'green', activatePct: 50 },
    { color: 'green', activatePct: 60 },
    { color: 'green', activatePct: 68 },
    { color: 'red',   activatePct: 74 },
    { color: 'red',   activatePct: 80 },
    { color: 'red',   activatePct: 85 },
    { color: 'red',   activatePct: 89 },
    { color: 'red',   activatePct: 92 },
    { color: 'blue',  activatePct: 94 },
    { color: 'blue',  activatePct: 96 },
    { color: 'blue',  activatePct: 97 },
    { color: 'blue',  activatePct: 98 },
    { color: 'blue',  activatePct: 99 },
  ];

  const LED_COUNT = 15;
  // Mask of the 15 game-authored LED bits; sentinel for "all on = shift NOW".
  const ALL_LEDS_MASK = 0x7fff;
  // RPM fraction at which the fallback path triggers the full-bar flash, used
  // only when neither bitfield nor suggested-gear cues are reachable.
  const FALLBACK_FLASH_FRAC = 0.985;

  function percentFromRpm(r: number | undefined, max: number | undefined): number | undefined {
    if (r === undefined || max === undefined || max <= 0) return undefined;
    return clamp01(r / max) * 100;
  }

  const activeBits = $derived.by<number>(() => {
    // Path 1: game-authored bitfield (preferred - carries per-team LED pattern).
    if (revLightsBitValue !== undefined) {
      return revLightsBitValue & ALL_LEDS_MASK;
    }
    // Path 2/3: percent-driven threshold table. Same shape for both sources.
    const pct =
      revLightsPercent !== undefined ? revLightsPercent : percentFromRpm(rpm, maxRpm);
    if (pct === undefined) return 0;
    let mask = 0;
    for (let i = 0; i < LED_COUNT; i++) {
      if (pct >= LEDS[i].activatePct) mask |= 1 << i;
    }
    return mask;
  });

  const flashing = $derived.by<boolean>(() => {
    if (revLightsBitValue !== undefined) {
      return (revLightsBitValue & ALL_LEDS_MASK) === ALL_LEDS_MASK;
    }
    if (suggestedGear !== undefined && gear !== undefined && gear > 0 && suggestedGear > gear) {
      return true;
    }
    // Fallback only when no game-authored cue is reachable - otherwise we'd
    // shadow the game's own flash decision with a redundant rpm heuristic.
    if (revLightsPercent !== undefined || suggestedGear !== undefined) return false;
    const pct = percentFromRpm(rpm, maxRpm);
    return pct !== undefined && pct >= FALLBACK_FLASH_FRAC * 100;
  });

  // Past the limiter the driver missed the shift; freeze the bar solid blue
  // with no motion so the absence of animation reads as "too late" - distinct
  // from the 8 Hz flash that means "shift now". Takes precedence over flash.
  const overRevving = $derived(
    rpm !== undefined && maxRpm !== undefined && maxRpm > 0 && rpm >= maxRpm,
  );
</script>

<div class="overlay">
  <div class="leds" class:flashing={flashing && !overRevving} class:over-rev={overRevving} aria-hidden="true">
    {#each LEDS as led, i (i)}
      <span
        class="led"
        class:on={(activeBits & (1 << i)) !== 0}
        class:green={led.color === 'green'}
        class:red={led.color === 'red'}
        class:blue={led.color === 'blue'}
      ></span>
    {/each}
  </div>
</div>

<style>
  /* No background, no border on the root: the overlay window is transparent
     and the parent container is transparent too. Solid pixels are confined to
     the .led rectangles so the game shows through every non-content pixel. */
  .overlay {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0 22px;
    box-sizing: border-box;
  }

  .leds {
    display: flex;
    align-items: center;
    gap: 5px;
    flex: 0 0 auto;
  }

  .led {
    width: 22px;
    height: 42px;
    border-radius: 4px;
    /* Off LEDs read as faint slate; the muted alpha keeps an active LED next
       to them dominant in peripheral vision. */
    background: rgba(31, 41, 55, 0.4);
    box-sizing: border-box;
    color: transparent;
    transition: color 60ms linear, background-color 60ms linear, box-shadow 60ms linear;
  }

  .led.green { color: #4ade80; }
  .led.red   { color: #ef4444; }
  .led.blue  { color: #60a5fa; }

  .led.on {
    background: currentColor;
    box-shadow:
      0 0 4px currentColor,
      0 0 12px color-mix(in srgb, currentColor 60%, transparent);
  }

  /* Flash overrides per-LED color so the whole bar reads as one "shift NOW"
     signal rather than 15 individual indicators competing for attention. */
  .leds.flashing .led {
    background: #60a5fa;
    color: #60a5fa;
    box-shadow:
      0 0 6px #60a5fa,
      0 0 24px rgba(96, 165, 250, 0.7);
    animation: led-flash 125ms steps(2, jump-none) infinite;
  }

  /* Over-rev: all 15 lit solid blue, no motion. The stillness IS the cue -
     reading as "you missed the shift" by contrast with the 8 Hz flash that
     means "shift now". Declared after .leds.flashing so equal-specificity
     order wins when both states briefly coexist on a transition frame. */
  .leds.over-rev .led {
    background: #60a5fa;
    color: #60a5fa;
    box-shadow:
      0 0 6px #60a5fa,
      0 0 24px rgba(96, 165, 250, 0.7);
    animation: none;
    opacity: 1;
  }

  /* 8 Hz on/off binary signal (full cycle 125ms; two equal steps swap opacity).
     The step function avoids a sine fade that peripheral vision misreads as
     "almost on" instead of the unambiguous shift cue. */
  @keyframes led-flash {
    0%   { opacity: 1; }
    100% { opacity: 0.35; }
  }

  @media (prefers-reduced-motion: reduce) {
    .leds.flashing .led {
      animation: none;
      opacity: 1;
    }
  }
</style>
