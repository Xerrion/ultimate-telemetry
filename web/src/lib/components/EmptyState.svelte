<script lang="ts">
  import type { AdapterKind, PumpStatus } from '../settings.svelte';

  interface Props {
    pumpStatus: PumpStatus;
    adapter: AdapterKind;
    port: number | null | undefined;
  }

  const { pumpStatus, adapter, port }: Props = $props();

  const ADAPTER_NAMES: Record<AdapterKind, string> = {
    sim: 'Sim adapter',
    f125: 'F1 25',
    fh6: 'Forza Horizon 6',
  };

  // Defaults match the README's documented Game Setup ports; used as a fallback
  // when settings.udpPort is nullish so the hint never renders "port null".
  const DEFAULT_PORTS: Partial<Record<AdapterKind, number>> = {
    f125: 20777,
    fh6: 5300,
  };

  function f125Hint(p: number): string {
    return `Enable UDP telemetry in F1 25: Game Options - Settings - Telemetry Settings (port ${p}).`;
  }
  function fh6Hint(p: number): string {
    return `Enable Data Out in Forza Horizon 6: Settings - HUD and Gameplay (port ${p}).`;
  }

  const adapterName = $derived(ADAPTER_NAMES[adapter]);
  const effectivePort = $derived(port ?? DEFAULT_PORTS[adapter] ?? 0);
  const runningHint = $derived.by<string | null>(() => {
    switch (adapter) {
      case 'f125':
        return f125Hint(effectivePort);
      case 'fh6':
        return fh6Hint(effectivePort);
      default:
        return null;
    }
  });
</script>

<!-- Live status overlay, not a dialog: no focus trap, no dismiss; auto-vanishes when telemetry arrives. -->
<div class="scrim" aria-hidden="true"></div>
<div class="empty-state" role="status" aria-live="polite">
  <div class="card">
    {#if pumpStatus.kind === 'stopped'}
      <p class="line">Telemetry stopped.</p>
    {:else if pumpStatus.kind === 'starting'}
      <span class="dot pulse" aria-hidden="true"></span>
      <p class="line">Starting {ADAPTER_NAMES[pumpStatus.adapter]}...</p>
    {:else if pumpStatus.kind === 'running'}
      <span class="dot pulse" aria-hidden="true"></span>
      <p class="line">Waiting for telemetry from {ADAPTER_NAMES[pumpStatus.adapter]}...</p>
      {#if runningHint}
        <p class="hint">{runningHint}</p>
      {/if}
    {:else}
      <p class="line error">Telemetry error: {pumpStatus.message}</p>
      <p class="hint">Open settings to switch adapters or change the port, then Save to retry.</p>
      <p class="hint dim">Last selected adapter: {adapterName}.</p>
    {/if}
  </div>
</div>

<style>
  .scrim {
    position: absolute;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    backdrop-filter: blur(4px);
    z-index: 1;
  }
  .empty-state {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
    z-index: 2;
    pointer-events: none;
  }
  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-6) var(--space-8);
    text-align: center;
    pointer-events: auto;
  }

  .line {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-base);
    letter-spacing: 0.04em;
    color: var(--text-dim);
  }
  .line.error {
    color: var(--bad);
  }

  .hint {
    margin: 0;
    max-width: 52ch;
    font-size: var(--text-sm);
    color: var(--text-mute);
    line-height: 1.5;
  }
  .hint.dim {
    opacity: 0.7;
  }

  .dot {
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 12px var(--accent-glow);
  }
  .dot.pulse {
    animation: pulse 1.4s ease-in-out infinite;
  }

  @keyframes pulse {
    0%, 100% { opacity: 1; transform: scale(1); }
    50% { opacity: 0.35; transform: scale(0.7); }
  }

  @media (prefers-reduced-motion: reduce) {
    .dot.pulse {
      animation: none;
    }
  }
</style>
