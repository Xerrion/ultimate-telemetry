import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  LogicalPosition,
  LogicalSize,
  monitorFromPoint,
  primaryMonitor,
} from '@tauri-apps/api/window';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { register, unregister, isRegistered } from '@tauri-apps/plugin-global-shortcut';
import type { OverlayPosition } from './settings.svelte';

export const OVERLAY_WINDOW_LABEL = 'overlay';
export const OVERLAY_TOGGLE_HOTKEY = 'CommandOrControl+Shift+O';
export const OVERLAY_POSITION_EVENT = 'overlay:position-changed';
export const OVERLAY_CONFIGURE_EVENT = 'overlay:configure-mode';
export const OVERLAY_DISMISS_EVENT = 'overlay:dismiss-requested';

async function overlayWindow(): Promise<WebviewWindow | null> {
  try {
    return await WebviewWindow.getByLabel(OVERLAY_WINDOW_LABEL);
  } catch {
    return null;
  }
}

/// Apply persisted geometry then show. Order matters: setting position on a
/// visible window causes a one-frame flash at the previous coordinates,
/// which on top-most transparent windows reads as a flicker over the game.
export async function showOverlay(position: OverlayPosition): Promise<void> {
  const win = await overlayWindow();
  if (!win) return;
  await win.setPosition(new LogicalPosition(position.x, position.y));
  await win.setSize(new LogicalSize(position.width, position.height));
  await win.show();
}

export async function hideOverlay(): Promise<void> {
  const win = await overlayWindow();
  if (!win) return;
  await win.hide();
}

export async function setOverlayConfigureMode(enabled: boolean): Promise<void> {
  await emit(OVERLAY_CONFIGURE_EVENT, { enabled });
}

/// Re-center the overlay on the X axis of whichever monitor it currently sits
/// on (NOT the primary monitor - on multi-monitor rigs the overlay often lives
/// on the game's display, not the desktop's). Vertical position is preserved.
/// We resolve the monitor via `monitorFromPoint` on the overlay's physical
/// center because the standalone `currentMonitor()` follows the focused window,
/// and the overlay is click-through (never focused). Tauri reports window and
/// monitor geometry in PHYSICAL pixels; persisted geometry is LOGICAL, so the
/// new X is computed in logical space and applied via `LogicalPosition`.
export async function centerOverlayHorizontally(): Promise<void> {
  const win = await overlayWindow();
  if (!win) {
    console.error('centerOverlayHorizontally: overlay window not found');
    return;
  }
  const visible = await win.isVisible().catch(() => false);
  if (!visible) {
    console.error('centerOverlayHorizontally: overlay window not visible');
    return;
  }
  const physPos = await win.outerPosition();
  const physSize = await win.outerSize();
  const centerX = physPos.x + Math.floor(physSize.width / 2);
  const centerY = physPos.y + Math.floor(physSize.height / 2);
  const monitor =
    (await monitorFromPoint(centerX, centerY)) ?? (await primaryMonitor());
  if (!monitor) {
    console.error('centerOverlayHorizontally: no monitor reported by OS');
    return;
  }
  const sf = await win.scaleFactor();
  const monPos = monitor.position.toLogical(sf);
  const monSize = monitor.size.toLogical(sf);
  const winSize = physSize.toLogical(sf);
  const winPos = physPos.toLogical(sf);
  const newX = monPos.x + (monSize.width - winSize.width) / 2;
  await win.setPosition(new LogicalPosition(Math.round(newX), Math.round(winPos.y)));
}

export interface OverlayPositionListenerHandle {
  dispose(): void;
}

export async function listenOverlayPosition(
  handler: (position: OverlayPosition) => void,
): Promise<OverlayPositionListenerHandle> {
  const off: UnlistenFn = await listen<OverlayPosition>(OVERLAY_POSITION_EVENT, (event) => {
    const p = event.payload;
    if (
      p &&
      typeof p.x === 'number' &&
      typeof p.y === 'number' &&
      typeof p.width === 'number' &&
      typeof p.height === 'number'
    ) {
      handler(p);
    }
  });
  return { dispose: () => off() };
}

/// Register the toggle hotkey. If a stale registration survived a prior
/// crashed launch, unregister-then-register recovers the slot. We also
/// retry on `register()` failure because Vite HMR re-runs the JS while
/// the OS-level shortcut survives, leaving `isRegistered` returning
/// false even though the slot is still held by the previous webview.
export async function registerOverlayHotkey(handler: () => void): Promise<void> {
  const already = await isRegistered(OVERLAY_TOGGLE_HOTKEY).catch(() => false);
  if (already) {
    await unregister(OVERLAY_TOGGLE_HOTKEY).catch(() => undefined);
  }
  const onPress = (event: { state: string }) => {
    if (event.state === 'Pressed') handler();
  };
  try {
    await register(OVERLAY_TOGGLE_HOTKEY, onPress);
  } catch (err) {
    await unregister(OVERLAY_TOGGLE_HOTKEY).catch(() => undefined);
    try {
      await register(OVERLAY_TOGGLE_HOTKEY, onPress);
    } catch (retryErr) {
      console.error('registerOverlayHotkey failed after retry', retryErr, '(initial:', err, ')');
      throw retryErr;
    }
  }
}

export async function unregisterOverlayHotkey(): Promise<void> {
  await unregister(OVERLAY_TOGGLE_HOTKEY).catch(() => undefined);
}

/// User clicked the overlay's OS close affordance. The overlay webview cannot
/// persist `overlayEnabled=false` itself without duplicating settings IO; it
/// asks the main webview to handle the dismiss through the same code path as
/// the hotkey toggle and the settings-panel checkbox.
export async function listenOverlayDismiss(
  handler: () => void,
): Promise<OverlayPositionListenerHandle> {
  const off: UnlistenFn = await listen(OVERLAY_DISMISS_EVENT, () => handler());
  return { dispose: () => off() };
}
