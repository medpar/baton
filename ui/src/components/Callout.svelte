<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    tone = "info",
    title,
    children,
    actions,
  }: { tone?: "info" | "warn" | "error" | "success"; title?: string; children?: Snippet; actions?: Snippet } = $props();

  const icon = $derived(tone === "info" ? "info" : tone === "success" ? "check" : "alert");
</script>

<div class={`callout ${tone}`} role={tone === "error" ? "alert" : "note"}>
  <span class="ic"><Icon name={icon} size={16} /></span>
  <div class="body">
    {#if title}<div class="title">{title}</div>{/if}
    {#if children}<div class="text">{@render children()}</div>{/if}
  </div>
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
</div>

<style>
  .callout {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--text);
  }
  .callout + :global(.callout) {
    margin-top: 8px;
  }
  .ic {
    margin-top: 1px;
    color: var(--accent);
  }
  .warn {
    background: var(--amber-soft);
  }
  .warn .ic {
    color: var(--amber);
  }
  .error {
    background: var(--red-soft);
  }
  .error .ic {
    color: var(--red);
  }
  .success {
    background: var(--green-soft);
  }
  .success .ic {
    color: var(--green);
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 600;
  }
  .text {
    font-size: 12px;
    color: var(--text-2);
    line-height: 1.45;
  }
  .title + .text {
    margin-top: 2px;
  }
  .actions {
    display: flex;
    gap: 6px;
    align-self: center;
    flex: none;
  }
</style>
