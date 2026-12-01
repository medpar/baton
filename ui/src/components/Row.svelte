<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    label,
    description,
    detail,
    children,
    stacked = false,
    disabled = false,
  }: {
    label: string;
    description?: string;
    /** Rich description (rendered after the plain one). */
    detail?: Snippet;
    children?: Snippet;
    /** Put the control under the text (wide controls). */
    stacked?: boolean;
    disabled?: boolean;
  } = $props();
</script>

<div class="row" class:stacked class:disabled>
  <div class="text">
    <div class="label">{label}</div>
    {#if description}<div class="desc">{description}</div>{/if}
    {#if detail}<div class="desc">{@render detail()}</div>{/if}
  </div>
  {#if children}
    <div class="control">{@render children()}</div>
  {/if}
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 48px;
    padding: 10px 16px;
  }
  .row + :global(.row),
  :global(.sep) + .row {
    border-top: 1px solid var(--hairline);
  }
  .row.stacked {
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
  }
  .row.disabled .text {
    opacity: 0.5;
  }
  .text {
    flex: 1 1 auto;
    min-width: 0;
  }
  .label {
    font-weight: 500;
    color: var(--text);
  }
  .desc {
    margin-top: 2px;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-2);
  }
  .control {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 60%;
  }
  .stacked .control {
    max-width: none;
  }
</style>
