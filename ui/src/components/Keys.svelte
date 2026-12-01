<script lang="ts">
  import { shortcutParts } from "../lib/keys";
  import type { Os } from "../lib/types";

  let { shortcut, os, dim = false }: { shortcut: string; os: Os; dim?: boolean } = $props();
  const parts = $derived(shortcutParts(shortcut, os));
</script>

<span class="keys" class:dim aria-label={shortcut}>
  {#each parts as p, i (i)}<kbd>{p}</kbd>{/each}
</span>

<style>
  .keys {
    display: inline-flex;
    gap: 3px;
  }
  .dim {
    opacity: 0.5;
  }
  kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 22px;
    padding: 0 6px;
    border-radius: 5px;
    background: var(--control);
    border: 1px solid var(--control-border);
    border-bottom-width: 1.5px;
    font-family: var(--font);
    font-size: 12px;
    font-weight: 500;
    color: var(--text);
    line-height: 1;
  }
</style>
