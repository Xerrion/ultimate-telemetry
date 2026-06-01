import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import WidgetFrame from '../WidgetFrame.svelte';
import type { WidgetCell } from '../types';
import type { TelemetryFrame } from '../../telemetry';
import { dashboardLayout } from '../layout-store.svelte';

const baseFrame: TelemetryFrame = {
  source: 'sim',
  timestampMs: 1,
  slipConvention: 'sim',
  speedMps: 10,
  rpm: 3000,
  maxRpm: 8000,
  gear: 2,
};

function makeCell(type: string, col = 1, row = 1, colSpan = 4, rowSpan = 4): WidgetCell {
  return { id: `t-${type}`, type, col, row, colSpan, rowSpan, config: {} };
}

describe('WidgetFrame', () => {
  beforeEach(() => {
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(() => 0);
    vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
    if (typeof (Element.prototype as unknown as { animate?: unknown }).animate !== 'function') {
      (Element.prototype as unknown as { animate: () => object }).animate = () => ({
        cancel() {}, finished: Promise.resolve(),
        addEventListener() {}, removeEventListener() {},
      });
    }
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('renders an unknown-widget placeholder for an unregistered type', async () => {
    const { container } = render(WidgetFrame, {
      props: { cell: makeCell('not-a-real-widget'), frame: baseFrame },
    });
    await tick();
    const placeholder = container.querySelector('.card-placeholder.missing');
    expect(placeholder).not.toBeNull();
  });

  it('unknown-widget placeholder names the offending type', async () => {
    const { container } = render(WidgetFrame, {
      props: { cell: makeCell('not-a-real-widget'), frame: baseFrame },
    });
    await tick();
    const placeholder = container.querySelector('.card-placeholder.missing');
    expect(placeholder?.textContent).toContain('not-a-real-widget');
  });

  it('renders an unavailable placeholder when supports() returns false', async () => {
    // surface-temps requires frame.wheels which baseFrame omits.
    const { container } = render(WidgetFrame, {
      props: { cell: makeCell('surface-temps'), frame: baseFrame },
    });
    await tick();
    const placeholder = container.querySelector('.card-placeholder.unavailable');
    expect(placeholder).not.toBeNull();
  });

  it('unavailable placeholder shows the widget displayName and a "no data" hint', async () => {
    const { container } = render(WidgetFrame, {
      props: { cell: makeCell('surface-temps'), frame: baseFrame },
    });
    await tick();
    const placeholder = container.querySelector('.card-placeholder.unavailable');
    const label = placeholder?.querySelector('.placeholder-label')?.textContent ?? '';
    const hint = placeholder?.querySelector('.placeholder-hint')?.textContent ?? '';
    expect(label.length).toBeGreaterThan(0);
    expect(hint.toLowerCase()).toContain('no data');
  });

  it('mounts the underlying component when supports() returns true', async () => {
    const { container } = render(WidgetFrame, {
      props: { cell: makeCell('gear'), frame: baseFrame },
    });
    await tick();
    expect(container.querySelector('.gear')?.textContent?.trim()).toBe('2');
    expect(container.querySelector('.card-placeholder')).toBeNull();
  });

  it('applies grid-column and grid-row inline styles from the cell placement', async () => {
    const { container } = render(WidgetFrame, {
      props: { cell: makeCell('gear', 5, 7, 4, 4), frame: baseFrame },
    });
    await tick();
    const outer = container.querySelector<HTMLElement>('.widget-cell');
    expect(outer?.style.getPropertyValue('grid-column')).toBe('5 / span 4');
    expect(outer?.style.getPropertyValue('grid-row')).toBe('7 / span 4');
  });

  it('exposes the cell id and widget id as data attributes for editor selection', async () => {
    const { container } = render(WidgetFrame, {
      props: { cell: makeCell('gear', 1, 1, 4, 4), frame: baseFrame },
    });
    await tick();
    const outer = container.querySelector<HTMLElement>('.widget-cell');
    expect(outer?.getAttribute('data-cell-id')).toBe('t-gear');
    expect(outer?.getAttribute('data-widget-id')).toBe('gear');
  });

  describe('edit mode affordances', () => {
    // Singleton edit-mode toggle isolated per test; reset in finally so a
    // failure here does not bleed editMode=true into siblings.
    afterEach(() => {
      dashboardLayout.editMode = false;
    });

    it('renders no remove button or resize handles when not editing', async () => {
      const { container } = render(WidgetFrame, {
        props: { cell: makeCell('gear', 1, 1, 4, 4), frame: baseFrame },
      });
      await tick();
      expect(container.querySelector('.cell-remove')).toBeNull();
      expect(container.querySelector('.cell-resize')).toBeNull();
    });

    it('renders the ✕ button and three resize handles when editing', async () => {
      dashboardLayout.editMode = true;
      const { container } = render(WidgetFrame, {
        props: { cell: makeCell('gear', 1, 1, 4, 4), frame: baseFrame },
      });
      await tick();
      expect(container.querySelector('.cell-remove')).not.toBeNull();
      expect(container.querySelector('.cell-resize-e')).not.toBeNull();
      expect(container.querySelector('.cell-resize-s')).not.toBeNull();
      expect(container.querySelector('.cell-resize-se')).not.toBeNull();
    });

    it('makes the cell draggable when editing', async () => {
      dashboardLayout.editMode = true;
      const { container } = render(WidgetFrame, {
        props: { cell: makeCell('gear', 1, 1, 4, 4), frame: baseFrame },
      });
      await tick();
      const outer = container.querySelector<HTMLElement>('.widget-cell');
      expect(outer?.getAttribute('draggable')).toBe('true');
    });
  });
});
