<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, scale } from "svelte/transition";

  let {
    open,
    title,
    onclose,
    children,
    footer,
    width = 400,
    dismissable = true,
  }: {
    open: boolean;
    title: string;
    onclose?: () => void;
    children: Snippet;
    footer?: Snippet;
    width?: number;
    dismissable?: boolean;
  } = $props();

  let panel: HTMLDivElement | undefined = $state();
  const id = `modal-${Math.random().toString(36).slice(2, 8)}`;

  $effect(() => {
    if (open && panel) {
      const el = panel.querySelector<HTMLElement>("[data-autofocus]") ?? panel.querySelector<HTMLElement>("button, input, select");
      el?.focus();
    }
  });

  function windowKey(e: KeyboardEvent) {
    if (open && e.key === "Escape" && dismissable) {
      e.stopPropagation();
      onclose?.();
    }
  }

  function keydown(e: KeyboardEvent) {
    if (e.key !== "Tab" || !panel) return;
    const items = [...panel.querySelectorAll<HTMLElement>("button:not(:disabled), input:not(:disabled), select:not(:disabled), [tabindex]:not([tabindex='-1'])")];
    if (items.length === 0) return;
    const first = items[0];
    const last = items[items.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }
</script>

<svelte:window onkeydown={windowKey} />

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" transition:fade={{ duration: 140 }} onclick={() => dismissable && onclose?.()}>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      bind:this={panel}
      class="panel"
      role="dialog"
      aria-modal="true"
      aria-labelledby={id}
      tabindex="-1"
      style:width={`${width}px`}
      transition:scale={{ duration: 160, start: 0.96 }}
      onclick={(e) => e.stopPropagation()}
      onkeydown={keydown}
    >
      <h2 {id}>{title}</h2>
      <div class="content">{@render children()}</div>
      {#if footer}<footer>{@render footer()}</footer>{/if}
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    place-items: center;
    padding: 24px;
    background: rgb(0 0 0 / 0.28);
  }
  .panel {
    max-width: 100%;
    max-height: 100%;
    overflow: auto;
    padding: 20px;
    border-radius: 14px;
    background: var(--card);
    border: 1px solid var(--card-border);
    box-shadow: var(--shadow-pop);
  }
  h2 {
    font-family: var(--font-display);
    font-size: 15px;
    font-weight: 600;
  }
  .content {
    margin-top: 8px;
    color: var(--text-2);
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
