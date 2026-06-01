<script lang="ts">
  import { TelemetryConnection } from './lib/connection.svelte';
  import { SettingsStore } from './lib/settings.svelte';
  import { Smoothed, clamp01 } from './lib/animation.svelte';
  import ConnectionStatus from './lib/components/ConnectionStatus.svelte';
  import TelemetryDashboard from './lib/components/TelemetryDashboard.svelte';
  import SettingsPanel from './lib/components/SettingsPanel.svelte';
  import EmptyState from './lib/components/EmptyState.svelte';
  import { shiftUrgency, urgencyTint } from './lib/shift';
  import { dashboardLayout } from './lib/widgets/layout-store.svelte';
  import {
    centerOverlayHorizontally,
    hideOverlay,
    listenOverlayDismiss,
    listenOverlayPosition,
    registerOverlayHotkey,
    setOverlayConfigureMode,
    showOverlay,
    unregisterOverlayHotkey,
  } from './lib/overlay-control';

  const conn = new TelemetryConnection();
  const settingsStore = new SettingsStore();

  let configureOverlay = $state(false);

  // Load persisted settings and, once they land, restore the overlay if the
  // user had it enabled. Sequencing matters: settings.svelte.ts seeds
  // DEFAULT_SETTINGS with overlayEnabled=false, so a naive effect would
  // observe the default first and never re-fire after load() resolves.
  $effect(() => {
    void (async () => {
      await settingsStore.load();
      if (settingsStore.settings.overlayEnabled) {
        void showOverlay(settingsStore.settings.overlayPosition);
      }
    })();
  });

  // Persist live geometry edits driven by the overlay (drag/resize in
  // configure mode). The store.save round-trip is invoke-backed, so we
  // debounce by writing only the most recent payload per animation frame.
  let pendingPositionWrite: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    let cleanup: (() => void) | null = null;
    void listenOverlayPosition((position) => {
      if (pendingPositionWrite) clearTimeout(pendingPositionWrite);
      pendingPositionWrite = setTimeout(() => {
        void settingsStore.save({
          ...settingsStore.settings,
          overlayPosition: position,
        });
      }, 250);
    }).then((handle) => {
      cleanup = () => handle.dispose();
    });
    return () => {
      if (pendingPositionWrite) clearTimeout(pendingPositionWrite);
      cleanup?.();
    };
  });

  // Global hotkey: Ctrl+Shift+O toggles overlay visibility. Captured at the OS
  // level so it fires while F1 25 has focus.
  $effect(() => {
    void registerOverlayHotkey(() => {
      const next = !settingsStore.settings.overlayEnabled;
      void settingsStore.save({ ...settingsStore.settings, overlayEnabled: next });
      if (next) {
        void showOverlay(settingsStore.settings.overlayPosition);
      } else {
        configureOverlay = false;
        void setOverlayConfigureMode(false);
        void hideOverlay();
      }
    });
    return () => {
      void unregisterOverlayHotkey();
    };
  });

  // The overlay's OS close button: the overlay webview vetoes the close,
  // hides itself, and emits a dismiss event so settings IO stays in the main
  // webview (which owns SettingsStore). Mirrors the hotkey-off and
  // settings-toggle-off paths so all three dismiss routes converge on the
  // same persisted state.
  $effect(() => {
    let cleanup: (() => void) | null = null;
    void listenOverlayDismiss(() => {
      void settingsStore.save({ ...settingsStore.settings, overlayEnabled: false });
      configureOverlay = false;
      void setOverlayConfigureMode(false);
    }).then((handle) => {
      cleanup = () => handle.dispose();
    });
    return () => {
      cleanup?.();
    };
  });

  // Background hue shifts with speed: a cool cyan at rest, deep amber at speed.
  const speedSmoothed = new Smoothed(0, 400);
  $effect(() => {
    speedSmoothed.target(conn.latest?.speedMps ?? 0);
  });

  $effect(() => {
    return () => {
      conn.dispose();
      settingsStore.dispose();
      speedSmoothed.dispose();
    };
  });

  // 0 m/s -> hue 200 (cyan), 90 m/s -> hue 20 (amber)
  const hue = $derived(200 - clamp01(speedSmoothed.value / 90) * 180);

  // Ambient shift-urgency tint. Set on <svelte:body> so the variable cascades
  // to both the fixed-position .backdrop and the .topbar (scoped CSS limits
  // selector matching, not custom-property inheritance).
  const shiftTint = $derived(
    urgencyTint(
      shiftUrgency(conn.latest?.rpm, conn.latest?.maxRpm, conn.latest?.gear, conn.latest?.throttle)
    )
  );

  let settingsOpen = $state(false);

  // Persist on edit-mode EXIT only. Per-drag saves would spam disk and the
  // backend serializer (~10 KB write each); waiting for the user to exit edit
  // mode batches a session's worth of changes into one write. A crash mid-edit
  // loses unsaved layout work - accepted pre-1.0 per the RD3 brief.
  let prevEditMode = $state(false);
  $effect(() => {
    const cur = dashboardLayout.editMode;
    if (prevEditMode && !cur) {
      void dashboardLayout.save();
    }
    prevEditMode = cur;
  });
</script>

<svelte:body style:--shift-urgency-tint={shiftTint} />

<div
  class="backdrop"
  style:--bg-hue="{hue.toFixed(1)}"
></div>

