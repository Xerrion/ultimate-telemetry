import { describe, it, expect, beforeEach, vi } from 'vitest';
import type { AdapterDescriptor, PumpStatus, Settings } from '../settings.svelte';

type StatusHandler = (event: { payload: unknown }) => void;

const invoke = vi.fn();
const listen = vi.fn();
const unlisten = vi.fn();

let capturedStatusHandler: StatusHandler | null = null;
let listenResolve: ((u: () => void) => void) | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: (event: string, handler: StatusHandler) => {
    capturedStatusHandler = handler;
    return listen(event, handler);
  },
}));

const { SettingsStore } = await import('../settings.svelte');

const SAMPLE_SETTINGS: Settings = {
  schemaVersion: 3,
  adapter: 'f125',
  udpPort: 30000,
  logPackets: true,
  autoRecord: false,
  replay: null,
  overlayEnabled: false,
  overlayPosition: { x: 100, y: 80, width: 520, height: 140 },
};

const SAMPLE_ADAPTERS: AdapterDescriptor[] = [
  { kind: 'sim', displayName: 'Simulator', defaultPort: 0, requiresPort: false },
  { kind: 'f125', displayName: 'F1 25', defaultPort: 20777, requiresPort: true },
];

const SAMPLE_STATUS: PumpStatus = { kind: 'running', adapter: 'f125', port: 20777 };

async function flush(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

function mockInvokeBootstrapHappy(): void {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === 'get_settings') return Promise.resolve(SAMPLE_SETTINGS);
    if (cmd === 'available_adapters') return Promise.resolve(SAMPLE_ADAPTERS);
    if (cmd === 'pump_status') return Promise.resolve(SAMPLE_STATUS);
    return Promise.reject(new Error(`unexpected command: ${cmd}`));
  });
}

function mockListenResolved(): void {
  listen.mockImplementation(() => Promise.resolve(unlisten));
}

function mockListenPending(): void {
  listen.mockImplementation(
    () =>
      new Promise<() => void>((resolve) => {
        listenResolve = resolve;
      }),
  );
}

describe('SettingsStore', () => {
  beforeEach(() => {
    invoke.mockReset();
    listen.mockReset();
    unlisten.mockReset();
    capturedStatusHandler = null;
    listenResolve = null;
  });

  it('load() hydrates fields from all three commands and subscribes to status', async () => {
    mockInvokeBootstrapHappy();
    mockListenResolved();

    const store = new SettingsStore();
    await store.load();

    expect(invoke).toHaveBeenCalledWith('get_settings');
    expect(invoke).toHaveBeenCalledWith('available_adapters');
    expect(invoke).toHaveBeenCalledWith('pump_status');
    expect(store.settings).toEqual(SAMPLE_SETTINGS);
    expect(store.adapters).toEqual(SAMPLE_ADAPTERS);
    expect(store.status).toEqual(SAMPLE_STATUS);
    expect(store.lastError).toBeNull();
    expect(listen).toHaveBeenCalledWith('telemetry://status', expect.any(Function));

    store.dispose();
  });

  it('load() preserves the bootstrap (root-cause) error when listen also fails', async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === 'get_settings') return Promise.reject(new Error('bootstrap down'));
      return Promise.resolve(SAMPLE_ADAPTERS);
    });
    listen.mockImplementation(() => Promise.reject(new Error('listener down')));

    const store = new SettingsStore();
    await store.load();

    expect(store.lastError).toBe('bootstrap down');

    store.dispose();
  });

  it('load() failure on get_settings sets lastError and keeps defaults', async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === 'get_settings') return Promise.reject(new Error('backend down'));
      return Promise.resolve(SAMPLE_ADAPTERS);
    });
    mockListenResolved();

    const store = new SettingsStore();
    await store.load();

    expect(store.lastError).toBe('backend down');
    expect(store.settings.adapter).toBe('sim');
    expect(store.settings.udpPort).toBe(20777);
    expect(store.adapters).toEqual([]);

    store.dispose();
  });

  it('save() happy path updates settings and clears lastError', async () => {
    mockInvokeBootstrapHappy();
    mockListenResolved();
    const store = new SettingsStore();
    await store.load();
    store.lastError = 'prior error';

    const next: Settings = { ...SAMPLE_SETTINGS, udpPort: 31000 };
    invoke.mockImplementationOnce((cmd: string, args: unknown) => {
      expect(cmd).toBe('apply_settings');
      expect(args).toEqual({ next });
      return Promise.resolve(next);
    });

    await store.save(next);

    expect(store.settings).toEqual(next);
    expect(store.lastError).toBeNull();

    store.dispose();
  });

  it('save() failure sets lastError and does NOT mutate settings', async () => {
    mockInvokeBootstrapHappy();
    mockListenResolved();
    const store = new SettingsStore();
    await store.load();
    const before = { ...store.settings };

    invoke.mockImplementationOnce(() => Promise.reject(new Error('bind refused')));
    await store.save({ ...before, udpPort: 999 });

    expect(store.settings).toEqual(before);
    expect(store.lastError).toBe('bind refused');

    store.dispose();
  });

  it('status events update store.status', async () => {
    mockInvokeBootstrapHappy();
    mockListenResolved();
    const store = new SettingsStore();
    await store.load();

    const next: PumpStatus = { kind: 'error', message: 'pump exploded' };
    capturedStatusHandler?.({ payload: next });
    expect(store.status).toEqual(next);

    capturedStatusHandler?.({ payload: { kind: 'stopped' } });
    expect(store.status).toEqual({ kind: 'stopped' });

    store.dispose();
  });

  it('status events with invalid payload are ignored', async () => {
    mockInvokeBootstrapHappy();
    mockListenResolved();
    const store = new SettingsStore();
    await store.load();
    const before = store.status;

    capturedStatusHandler?.({ payload: { kind: 'bogus' } });
    capturedStatusHandler?.({ payload: null });
    capturedStatusHandler?.({ payload: 'nope' });

    expect(store.status).toEqual(before);

    store.dispose();
  });

  it('dispose() calls the unlisten function returned by listen', async () => {
    mockInvokeBootstrapHappy();
    mockListenResolved();
    const store = new SettingsStore();
    await store.load();

    store.dispose();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it('early-dispose before listen() resolves does not throw and detaches once settled', async () => {
    mockInvokeBootstrapHappy();
    mockListenPending();

    const store = new SettingsStore();
    const loadPromise = store.load();
    // Bootstrap invokes resolve; load() awaits the listen() promise next.
    await flush();
    store.dispose();
    listenResolve?.(unlisten);
    await loadPromise;

    expect(unlisten).toHaveBeenCalledTimes(1);
  });
});
