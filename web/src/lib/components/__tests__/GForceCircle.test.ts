import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import GForceCircle from '../GForceCircle.svelte';

/**
 * Regression: the input-driven effect inside GForceCircle previously read
 * `trail` / `peaks` reactively and wrote them back, creating a self-loop that
 * appended many samples per real prop update and saturated the main thread.
 * The fix is `untrack(() => trail)` (and peers) so the effect's dep set is the
 * accel props only. This test exercises rapid prop changes and asserts that
 * the trail does not balloon to TRAIL_CAP (240).
 */
describe('GForceCircle', () => {
  beforeEach(() => {
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(() => 0);
    vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  function countTrailDots(container: HTMLElement): number {
    return container.querySelectorAll('svg circle[r="2"]').length;
  }

  it('does not self-loop: trail size is bounded by the number of prop updates', async () => {
    const { container, rerender } = render(GForceCircle, {
      props: { accelX: 0, accelY: 0, accelZ: 0 }
    });
    await tick();

    const UPDATES = 10;
    for (let i = 1; i <= UPDATES; i++) {
      await rerender({ accelX: i * 0.5, accelY: 0, accelZ: i * 0.3 });
      await tick();
    }

    const dots = countTrailDots(container);
    // With the self-loop bug, the trail would saturate at TRAIL_CAP=240. With
    // untrack in place, each prop change appends at most one sample; allow a
    // small slack for the initial mount frame.
    expect(dots).toBeLessThanOrEqual(UPDATES + 2);
  });

  it('renders without throwing each_key_duplicate under rapid synchronous updates', async () => {
    const errors: string[] = [];
    const errSpy = vi.spyOn(console, 'error').mockImplementation((msg: unknown) => {
      errors.push(String(msg));
    });

    const { rerender } = render(GForceCircle, {
      props: { accelX: 0, accelY: 0, accelZ: 0 }
    });
    await tick();

    for (let i = 0; i < 25; i++) {
      await rerender({ accelX: Math.sin(i), accelY: 0, accelZ: Math.cos(i) });
    }
    await tick();

    const dupKeyHits = errors.filter((m) => m.includes('each_key_duplicate'));
    expect(dupKeyHits).toEqual([]);
    errSpy.mockRestore();
  });

  // With size=200, radius = 100 - 16 = 84, centre = (100, 100). The live dot is
  // the only circle with r="6"; we read its cx/cy and check distance from centre.
  function liveDot(container: HTMLElement): { cx: number; cy: number } {
    const el = container.querySelector('svg circle[r="6"]');
    if (!el) throw new Error('live dot not found');
    return { cx: Number(el.getAttribute('cx')), cy: Number(el.getAttribute('cy')) };
  }

  it('clamps the live dot to the envelope edge on crash-level g', async () => {
    // 5g resultant along (4, 3) -> unit vector (0.8, 0.6); envelope edge at
    // (100 + 0.8*84, 100 + 0.6*84) = (167.2, 150.4).
    const G = 9.81;
    const { container } = render(GForceCircle, {
      props: { accelX: 4 * G, accelY: 0, accelZ: 3 * G, size: 200 }
    });
    await tick();

    const { cx, cy } = liveDot(container);
    const dist = Math.hypot(cx - 100, cy - 100);
    expect(dist).toBeCloseTo(84, 0);
    expect(cx).toBeCloseTo(167.2, 1);
    expect(cy).toBeCloseTo(150.4, 1);
  });

  it('does not clamp when the vector is inside the envelope', async () => {
    // 1g along +Z (envelopeG = 1.6) -> unmodified scale; dot at (100, 100 + 1*pxPerG).
    const G = 9.81;
    const { container } = render(GForceCircle, {
      props: { accelX: 0, accelY: 0, accelZ: 1 * G, size: 200 }
    });
    await tick();

    const { cx, cy } = liveDot(container);
    const pxPerG = 84 / 1.6; // radius / envelopeG
    expect(cx).toBeCloseTo(100, 1);
    expect(cy).toBeCloseTo(100 + pxPerG, 1);
  });
});
