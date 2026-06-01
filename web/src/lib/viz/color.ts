/**
 * Band-color helpers for telemetry visualisations.
 *
 * Each public function maps a measured quantity to a CSS color string by
 * locating the input within a named band and lerping between that band's
 * endpoint colors. `lerpHex` is the only interpolator; all band functions
 * reduce to (band-lookup, local-t, lerpHex).
 */

const COLD = '#4fc3ff';
const OPTIMAL = '#5dd06a';
const WARM = '#ffb547';
const HOT = '#ff5566';
const NO_SLIP = '#4a6280';

interface Rgb {
  r: number;
  g: number;
  b: number;
}

function parseHex(hex: string): Rgb {
  const h = hex.startsWith('#') ? hex.slice(1) : hex;
  if (h.length !== 6) {
    throw new Error(`parseHex: expected 6-digit hex, got "${hex}"`);
  }
  return {
    r: parseInt(h.slice(0, 2), 16),
    g: parseInt(h.slice(2, 4), 16),
    b: parseInt(h.slice(4, 6), 16)
  };
}

function clamp01(t: number): number {
  if (t < 0) return 0;
  if (t > 1) return 1;
  return t;
}

/** Lerp two `#rrggbb` colors and emit `rgb(r, g, b)` with integer channels. `t` clamped to 0..1. */
export function lerpHex(a: string, b: string, t: number): string {
  const ca = parseHex(a);
  const cb = parseHex(b);
  const k = clamp01(t);
  const r = Math.round(ca.r + (cb.r - ca.r) * k);
  const g = Math.round(ca.g + (cb.g - ca.g) * k);
  const bb = Math.round(ca.b + (cb.b - ca.b) * k);
  return `rgb(${r}, ${g}, ${bb})`;
}

/**
 * Surface tyre temperature → color.
 * Bands (°C): <70 cold, 70–95 optimal, 95–110 warm, >110 hot.
 */
export function surfaceTempColor(tempC: number): string {
  if (tempC <= 70) return lerpHex(COLD, COLD, 0);
  if (tempC <= 95) return lerpHex(COLD, OPTIMAL, (tempC - 70) / 25);
  if (tempC <= 110) return lerpHex(OPTIMAL, WARM, (tempC - 95) / 15);
  if (tempC <= 130) return lerpHex(WARM, HOT, (tempC - 110) / 20);
  return lerpHex(HOT, HOT, 0);
}

/**
 * Brake disc temperature → color, tuned for F1 carbon-carbon brakes whose
 * operating window is 400–1000°C with peaks of 1000–1200°C under heavy
 * braking and oxidation/wear risk above ~1200°C.
 *
 * Bands (°C): <200 cold, 200–500 warming, 500–900 optimal plateau,
 * 900–1050 upper window, 1050–1150 peak, >1150 oxidation risk.
 * The optimal plateau is deliberately wide so the widget reads green
 * across the entire normal operating range and only escalates when
 * something noteworthy happens.
 */
export function brakeTempColor(tempC: number): string {
  if (tempC <= 200) return lerpHex(COLD, COLD, 0);
  if (tempC <= 500) return lerpHex(COLD, OPTIMAL, (tempC - 200) / 300);
  if (tempC <= 900) return lerpHex(OPTIMAL, OPTIMAL, 0);
  if (tempC <= 1050) return lerpHex(OPTIMAL, WARM, (tempC - 900) / 150);
  if (tempC <= 1150) return lerpHex(WARM, HOT, (tempC - 1050) / 100);
  return lerpHex(HOT, HOT, 0);
}

/**
 * G-force magnitude (g) → color. 0g cyan → 1g amber → ≥2g red.
 */
export function gForceColor(gMag: number): string {
  if (gMag <= 0) return lerpHex(COLD, COLD, 0);
  if (gMag <= 1) return lerpHex(COLD, WARM, gMag);
  if (gMag <= 2) return lerpHex(WARM, HOT, gMag - 1);
  return lerpHex(HOT, HOT, 0);
}

/**
 * Slip ratio magnitude → color. 0 no-slip → 0.1 amber → ≥0.25 red.
 */
export function slipColor(absSlip: number): string {
  if (absSlip <= 0) return lerpHex(NO_SLIP, NO_SLIP, 0);
  if (absSlip <= 0.1) return lerpHex(NO_SLIP, WARM, absSlip / 0.1);
  if (absSlip <= 0.25) return lerpHex(WARM, HOT, (absSlip - 0.1) / 0.15);
  return lerpHex(HOT, HOT, 0);
}

/**
 * Fuel fraction (0..1) → color. 1.0 green → 0.3 amber → ≤0.1 red.
 */
export function fuelColor(fraction: number): string {
  if (fraction >= 1) return lerpHex(OPTIMAL, OPTIMAL, 0);
  if (fraction >= 0.3) return lerpHex(WARM, OPTIMAL, (fraction - 0.3) / 0.7);
  if (fraction >= 0.1) return lerpHex(HOT, WARM, (fraction - 0.1) / 0.2);
  return lerpHex(HOT, HOT, 0);
}
