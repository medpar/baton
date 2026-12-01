<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, subtitle, children, aside }: { title: string; subtitle?: string; children: Snippet; aside?: Snippet } = $props();
</script>

<div class="page">
  <header data-tauri-drag-region>
    <div class="titles" data-tauri-drag-region>
      <h1 data-tauri-drag-region>{title}</h1>
      {#if subtitle}<p data-tauri-drag-region>{subtitle}</p>{/if}
    </div>
    {#if aside}<div class="aside">{@render aside()}</div>{/if}
  </header>
  <div class="body">{@render children()}</div>
</div>

<style>
  .page {
    max-width: 720px;
    margin: 0 auto;
    padding: 28px 28px 40px;
  }
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 20px;
  }
  .titles {
    min-width: 0;
  }
  h1 {
    font-family: var(--font-display);
    font-size: 22px;
    line-height: 28px;
    font-weight: 650;
    letter-spacing: -0.01em;
  }
  p {
    margin-top: 4px;
    color: var(--text-2);
    font-size: 13px;
    line-height: 1.45;
  }
  .aside {
    flex: none;
    display: flex;
    gap: 8px;
  }
</style>
