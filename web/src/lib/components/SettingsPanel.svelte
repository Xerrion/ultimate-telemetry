<script lang="ts">
  import { untrack } from 'svelte';
  import { DEFAULT_SETTINGS, type Settings, type SettingsStore } from '../settings.svelte';

  interface Props {
    store: SettingsStore;
    open: boolean;
    onClose: () => void;
    configureOverlay: boolean;
    onToggleOverlay: (enabled: boolean) => void;
    onToggleConfigure: (enabled: boolean) => void;
    onCenterOverlay: () => void;
  }

  const {
    store,
    open,
    onClose,
    configureOverlay,
    onToggleOverlay,
    onToggleConfigure,
    onCenterOverlay,
  }: Props = $props();

  // Local draft so Cancel discards edits without round-tripping through the store.
  // Seeded by the open-edge $effect below; the placeholder is never user-visible
  // because the modal does not render until `open === true`, at which point the
  // effect has already copied store.settings into draft.
  let draft = $state<Settings>({ ...DEFAULT_SETTINGS });
  let saving = $state(false);

  let panelEl: HTMLDivElement | null = $state(null);
  let adapterSelectEl: HTMLSelectElement | null = $state(null);
  let previousFocus: HTMLElement | null = null;

  $effect(() => {
    if (open) {
      // Untrack so a background settings mutation while the modal is open
      // cannot clobber the user's in-flight edits.
      draft = cloneSettings(untrack(() => store.settings));
      saving = false;
    }
  });

  $effect(() => {
    if (!open) return;
    previousFocus = (document.activeElement as HTMLElement | null) ?? null;
    // Defer until the modal subtree has mounted so bind:this targets exist.
    queueMicrotask(() => adapterSelectEl?.focus());

    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
        return;
      }
      if (e.key === 'Tab') trapTab(e);
    };
    window.addEventListener('keydown', onKey);

    return () => {
      window.removeEventListener('keydown', onKey);
      if (previousFocus && previousFocus.isConnected) {
        previousFocus.focus();
      }
      previousFocus = null;
    };
  });

  const selectedAdapter = $derived(
    store.adapters.find((a) => a.kind === draft.adapter) ?? null,
  );
  const portDisabled = $derived(selectedAdapter?.requiresPort === false);

  async function onSave(): Promise<void> {
    saving = true;
    // Overlay drag emits `overlay:position-changed`, which App.svelte persists
    // via store.save while this panel is open; the overlay toggle is routed
    // through onToggleOverlay and also bypasses draft. Splice the live values
    // back in so the panel's stale snapshot does not revert them on Save.
    await store.save({
      ...draft,
      overlayPosition: store.settings.overlayPosition,
      overlayEnabled: store.settings.overlayEnabled,
    });
    saving = false;
    if (store.lastError === null) onClose();
  }

  function onBackdropClick(e: MouseEvent): void {
    if (e.target === e.currentTarget) onClose();
  }

  function onBackdropKeydown(e: KeyboardEvent): void {
    // Backdrop is click-to-dismiss; keyboard close goes via window Escape.
    // This handler exists only so svelte-check sees a paired key listener.
    if (e.key === 'Enter' && e.target === e.currentTarget) onClose();
  }

  function trapTab(e: KeyboardEvent): void {
    if (!panelEl) return;
    const focusables = Array.from(
      panelEl.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((el) => !el.hasAttribute('disabled') && el.tabIndex !== -1);
    if (focusables.length === 0) return;
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active = document.activeElement as HTMLElement | null;
    if (e.shiftKey && active === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && active === last) {
      e.preventDefault();
      first.focus();
    }
  }

  function cloneSettings(s: Settings): Settings {
    return { ...s };
  }
</script>

{#if open}
  <div
    class="backdrop"
    onclick={onBackdropClick}
    onkeydown={onBackdropKeydown}
    role="presentation"
  >
    <div
      class="panel card"
      bind:this={panelEl}
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-title"
      tabindex="-1"
    >
      <header class="head">
        <h2 id="settings-title" class="title">Settings</h2>
      </header>

      <div class="body">
        <label class="field">
          <span class="caption">Adapter</span>
          <select bind:value={draft.adapter} bind:this={adapterSelectEl}>
            {#each store.adapters as adapter (adapter.kind)}
              <option value={adapter.kind}>{adapter.displayName}</option>
            {/each}
          </select>
        </label>

        <label class="field" class:dim={portDisabled}>
          <span class="caption">UDP Port</span>
          <input
            type="number"
            min="1"
            max="65535"
            bind:value={draft.udpPort}
            disabled={portDisabled}
          />
        </label>

        <label class="field row">
          <input type="checkbox" bind:checked={draft.logPackets} />
          <span>Log raw packets (debug)</span>
        </label>

        <section class="overlay-section">
          <h3 class="subhead">Shift Overlay</h3>
          <label class="field row">
            <input
              type="checkbox"
              checked={store.settings.overlayEnabled}
              onchange={(e) => onToggleOverlay((e.currentTarget as HTMLInputElement).checked)}
            />
            <span>Show overlay</span>
          </label>
          <label class="field row" class:dim={!store.settings.overlayEnabled}>
            <input
              type="checkbox"
              checked={configureOverlay}
              disabled={!store.settings.overlayEnabled}
              onchange={(e) => onToggleConfigure((e.currentTarget as HTMLInputElement).checked)}
            />
            <span>Configure mode (drag to position)</span>
          </label>
          <div class="field row">
            <button
              type="button"
              class="btn ghost"
              disabled={!store.settings.overlayEnabled}
              onclick={onCenterOverlay}
            >
              Center horizontally
            </button>
          </div>
          <p class="hint">Show/hide hotkey: <span class="mono">Ctrl+Shift+O</span></p>
          <p class="hint">Tip: run F1 25 in Borderless Windowed for the overlay to draw over the game.</p>
        </section>

        {#if store.lastError}
          <p class="error" role="alert">{store.lastError}</p>
        {/if}
      </div>

      <footer class="foot">
        <button type="button" class="btn ghost" onclick={onClose} disabled={saving}>
          Cancel
        </button>
        <button type="button" class="btn primary" onclick={onSave} disabled={saving}>
          {saving ? 'Saving…' : 'Save'}
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 1000;
    background: rgba(0, 0, 0, 0.55);
    backdrop-filter: blur(4px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-4);
  }

  .panel {
    width: min(420px, 100%);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    background: var(--surface-elev);
  }

  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
  }
  .title {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-lg);
    letter-spacing: 0.02em;
    color: var(--text);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .field.row {
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-dim);
    font-size: var(--text-sm);
  }
  .field.dim {
    opacity: 0.5;
  }

  .overlay-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
  }
  .subhead {
    margin: 0;
    font-family: var(--font-display);
    font-size: var(--text-sm);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--text-dim);
  }
  .hint {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-mute);
  }
  .mono {
    font-family: var(--font-mono);
    color: var(--text-dim);
  }

  select,
  input[type='number'] {
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: var(--space-2) var(--space-3);
    font-size: var(--text-sm);
  }
  input[type='number']:disabled {
    cursor: not-allowed;
  }

  .error {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    background: rgba(255, 59, 46, 0.08);
    border: 1px solid rgba(255, 59, 46, 0.35);
    border-radius: 6px;
    color: var(--bad);
    font-size: var(--text-sm);
  }

  .foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  .btn {
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    padding: var(--space-2) var(--space-4);
    font-family: var(--font-display);
    font-size: var(--text-sm);
    cursor: pointer;
    transition: background-color var(--dur-fast) var(--ease-out);
  }
  .btn:disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }
  .btn.ghost {
    background: transparent;
    color: var(--text-dim);
  }
  .btn.ghost:hover:not(:disabled) {
    background: var(--surface);
  }
  .btn.primary {
    background: var(--accent);
    color: var(--bg);
    border-color: var(--accent);
    font-weight: 600;
  }
  .btn.primary:hover:not(:disabled) {
    background: var(--accent-dim);
  }
</style>
