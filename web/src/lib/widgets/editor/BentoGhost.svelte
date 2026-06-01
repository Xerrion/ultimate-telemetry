<script lang="ts">
  interface Props {
    col: number;
    row: number;
    colSpan: number;
    rowSpan: number;
    valid: boolean;
  }
  const { col, row, colSpan, rowSpan, valid }: Props = $props();
</script>

<!-- Grid-child overlay using the same placement contract as a real cell, so
     the ghost and the resulting cell occupy pixel-identical space. The
     pointer-events:none floor keeps the ghost from stealing the dragover
     events its own existence depends on. -->
<div
  class="ghost"
  class:valid
  class:invalid={!valid}
  style:grid-column="{col} / span {colSpan}"
  style:grid-row="{row} / span {rowSpan}"
  aria-hidden="true"
></div>

<style>
  .ghost {
    pointer-events: none;
    border-radius: var(--card-radius);
    border: 1.5px dashed;
    z-index: 4;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }
  .ghost.valid {
    border-color: var(--accent);
    background-color: var(--accent-glow-soft);
  }
  /* No `--bad-glow-soft` token exists; derive at the same 0.35 alpha as
     --accent-glow-soft for visual symmetry between valid and invalid states. */
  .ghost.invalid {
    border-color: var(--bad);
    background-color: rgba(255, 59, 46, 0.35);
  }
</style>
