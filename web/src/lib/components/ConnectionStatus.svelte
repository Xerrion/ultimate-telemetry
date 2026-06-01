<script lang="ts">
  import type { PumpStatus } from '../settings.svelte';
  import type { TelemetryFrame } from '../telemetry';

  interface Props {
    pumpStatus: PumpStatus;
    latest: TelemetryFrame | null;
  }

  const { pumpStatus, latest }: Props = $props();

  type Tone = 'good' | 'warn' | 'neutral' | 'bad';

  // Derive display from the data-flow signals, not the transport-level `status`:
  // a running pump with no frames yet should not read as "Live".
  const display = $derived.by<{ label: string; tone: Tone }>(() => {
    switch (pumpStatus.kind) {
      case 'error':
        return { label: 'Error', tone: 'bad' };
      case 'stopped':
        return { label: 'Stopped', tone: 'neutral' };
      case 'starting':
        return { label: 'Connecting', tone: 'warn' };
      case 'running':
        return latest === null
          ? { label: 'Waiting', tone: 'warn' }
          : { label: 'Live', tone: 'good' };
    }
  });
</script>

<span class="pill" data-tone={display.tone} role="status" aria-live="polite">
  <span class="dot" aria-hidden="true"></span>
  <span class="label">{display.label}</span>
</span>

<style>
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 0.55rem;
    padding: 0.35rem 0.85rem 0.35rem 0.7rem;
    border-radius: 999px;
    font-family: var(--font-display);
    font-size: 0.72rem;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    background: var(--bg-2);
    color: var(--fg-1);
    border: 1px solid var(--border);
    transition: background-color var(--dur-med) var(--ease-out),
                color var(--dur-med) var(--ease-out),
                border-color var(--dur-med) var(--ease-out);
  }

  .dot {
    width: 0.5rem;
    height: 0.5rem;
    border-radius: 50%;
    background: var(--fg-2);
    box-shadow: 0 0 0 0 rgba(255, 255, 255, 0);
    transition: background-color var(--dur-med) var(--ease-out);
  }

  .pill[data-tone="good"] {
    background: rgba(74, 222, 128, 0.08);
    border-color: rgba(74, 222, 128, 0.3);
    color: var(--good);
  }
  .pill[data-tone="good"] .dot {
    background: var(--good);
    box-shadow: 0 0 8px rgba(74, 222, 128, 0.7);
  }

  .pill[data-tone="warn"] {
    background: rgba(245, 185, 66, 0.08);
    border-color: rgba(245, 185, 66, 0.3);
    color: var(--warn);
  }
  .pill[data-tone="warn"] .dot {
    background: var(--warn);
    animation: pulse 1.1s ease-in-out infinite;
  }

  .pill[data-tone="neutral"] {
    background: rgba(166, 173, 182, 0.06);
    border-color: rgba(166, 173, 182, 0.2);
    color: var(--fg-1);
  }
  .pill[data-tone="neutral"] .dot {
    background: var(--fg-1);
  }

  .pill[data-tone="bad"] {
    background: rgba(239, 68, 68, 0.08);
    border-color: rgba(239, 68, 68, 0.35);
    color: var(--bad);
  }
  .pill[data-tone="bad"] .dot {
    background: var(--bad);
    box-shadow: 0 0 8px rgba(239, 68, 68, 0.6);
  }

  @keyframes pulse {
    0%, 100% { opacity: 1; transform: scale(1); }
    50% { opacity: 0.45; transform: scale(0.78); }
  }
</style>
