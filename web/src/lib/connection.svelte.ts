import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ConnectionStatus, SlipConvention, TelemetryFrame } from './telemetry';
import { isPumpStatus, type PumpStatus } from './settings.svelte';

const TELEMETRY_EVENT = 'telemetry';
const STATUS_EVENT = 'telemetry://status';

const VALID_SLIP_CONVENTIONS: ReadonlySet<SlipConvention> = new Set([
  'sim',
  'f1',
  'forzaNormalized',
]);

export class TelemetryConnection {
  #unlistenFrame: UnlistenFn | null = null;
  #unlistenStatus: UnlistenFn | null = null;
  #disposed = false;
  #warnedSlipConvention = false;

  status = $state<ConnectionStatus>('connecting');
  latest = $state<TelemetryFrame | null>(null);
  pumpStatus = $state<PumpStatus>({ kind: 'stopped' });

  constructor() {
    this.#subscribeFrames();
    this.#subscribeStatus();
  }

  dispose(): void {
    this.#disposed = true;
    if (this.#unlistenFrame) {
      this.#unlistenFrame();
      this.#unlistenFrame = null;
    }
    if (this.#unlistenStatus) {
      this.#unlistenStatus();
      this.#unlistenStatus = null;
    }
  }

  #subscribeFrames(): void {
    listen<TelemetryFrame>(TELEMETRY_EVENT, (event) => {
      const frame = event.payload;
      if (
        frame !== null &&
        typeof frame === 'object' &&
        typeof frame.source === 'string' &&
        typeof frame.timestampMs === 'number'
      ) {
        if (!VALID_SLIP_CONVENTIONS.has(frame.slipConvention)) {
          if (!this.#warnedSlipConvention) {
            this.#warnedSlipConvention = true;
            console.warn(
              `telemetry frame dropped: invalid slipConvention ${JSON.stringify(frame.slipConvention)}`,
            );
          }
          return;
        }
        this.latest = frame;
      }
    }).then(
      (unlisten) => {
        if (this.#disposed) {
          unlisten();
          return;
        }
        this.#unlistenFrame = unlisten;
        this.status = 'open';
      },
      (err) => {
        if (this.#disposed) return;
        this.status = 'error';
        console.error('Failed to subscribe to telemetry events', err);
      },
    );
  }

  #subscribeStatus(): void {
    listen<PumpStatus>(STATUS_EVENT, (event) => {
      const payload = event.payload;
      if (isPumpStatus(payload)) {
        this.pumpStatus = payload;
        if (payload.kind === 'error') {
          this.status = 'error';
        }
        // Drop the last frame as soon as the pump leaves `running`. Otherwise
        // the stale frame from the previous adapter would persist across
        // switches and errors until the next frame arrives.
        if (payload.kind !== 'running') {
          this.latest = null;
        }
      }
    }).then(
      (unlisten) => {
        if (this.#disposed) {
          unlisten();
          return;
        }
        this.#unlistenStatus = unlisten;
      },
      (err) => {
        if (this.#disposed) return;
        console.error('Failed to subscribe to status events', err);
      },
    );
  }
}

export function createTelemetryConnection(): TelemetryConnection {
  return new TelemetryConnection();
}
