<script lang="ts">
  import { WIDGETS } from '../registry';
  import { dashboardLayout } from '../layout-store.svelte';
  import { firstFit } from './bento-geometry';
  import { dragState } from './drag-state.svelte';
  import { WIDGET_TYPE_DRAG_TYPE } from '../drag-types';

  // Alphabetical by displayName so palette order is independent of the
  // registry's append-order (which is build-order, not user-meaningful).
  const sorted = [...WIDGETS].sort((a, b) =>
    a.displayName.localeCompare(b.displayName),
  );

  function onDragStart(event: DragEvent, type: string) {
    if (event.dataTransfer === null) return;
    event.dataTransfer.setData(WIDGET_TYPE_DRAG_TYPE, type);
    event.dataTransfer.effectAllowed = 'copy';
    dragState.startPalette(type);
  }

  function onDragEnd() {
    dragState.end();
  }

  function onClickAdd(type: string) {
    const def = WIDGETS.find((w) => w.id === type);
    if (def === undefined) return;
    const { col, row } = firstFit(
      def.defaultColSpan,
      def.defaultRowSpan,
      dashboardLayout.layout.cells,
    );
    dashboardLayout.addCell(type, col, row);
  }

  function onReset() {
    dashboardLayout.reset();
  }
</script>

<aside class="palette" aria-label="Widget palette">
  <header class="palette-head">
    <span class="title">Widgets</span>
    <button type="button" class="reset" onclick={onReset}>Reset</button>
  </header>
  <ul class="chips">
    {#each sorted as def (def.id)}
      <li>
        <button
          type="button"
          class="chip"
          draggable="true"
          ondragstart={(e) => onDragStart(e, def.id)}
          ondragend={onDragEnd}
          onclick={() => onClickAdd(def.id)}
          title={def.description}
        >
          {def.displayName}
        </button>
      </li>
    {/each}
  </ul>
</aside>

<style>
  .palette {
    position: sticky;
    top: var(--space-4);
    flex: 0 0 220px;
    align-self: flex-start;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    margin: var(--space-4) 0 var(--space-4) var(--space-4);
    background-color: var(--surface-elev);
    border: 1px solid var(--border);
    border-radius: var(--card-radius);
  }
  .palette-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .title {
    font-family: var(--font-display);
    font-size: var(--text-caption);
    letter-spacing: var(--tracking-caption);
    text-transform: uppercase;
    color: var(--text-dim);
  }
  .reset {
    font-size: var(--text-caption);
    color: var(--text-dim);
    background: transparent;
    border: 1px solid var(--border);
    border-radius: var(--card-radius);
    padding: var(--space-1) var(--space-2);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }
  .reset:hover {
    color: var(--accent);
    border-color: var(--accent);
  }
  .chips {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .chip {
    display: block;
    width: 100%;
    text-align: left;
    padding: var(--space-2) var(--space-3);
    font-family: var(--font-display);
    font-size: var(--text-xs);
    color: var(--text);
    background-color: transparent;
    border: 1px solid var(--border);
    border-radius: var(--card-radius);
    cursor: grab;
    transition:
      color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }
  .chip:hover {
    color: var(--accent);
    border-color: var(--accent);
  }
  .chip:active {
    cursor: grabbing;
  }
</style>
