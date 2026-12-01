<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    title,
    note,
    actions,
    children,
  }: { title?: string; note?: string; actions?: Snippet; children: Snippet } = $props();
</script>

<section class="group">
  {#if title || actions}
    <header>
      {#if title}<h2>{title}</h2>{/if}
      {#if actions}<div class="actions">{@render actions()}</div>{/if}
    </header>
  {/if}
  <div class="card">{@render children()}</div>
  {#if note}<p class="note">{note}</p>{/if}
</section>

<style>
  .group + :global(.group) {
    margin-top: 24px;
  }
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 12px;
    min-height: 20px;
    margin: 0 4px 8px;
  }
  h2 {
    font-size: 13px;
    font-weight: 600;
    color: var(--text);
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .card {
    background: var(--card);
    border: 1px solid var(--card-border);
    border-radius: var(--r-card);
    box-shadow: var(--shadow-card);
    overflow: hidden;
  }
  .note {
    margin: 8px 4px 0;
    font-size: 12px;
    color: var(--text-3);
    line-height: 1.45;
  }
</style>
