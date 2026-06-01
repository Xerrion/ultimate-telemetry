import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/svelte';
import ConnectionStatus from '../ConnectionStatus.svelte';
import type { PumpStatus } from '../../settings.svelte';
import type { TelemetryFrame } from '../../telemetry';

// Minimal frame stand-in; the component only checks non-null.
const FRAME = {} as TelemetryFrame;

function pill(container: HTMLElement): HTMLElement {
  const el = container.querySelector('.pill');
  if (!(el instanceof HTMLElement)) throw new Error('pill not found');
  return el;
}

describe('ConnectionStatus', () => {
  it('reads "Live" with tone good when running with a frame', () => {
    const { container } = render(ConnectionStatus, {
      props: {
        pumpStatus: { kind: 'running', adapter: 'f125', port: 20777 } as PumpStatus,
        latest: FRAME,
      },
    });
    const el = pill(container);
    expect(el.textContent).toContain('Live');
    expect(el.dataset.tone).toBe('good');
  });

  it('reads "Waiting" with tone warn when running but no frame yet', () => {
    const { container } = render(ConnectionStatus, {
      props: {
        pumpStatus: { kind: 'running', adapter: 'f125', port: 20777 } as PumpStatus,
        latest: null,
      },
    });
    const el = pill(container);
    expect(el.textContent).toContain('Waiting');
    expect(el.dataset.tone).toBe('warn');
  });

  it('reads "Connecting" with tone warn while starting', () => {
    const { container } = render(ConnectionStatus, {
      props: {
        pumpStatus: { kind: 'starting', adapter: 'f125', port: 20777 } as PumpStatus,
        latest: null,
      },
    });
    const el = pill(container);
    expect(el.textContent).toContain('Connecting');
    expect(el.dataset.tone).toBe('warn');
  });

  it('reads "Stopped" with tone neutral when the pump is stopped', () => {
    const { container } = render(ConnectionStatus, {
      props: {
        pumpStatus: { kind: 'stopped' } as PumpStatus,
        latest: null,
      },
    });
    const el = pill(container);
    expect(el.textContent).toContain('Stopped');
    expect(el.dataset.tone).toBe('neutral');
  });

  it('reads "Error" with tone bad on pump error', () => {
    const { container } = render(ConnectionStatus, {
      props: {
        pumpStatus: { kind: 'error', message: 'bind refused' } as PumpStatus,
        latest: null,
      },
    });
    const el = pill(container);
    expect(el.textContent).toContain('Error');
    expect(el.dataset.tone).toBe('bad');
  });
});
