import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import TelemetryDashboard from '../TelemetryDashboard.svelte';
import type { TelemetryFrame } from '../../telemetry';
import { DEFAULT_LAYOUT } from '../../widgets/default-layout';

describe('TelemetryDashboard', () => {
  beforeEach(() => {
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(() => 0);
    vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
    // jsdom doesn't implement WAAPI; Svelte's `fade` transition calls it.
    if (typeof (Element.prototype as unknown as { animate?: unknown }).animate !== 'function') {
      (Element.prototype as unknown as { animate: () => object }).animate = () => ({
        cancel() {},
        finished: Promise.resolve(),
        addEventListener() {},
        removeEventListener() {},
      });
    }
  });
  afterEach(() => vi.restoreAllMocks());

  it('renders the dashboard shell without throwing when frame is null', async () => {
    const { container } = render(TelemetryDashboard, { props: { frame: null } });
    await tick();
    expect(container.querySelector('.dashboard')).not.toBeNull();
    expect(container.querySelector('.gear')?.textContent?.trim()).toBe('—');
  });

  it('renders the gear label for a populated frame', async () => {
    const frame: TelemetryFrame = {
      source: 'sim',
      timestampMs: 1000,
      slipConvention: 'sim',
      speedMps: 50,
      rpm: 4000,
      maxRpm: 8000,
      gear: 3,
      throttle: 0.7,
      brake: 0.0,
      clutch: 0.0,
      steering: 0.1,
      motion: { accelX: 0.2, accelY: 0.1, accelZ: 9.81 },
      wheels: {
        fl: { slipRatio: 0.01 },
        fr: { slipRatio: 0.02 },
        rl: { slipRatio: 0.0 },
        rr: { slipRatio: 0.0 }
      },
      session: { lap: 2, lapTimeMs: 30_000, bestLapMs: 58_000, position: 1 },
      position: { x: 0, y: 0, z: 100 },
      fuel: { fraction: 0.75, capacityL: 60, usedL: 15 }
    };
    const { container } = render(TelemetryDashboard, { props: { frame } });
    await tick();
    expect(container.querySelector('.gear')?.textContent?.trim()).toBe('3');
  });

  it('renders the N gear label for neutral', async () => {
    const frame: TelemetryFrame = { source: 'sim', timestampMs: 1000, slipConvention: 'sim', gear: 0 };
    const { container } = render(TelemetryDashboard, { props: { frame } });
    await tick();
    expect(container.querySelector('.gear')?.textContent?.trim()).toBe('N');
  });

  it('renders the R gear label for reverse', async () => {
    const frame: TelemetryFrame = { source: 'sim', timestampMs: 1000, slipConvention: 'sim', gear: -1 };
    const { container } = render(TelemetryDashboard, { props: { frame } });
    await tick();
    expect(container.querySelector('.gear')?.textContent?.trim()).toBe('R');
  });

  // Regression: the keyed gear div previously sat directly in `.gear-stack`
  // (flex column), so during the fade crossover the outgoing + incoming gear
  // nodes stacked vertically and pushed the dashboard row. The fix wraps them
  // in `.gear-slot` (CSS-grid single cell) so they overlap during transition.
  // We cannot assert real layout in jsdom, so pin the structural invariant:
  // both gear nodes coexist inside `.gear-slot`, not inside `.gear-stack`.
  it('overlaps shift-transition gear nodes inside a single grid slot', async () => {
    const base = { source: 'sim', timestampMs: 1000, slipConvention: 'sim' } as const;
    const { container, rerender } = render(TelemetryDashboard, {
      props: { frame: { ...base, gear: 1 } as TelemetryFrame }
    });
    await tick();
    await rerender({ frame: { ...base, gear: 2 } as TelemetryFrame });
    // No tick / no time advance: both keyed nodes are mid-transition.

    const slot = container.querySelector('.gear-slot');
    expect(slot).not.toBeNull();
    const gearsInSlot = slot!.querySelectorAll(':scope > .gear');
    expect(gearsInSlot.length).toBe(2);
    // Sibling gear nodes must not leak into the flex stack itself.
    const directInStack = container.querySelectorAll('.gear-stack > .gear');
    expect(directInStack.length).toBe(0);
  });

  it('mounts every default-layout cell with no placeholders when all supports() are satisfied', async () => {
    // Synthetic frame populating every optional field gated by a supports()
    // predicate (motion.accelX/Z, wheels, position, fuel, session).
    const frame: TelemetryFrame = {
      source: 'sim',
      timestampMs: 1000,
      slipConvention: 'sim',
      speedMps: 50,
      rpm: 4000,
      maxRpm: 8000,
      gear: 3,
      throttle: 0.5,
      brake: 0.0,
      clutch: 0.0,
      steering: 0.0,
      motion: { accelX: 0.1, accelY: 0.0, accelZ: 9.81 },
      wheels: {
        fl: { slipRatio: 0.01 }, fr: { slipRatio: 0.01 },
        rl: { slipRatio: 0.0 }, rr: { slipRatio: 0.0 },
      },
      session: { lap: 1, lapTimeMs: 10_000, bestLapMs: 60_000, lastLapMs: 62_000, position: 1 },
      position: { x: 0, y: 0, z: 0 },
      fuel: { fraction: 0.5, capacityL: 60, usedL: 30 },
    };
    const { container } = render(TelemetryDashboard, { props: { frame } });
    await tick();
    const cells = container.querySelectorAll('.widget-cell');
    expect(cells.length).toBe(DEFAULT_LAYOUT.cells.length);
    expect(container.querySelectorAll('.widget-cell .card-placeholder').length).toBe(0);
  });

  it('renders every default-layout cell as a direct grid child in declared order', async () => {
    const { container } = render(TelemetryDashboard, { props: { frame: null } });
    await tick();
    const grid = container.querySelector<HTMLElement>('.dashboard');
    expect(grid).not.toBeNull();
    const cellEls = grid!.querySelectorAll<HTMLElement>(':scope > .widget-cell');
    expect(cellEls.length).toBe(DEFAULT_LAYOUT.cells.length);
    DEFAULT_LAYOUT.cells.forEach((expectedCell, i) => {
      expect(cellEls[i]!.getAttribute('data-widget-id')).toBe(expectedCell.type);
      expect(cellEls[i]!.style.getPropertyValue('grid-column')).toBe(
        `${expectedCell.col} / span ${expectedCell.colSpan}`,
      );
      expect(cellEls[i]!.style.getPropertyValue('grid-row')).toBe(
        `${expectedCell.row} / span ${expectedCell.rowSpan}`,
      );
    });
  });
});
