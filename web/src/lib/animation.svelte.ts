export function clamp01(x: number): number {
  if (x < 0) return 0;
  if (x > 1) return 1;
  return x;
}

export function clamp(x: number, min: number, max: number): number {
  if (x < min) return min;
  if (x > max) return max;
  return x;
}

export function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

/**
 * Exponential-decay smoother driven by requestAnimationFrame.
 *
 * `value` chases `targetValue` with the given half-life in milliseconds:
 * every `halflifeMs` of wall time, the remaining distance halves.
 * Frame-rate independent because the decay factor is recomputed from
 * the actual `dt` between RAF ticks.
 */
export class Smoothed {
  #value = $state(0);
  #target: number;
  #halflifeMs: number;
  #lastMs = 0;
  #rafId: number | null = null;
  #disposed = false;

  constructor(initial: number, halflifeMs: number) {
    this.#value = initial;
    this.#target = initial;
    this.#halflifeMs = Math.max(1, halflifeMs);
    this.#start();
  }

  get value(): number {
    return this.#value;
  }

  target(v: number): void {
    this.#target = v;
  }

  setHalflife(halflifeMs: number): void {
    this.#halflifeMs = Math.max(1, halflifeMs);
  }

  /** Force value and target to `v` with no decay; used to seed the first real sample. */
  snap(v: number): void {
    this.#target = v;
    this.#value = v;
  }

  dispose(): void {
    this.#disposed = true;
    if (this.#rafId !== null && typeof cancelAnimationFrame !== 'undefined') {
      cancelAnimationFrame(this.#rafId);
      this.#rafId = null;
    }
  }

  #start(): void {
    if (typeof requestAnimationFrame === 'undefined') return;
    this.#lastMs = performance.now();
    const step = (now: number) => {
      if (this.#disposed) return;
      const dt = now - this.#lastMs;
      this.#lastMs = now;
      if (dt > 0) {
        const decay = 1 - Math.pow(0.5, dt / this.#halflifeMs);
        const next = this.#value + (this.#target - this.#value) * decay;
        // Snap when within float noise to let CSS transitions settle.
        this.#value = Math.abs(next - this.#target) < 1e-4 ? this.#target : next;
      }
      this.#rafId = requestAnimationFrame(step);
    };
    this.#rafId = requestAnimationFrame(step);
  }
}

export function smoothed(initial: number, halflifeMs: number): Smoothed {
  return new Smoothed(initial, halflifeMs);
}
