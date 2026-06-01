import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/svelte';
import EmptyState from '../components/EmptyState.svelte';
import type { PumpStatus } from '../settings.svelte';

describe('EmptyState', () => {
  it('renders a neutral stopped message', () => {
    const { container } = render(EmptyState, {
      props: { pumpStatus: { kind: 'stopped' } as PumpStatus, adapter: 'sim', port: 0 },
    });
    expect(container.textContent).toContain('Telemetry stopped');
  });

  it('renders a starting message with the live adapter name', () => {
    const { container } = render(EmptyState, {
      props: {
        pumpStatus: { kind: 'starting', adapter: 'f125', port: 20777 } as PumpStatus,
        adapter: 'sim',
        port: 0,
      },
    });
    expect(container.textContent).toContain('Starting F1 25');
  });

  it('shows the F1 25 hint with the configured port when running', () => {
    const { container } = render(EmptyState, {
      props: {
        pumpStatus: { kind: 'running', adapter: 'f125', port: 12345 } as PumpStatus,
        adapter: 'f125',
        port: 12345,
      },
    });
    expect(container.textContent).toContain('Waiting for telemetry from F1 25');
    expect(container.textContent).toContain('Game Options - Settings - Telemetry Settings');
    expect(container.textContent).toContain('port 12345');
  });

  it('shows the FH6 hint with the configured port when running', () => {
    const { container } = render(EmptyState, {
      props: {
        pumpStatus: { kind: 'running', adapter: 'fh6', port: 6789 } as PumpStatus,
        adapter: 'fh6',
        port: 6789,
      },
    });
    expect(container.textContent).toContain('Forza Horizon 6');
    expect(container.textContent).toContain('Data Out');
    expect(container.textContent).toContain('port 6789');
  });

  it('falls back to the documented F1 25 default port when port is null', () => {
    const { container } = render(EmptyState, {
      props: {
        pumpStatus: { kind: 'running', adapter: 'f125', port: 20777 } as PumpStatus,
        adapter: 'f125',
        port: null,
      },
    });
    expect(container.textContent).toContain('port 20777');
  });

  it('falls back to the documented FH6 default port when port is null', () => {
    const { container } = render(EmptyState, {
      props: {
        pumpStatus: { kind: 'running', adapter: 'fh6', port: 5300 } as PumpStatus,
        adapter: 'fh6',
        port: null,
      },
    });
    expect(container.textContent).toContain('port 5300');
  });

  it('omits the hint line when running and the adapter is sim', () => {
    const { container } = render(EmptyState, {
      props: {
        pumpStatus: { kind: 'running', adapter: 'sim', port: 0 } as PumpStatus,
        adapter: 'sim',
        port: 0,
      },
    });
    expect(container.textContent).toContain('Waiting for telemetry from Sim adapter');
    expect(container.textContent).not.toContain('Enable');
  });

  it('surfaces the error message in the error variant', () => {
    const { container } = render(EmptyState, {
      props: {
        pumpStatus: { kind: 'error', message: 'bind refused on 20777' } as PumpStatus,
        adapter: 'f125',
        port: 20777,
      },
    });
    expect(container.textContent).toContain('Telemetry error');
    expect(container.textContent).toContain('bind refused on 20777');
    expect(container.textContent).toContain('Last selected adapter: F1 25');
  });

  it('never surfaces the word "pump" in any variant', () => {
    const variants: PumpStatus[] = [
      { kind: 'stopped' },
      { kind: 'starting', adapter: 'f125', port: 20777 },
      { kind: 'running', adapter: 'f125', port: 20777 },
      { kind: 'error', message: 'pump exploded' },
    ];
    for (const pumpStatus of variants) {
      const { container, unmount } = render(EmptyState, {
        props: { pumpStatus, adapter: 'f125', port: 20777 },
      });
      // Skip the error variant's surfaced message (operator-supplied text is out of our control).
      const text =
        pumpStatus.kind === 'error'
          ? container.textContent?.replace(pumpStatus.message, '') ?? ''
          : container.textContent ?? '';
      expect(text).not.toMatch(/pump/i);
      unmount();
    }
  });
});