<header class="topbar">
  <div class="brand">
    <span class="brand-mark mono">UT</span>
    <span class="brand-name">Ultimate Telemetry</span>
  </div>
  <div class="meta">
    {#if conn.latest}
      <span class="src mono">{conn.latest.source}</span>
    {/if}
    <ConnectionStatus pumpStatus={conn.pumpStatus} latest={conn.latest} />
    <button
      type="button"
      class="topbar-icon"
      aria-label={dashboardLayout.editMode ? 'Exit layout edit mode' : 'Edit dashboard layout'}
      aria-pressed={dashboardLayout.editMode}
      onclick={() => (dashboardLayout.editMode = !dashboardLayout.editMode)}
    >
      <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
        <path
          fill="currentColor"
          d="M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25Zm17.71-10.04a1 1 0 0 0 0-1.41l-2.51-2.51a1 1 0 0 0-1.41 0l-1.83 1.83 3.75 3.75 2-1.66Z"
        />
      </svg>
    </button>
    <button
      type="button"
      class="topbar-icon"
      aria-label="Open settings"
      onclick={() => (settingsOpen = true)}
    >
      <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true" focusable="false">
        <path
          fill="currentColor"
          d="M19.14 12.94a7.49 7.49 0 0 0 .05-.94 7.49 7.49 0 0 0-.05-.94l2.03-1.58a.5.5 0 0 0 .12-.64l-1.92-3.32a.5.5 0 0 0-.6-.22l-2.39.96a7.03 7.03 0 0 0-1.62-.94l-.36-2.54a.5.5 0 0 0-.5-.42h-3.84a.5.5 0 0 0-.5.42l-.36 2.54c-.59.24-1.13.56-1.62.94l-2.39-.96a.5.5 0 0 0-.6.22L2.71 8.84a.5.5 0 0 0 .12.64l2.03 1.58c-.03.31-.05.62-.05.94 0 .32.02.63.05.94l-2.03 1.58a.5.5 0 0 0-.12.64l1.92 3.32c.14.24.43.34.6.22l2.39-.96c.49.38 1.03.7 1.62.94l.36 2.54c.05.24.26.42.5.42h3.84c.24 0 .45-.18.5-.42l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.17.12.46.02.6-.22l1.92-3.32a.5.5 0 0 0-.12-.64l-2.03-1.58ZM12 15.5A3.5 3.5 0 1 1 12 8.5a3.5 3.5 0 0 1 0 7Z"
        />
      </svg>
    </button>
  </div>
</header>

<main class="dashboard-wrap">
  <TelemetryDashboard frame={conn.latest} />
  {#if conn.latest === null}
    <EmptyState
      pumpStatus={conn.pumpStatus}
      adapter={settingsStore.settings.adapter}
      port={settingsStore.settings.udpPort}
    />
  {/if}
</main>

<SettingsPanel
  store={settingsStore}
  open={settingsOpen}
  onClose={() => (settingsOpen = false)}
  configureOverlay={configureOverlay}
  onToggleOverlay={(enabled) => {
    void settingsStore.save({ ...settingsStore.settings, overlayEnabled: enabled });
    if (enabled) {
      void showOverlay(settingsStore.settings.overlayPosition);
    } else {
      configureOverlay = false;
      void setOverlayConfigureMode(false);
      void hideOverlay();
    }
  }}
  onToggleConfigure={(enabled) => {
    configureOverlay = enabled;
    void setOverlayConfigureMode(enabled);
  }}
  onCenterOverlay={() => void centerOverlayHorizontally()}
/>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: -1;
    background:
      radial-gradient(ellipse 80% 50% at 50% 0%, hsl(var(--bg-hue, 200), 60%, 12%) 0%, transparent 70%),
      radial-gradient(ellipse 60% 40% at 80% 100%, hsl(calc(var(--bg-hue, 200) - 30), 50%, 8%) 0%, transparent 60%),
      var(--bg-0);
    transition: background 1.2s var(--ease-out);
  }
  /* Urgency tint as a separate layer so it snaps in (240ms) without inheriting
     the backdrop gradient's slow speed-hue ease (1.2s). */
  .backdrop::before {
    content: '';
    position: absolute;
    inset: 0;
    background-color: var(--shift-urgency-tint, transparent);
    transition: background-color var(--dur-med, 240ms) var(--ease-out);
    pointer-events: none;
  }

  .topbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 1rem 2rem;
    border-bottom: 1px solid var(--border);
    backdrop-filter: blur(8px);
    background-color: var(--shift-urgency-tint, transparent);
    transition: background-color var(--dur-med, 240ms) var(--ease-out);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 0.7rem;
  }
  .brand-mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2rem;
    height: 2rem;
    border-radius: 6px;
    background: var(--accent);
    color: var(--bg-0);
    font-weight: 700;
    font-size: 0.85rem;
    letter-spacing: 0.05em;
  }
  .brand-name {
    font-family: var(--font-display);
    font-size: 0.78rem;
    letter-spacing: 0.32em;
    text-transform: uppercase;
    color: var(--fg-1);
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 1rem;
  }
  .src {
    font-size: 0.7rem;
    letter-spacing: 0.16em;
    text-transform: uppercase;
    color: var(--fg-2);
  }

  .topbar-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2rem;
    height: 2rem;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: transparent;
    color: var(--text-dim);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out),
                color var(--dur-fast) var(--ease-out);
  }
  .topbar-icon:hover {
    background: var(--surface);
    color: var(--accent);
  }
  .topbar-icon[aria-pressed='true'] {
    background: var(--surface);
    color: var(--accent);
    border-color: var(--accent);
  }
  .topbar-icon:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  main {
    flex: 1;
    overflow: auto;
  }
  .dashboard-wrap {
    position: relative;
  }
</style>
