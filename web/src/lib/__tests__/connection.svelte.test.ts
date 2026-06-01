import { describe, it, expect, beforeEach, vi } from 'vitest';
import type { TelemetryFrame } from '../telemetry';
import type { PumpStatus } from '../settings.svelte';

type Handler = (event: { payload: unknown }) => void;

const unlisten = vi.fn();
const captured = new Map<string, Handler>();
const pending = new Map<
  string,
  { resolve: (u: () => void) => void; reject: (e: unknown) => void }
>();

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: Handler) => {
    captured.set(event, handler);
    return new Promise<() => void>((resolve, reject) => {
      pending.set(event, { resolve, reject });
    });
  }),
}));

const { TelemetryConnection } = await import('../connection.svelte');

async function flush(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
}

function emit(event: string, payload: unknown): void {
  const handler = captured.get(event);
  if (!handler) throw new Error(`no listener registered for ${event}`);
  handler({ payload });
}

function resolveListen(event: string): void {
  pending.get(event)?.resolve(unlisten);
}

function rejectListen(event: string, err: unknown): void {
  pending.get(event)?.reject(err);
}

describe('TelemetryConnection', () => {
  beforeEach(() => {
    captured.clear();
    pending.clear();
    unlisten.mockReset();
  });

  it('subscribes to telemetry and status events on construction', () => {
    const conn = new TelemetryConnection();
    expect(captured.has('telemetry')).toBe(true);
    expect(captured.has('telemetry://status')).toBe(true);
    expect(conn.status).toBe('connecting');
    expect(conn.pumpStatus).toEqual({ kind: 'stopped' });
    conn.dispose();
  });

  it('flips status to open once the telemetry listener attaches', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();
    expect(conn.status).toBe('open');
    conn.dispose();
    expect(unlisten).toHaveBeenCalledTimes(2);
  });

  it('parses well-formed payloads into latest', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();
    const frame: TelemetryFrame = {
      source: 'sim',
      timestampMs: 123,
      slipConvention: 'sim',
      rpm: 4000,
    };
    emit('telemetry', frame);
    expect(conn.latest).toEqual(frame);
    conn.dispose();
  });

  it('rejects payloads missing envelope fields', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();
    emit('telemetry', { foo: 1 });
    expect(conn.latest).toBeNull();
    emit('telemetry', { source: 'x' });
    expect(conn.latest).toBeNull();
    emit('telemetry', null);
    expect(conn.latest).toBeNull();
    conn.dispose();
  });

  it('drops frames with an invalid slipConvention and warns once', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});

    emit('telemetry', { source: 'x', timestampMs: 1, slipConvention: 'bogus' });
    expect(conn.latest).toBeNull();
    expect(warnSpy).toHaveBeenCalledTimes(1);

    emit('telemetry', { source: 'x', timestampMs: 2, slipConvention: 'also-bad' });
    expect(conn.latest).toBeNull();
    expect(warnSpy).toHaveBeenCalledTimes(1);

    const good: TelemetryFrame = {
      source: 'x',
      timestampMs: 3,
      slipConvention: 'forzaNormalized',
    };
    emit('telemetry', good);
    expect(conn.latest).toEqual(good);

    warnSpy.mockRestore();
    conn.dispose();
  });

  it('updates pumpStatus on status event and mirrors errors into status', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();

    const running: PumpStatus = { kind: 'running', adapter: 'sim', port: 0 };
    emit('telemetry://status', running);
    expect(conn.pumpStatus).toEqual(running);
    expect(conn.status).toBe('open');

    const errored: PumpStatus = { kind: 'error', message: 'bind refused' };
    emit('telemetry://status', errored);
    expect(conn.pumpStatus).toEqual(errored);
    expect(conn.status).toBe('error');

    conn.dispose();
  });

  it('ignores malformed status payloads', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();
    emit('telemetry://status', { kind: 'wat' });
    emit('telemetry://status', null);
    expect(conn.pumpStatus).toEqual({ kind: 'stopped' });
    conn.dispose();
  });

  it.each([
    { kind: 'starting', adapter: 'sim', port: 0 } as PumpStatus,
    { kind: 'stopped' } as PumpStatus,
    { kind: 'error', message: 'x' } as PumpStatus,
  ])('clears latest when pump leaves running ($kind)', async (status) => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();

    const frame: TelemetryFrame = {
      source: 'sim',
      timestampMs: 1,
      slipConvention: 'sim',
      rpm: 1234,
    };
    emit('telemetry', frame);
    expect(conn.latest).toEqual(frame);

    emit('telemetry://status', status);
    expect(conn.latest).toBeNull();

    emit('telemetry', { ...frame, timestampMs: 2 });
    expect(conn.latest?.timestampMs).toBe(2);

    conn.dispose();
  });

  it('does NOT clear latest when a running status repaints over running', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();

    const running: PumpStatus = { kind: 'running', adapter: 'sim', port: 0 };
    emit('telemetry://status', running);

    const frame: TelemetryFrame = {
      source: 'sim',
      timestampMs: 7,
      slipConvention: 'sim',
    };
    emit('telemetry', frame);
    expect(conn.latest).toEqual(frame);

    // Re-emitting Running over Running (e.g. status snapshot on resubscribe)
    // must not wipe the dashboard.
    emit('telemetry://status', running);
    expect(conn.latest).toEqual(frame);

    conn.dispose();
  });

  it('detaches both listeners when dispose runs after subscription resolves', async () => {
    const conn = new TelemetryConnection();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();
    conn.dispose();
    expect(unlisten).toHaveBeenCalledTimes(2);
  });

  it('detaches even when dispose runs before the listen promises resolve', async () => {
    const conn = new TelemetryConnection();
    conn.dispose();
    resolveListen('telemetry');
    resolveListen('telemetry://status');
    await flush();
    expect(unlisten).toHaveBeenCalledTimes(2);
    expect(conn.status).toBe('connecting');
  });

  it('surfaces telemetry subscription failure as error status', async () => {
    const conn = new TelemetryConnection();
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    rejectListen('telemetry', new Error('boom'));
    await flush();
    expect(conn.status).toBe('error');
    errSpy.mockRestore();
    conn.dispose();
  });
});
