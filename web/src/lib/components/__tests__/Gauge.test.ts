import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import Gauge from '../Gauge.svelte';

// Smoothed's RAF loop is mocked to a no-op so the visible value stays at the
// initial sample (`value ?? min`); this lets us assert on a deterministic pct.
describe('Gauge', () => {
  beforeEach(() => {
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(() => 0);
    vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  });
  afterEach(() => vi.restoreAllMocks());

  function meter(container: HTMLElement): HTMLElement {
    const el = container.querySelector('[role="meter"]');
    if (el === null) throw new Error('meter element not found');
    return el as HTMLElement;
  }
  function fill(container: HTMLElement): HTMLElement {
    const el = container.querySelector('.fill');
    if (el === null) throw new Error('fill element not found');
    return el as HTMLElement;
  }

  it('publishes aria-valuemin/max/now and renders the label', async () => {
    const { container, getByText } = render(Gauge, {
      props: { label: 'Speed', value: 0.5, min: 0, max: 1 }
    });
    await tick();
    expect(getByText('Speed')).toBeInTheDocument();
    const m = meter(container);
    expect(m.getAttribute('aria-valuemin')).toBe('0');
    expect(m.getAttribute('aria-valuemax')).toBe('1');
    expect(m.getAttribute('aria-valuenow')).toBe('0.5');
  });

  it('scales fill by (value - min) / range', async () => {
    const { container } = render(Gauge, {
      props: { label: 'X', value: 50, min: 0, max: 100 }
    });
    await tick();
    expect(fill(container).style.transform).toBe('scaleX(0.5)');
  });

  it('clamps fill to 0 when value is below min', async () => {
    const { container } = render(Gauge, {
      props: { label: 'X', value: -1, min: 0, max: 1 }
    });
    await tick();
    expect(fill(container).style.transform).toBe('scaleX(0)');
  });

  it('clamps fill to 1 when value exceeds max', async () => {
    const { container } = render(Gauge, {
      props: { label: 'X', value: 2, min: 0, max: 1 }
    });
    await tick();
    expect(fill(container).style.transform).toBe('scaleX(1)');
  });

  it('treats undefined value as min (empty fill)', async () => {
    const { container } = render(Gauge, {
      props: { label: 'X', value: undefined, min: 0, max: 1 }
    });
    await tick();
    expect(fill(container).style.transform).toBe('scaleX(0)');
  });
});
