<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { PhysicalPosition, PhysicalSize } from '@tauri-apps/api/dpi';
  import { listen, emit, type UnlistenFn } from '@tauri-apps/api/event';
  import { TelemetryConnection } from './lib/connection.svelte';
  import ShiftOverlayContent from './lib/components/ShiftOverlayContent.svelte';

  const POSITION_CHANGED_EVENT = 'overlay:position-changed';
  const CONFIGURE_MODE_EVENT = 'overlay:configure-mode';
  const DISMISS_EVENT = 'overlay:dismiss-requested';

  interface ConfigureModePayload {
    enabled: boolean;
  }

  interface OverlayGeometry {
    x: number;
    y: number;
    width: number;
    height: number;
  }

  const conn = new TelemetryConnection();
  const win = getCurrentWindow();

  let configureMode = $state(false);

  // Race mode (default) hides the dashed outline and forwards mouse input to
  // whatever sits beneath the overlay (the game). Configure mode reverses both.
  $effect(() => {
    const ignore = !configureMode;
    void win.setIgnoreCursorEvents(ignore).catch((err) => {
      console.error('setIgnoreCursorEvents failed', err);
    });
  });

  let cleanups: UnlistenFn[] = [];

  $effect(() => {
    let cancelled = false;

    async function attach(): Promise<void> {
      const off1 = await listen<ConfigureModePayload>(CONFIGURE_MODE_EVENT, (event) => {
        const next = event.payload?.enabled === true;
        configureMode = next;
      });

      // Geometry is reported on every move/resize while configure mode is on.
      // Race mode cannot move the window (it's click-through), so we don't
      // need to gate these listeners on configureMode.
      const off2 = await win.onMoved(({ payload }) => {
        void emitGeometryFromPhysical(payload.x, payload.y, undefined, undefined);
      });
      const off3 = await win.onResized(({ payload }) => {
        void emitGeometryFromPhysical(undefined, undefined, payload.width, payload.height);
      });

      // User clicking the OS close affordance must not kill the app, and must
      // persist `overlayEnabled=false` so the next launch does not re-show the
      // window the user just dismissed. We veto the close, hide, and delegate
      // the settings write to the main webview (which owns the SettingsStore).
      // Note: the app-shutdown path is handled in Rust by `destroy()`-ing this
      // window from the main window's CloseRequested handler, which bypasses
      // this listener entirely - so reaching here means a user dismiss.
      const off4 = await win.onCloseRequested((event) => {
        event.preventDefault();
        void win.hide();
        void emit(DISMISS_EVENT).catch((err) => {
          console.error('emit overlay dismiss failed', err);
        });
      });

      if (cancelled) {
        off1();
        off2();
        off3();
        off4();
        return;
      }
      cleanups.push(off1, off2, off3, off4);
    }

    void attach();

    return () => {
      cancelled = true;
      for (const off of cleanups) off();
      cleanups = [];
      conn.dispose();
    };
  });

  // Persisted overlay geometry must be in LOGICAL pixels (DIPs): the Rust
  // `OverlayPosition` invariant (settings.rs) is "values are logical pixels at
  // the OS-reported scale factor", and the restore path in overlay-control.ts
  // wraps them in `LogicalPosition`/`LogicalSize`. Tauri's window APIs report
  // physical pixels (PhysicalPosition / PhysicalSize from outerPosition,
  // outerSize, onMoved, onResized), so the conversion happens here at the
  // emit boundary. Without this, a 1.5x display turned drag-to-(200,80) into
  // saved (300,120), then re-restored to physical (450,180) the next launch.
  // The scale factor can change mid-session when the window is dragged onto a
  // monitor with different DPI; re-reading it per emit costs a single async
  // call and the emit is already debounced on the main side (250ms).
  async function emitGeometryFromPhysical(
    px?: number,
    py?: number,
    pw?: number,
    ph?: number,
  ): Promise<void> {
    try {
      const sf = await win.scaleFactor();
      const physPos = px === undefined || py === undefined
        ? await win.outerPosition()
        : new PhysicalPosition(px, py);
      const physSize = pw === undefined || ph === undefined
        ? await win.outerSize()
        : new PhysicalSize(pw, ph);
      const logPos = physPos.toLogical(sf);
      const logSize = physSize.toLogical(sf);
      const payload: OverlayGeometry = {
        x: Math.round(logPos.x),
        y: Math.round(logPos.y),
        width: Math.round(logSize.width),
        height: Math.round(logSize.height),
      };
      // Module-level `emit` broadcasts to every webview; `win.emit` in Tauri v2
      // is target-scoped to the emitting webview, so the main window never sees
      // it and persisted geometry stops updating on drag.
      await emit(POSITION_CHANGED_EVENT, payload);
    } catch (err) {
      console.error('emit overlay geometry failed', err);
    }
  }

  function onRootMouseDown(event: MouseEvent): void {
    if (!configureMode) return;
    // Left button only - right-click is reserved for a future context menu
    // and middle-click should not start a drag on any platform.
    if (event.button !== 0) return;
    void win.startDragging().catch((err) => {
      console.error('startDragging failed', err);
    });
  }

  const rpm = $derived(conn.latest?.rpm);
  const maxRpm = $derived(conn.latest?.maxRpm ?? 8000);
  const gear = $derived(conn.latest?.gear);
  const revLightsPercent = $derived(conn.latest?.revLightsPercent);
  const revLightsBitValue = $derived(conn.latest?.revLightsBitValue);
  const suggestedGear = $derived(conn.latest?.suggestedGear);
</script>

<svelte:head>
  <style>
    html,
    body {
      background: transparent !important;
    }
    #app {
      background: transparent !important;
    }
  </style>
</svelte:head>

<div
  class="overlay-root"
  class:configure={configureMode}
  onmousedown={onRootMouseDown}
  role="presentation"
>
  <ShiftOverlayContent {rpm} {maxRpm} {gear} {revLightsPercent} {revLightsBitValue} {suggestedGear} />
</div>

<style>
  .overlay-root {
    position: fixed;
    inset: 0;
    background: transparent;
    /* Keep the chrome quiet in race mode; a 1px border would otherwise read
       as a UI element layered on top of the game. */
    border: 1px solid transparent;
    box-sizing: border-box;
  }
  .overlay-root.configure {
    border: 1px dashed rgba(255, 255, 255, 0.4);
    cursor: grab;
  }
  .overlay-root.configure:active {
    cursor: grabbing;
  }
</style>
