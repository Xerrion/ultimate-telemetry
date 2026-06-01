import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type AdapterKind = 'sim' | 'f125' | 'fh6';

// Placeholder per-adapter option blocks; both backends currently serialize as
// empty objects but the keys must round-trip so `settings_roundtrip` passes.
export interface F125Options {
  [key: string]: never;
}
export interface Fh6Options {
  [key: string]: never;
}

export interface OverlayPosition {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ReplayOptions {
  path: string;
}

export interface Settings {
  schemaVersion: number;
  adapter: AdapterKind;
  udpPort: number;
  logPackets: boolean;
  autoRecord: boolean;
  // The backend rename collapses `f1_25` to itself, NOT `f125`. Keep the
  // literal `f1_25` key here so JSON round-trips byte-identically to disk.
  f1_25?: F125Options | null;
  fh6?: Fh6Options | null;
  replay?: ReplayOptions | null;
  overlayEnabled: boolean;
  overlayPosition: OverlayPosition;
}

export interface AdapterDescriptor {
  kind: AdapterKind;
  displayName: string;
  defaultPort: number;
  requiresPort: boolean;
}

export type PumpStatus =
  | { kind: 'stopped' }
  | { kind: 'starting'; adapter: AdapterKind; port: number }
  | { kind: 'running'; adapter: AdapterKind; port: number }
  | { kind: 'error'; message: string };

const STATUS_EVENT = 'telemetry://status';

export const DEFAULT_SETTINGS: Settings = {
  schemaVersion: 3,
  adapter: 'sim',
  udpPort: 20777,
  logPackets: false,
  autoRecord: false,
  replay: null,
  overlayEnabled: false,
  overlayPosition: { x: 100, y: 80, width: 480, height: 140 },
};

const DEFAULT_STATUS: PumpStatus = { kind: 'stopped' };

export class SettingsStore {
  #unlisten: UnlistenFn | null = null;
  #disposed = false;

  settings = $state<Settings>({ ...DEFAULT_SETTINGS });
  adapters = $state<AdapterDescriptor[]>([]);
  status = $state<PumpStatus>(DEFAULT_STATUS);
  lastError = $state<string | null>(null);

  async load(): Promise<void> {
    try {
      const [settings, adapters, status] = await Promise.all([
        invoke<Settings>('get_settings'),
        invoke<AdapterDescriptor[]>('available_adapters'),
        invoke<PumpStatus>('pump_status'),
      ]);
      this.settings = settings;
      this.adapters = adapters;
      this.status = status;
      this.lastError = null;
    } catch (err) {
      this.lastError = err instanceof Error ? err.message : String(err);
    }

    // Listener subscription is independent of the bootstrap invokes - even when
    // those fail (e.g. running in browser dev) we still want live status updates
    // if the event bus is reachable.
    try {
      const unlisten = await listen<PumpStatus>(STATUS_EVENT, (event) => {
        const payload = event.payload;
        if (isPumpStatus(payload)) {
          this.status = payload;
        }
      });
      if (this.#disposed) {
        unlisten();
        return;
      }
      this.#unlisten = unlisten;
    } catch (err) {
      // Bootstrap failure is root cause; do not let a subsequent listener
      // failure clobber it. Only record this error if no prior one stuck.
      if (this.lastError === null) {
        this.lastError = err instanceof Error ? err.message : String(err);
      }
    }
  }

  async save(next: Settings): Promise<void> {
    try {
      const applied = await invoke<Settings>('apply_settings', { next });
      this.settings = applied;
      this.lastError = null;
    } catch (err) {
      this.lastError = err instanceof Error ? err.message : String(err);
    }
  }

  dispose(): void {
    this.#disposed = true;
    if (this.#unlisten) {
      this.#unlisten();
      this.#unlisten = null;
    }
  }
}

export function isPumpStatus(value: unknown): value is PumpStatus {
  if (value === null || typeof value !== 'object') return false;
  const kind = (value as { kind?: unknown }).kind;
  return kind === 'stopped' || kind === 'starting' || kind === 'running' || kind === 'error';
}
