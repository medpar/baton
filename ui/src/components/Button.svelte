<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  let {
    variant = "secondary",
    size = "md",
    icon,
    disabled = false,
    busy = false,
    type = "button",
    title,
    onclick,
    children,
  }: {
    variant?: "primary" | "secondary" | "ghost" | "danger" | "danger-solid";
    size?: "sm" | "md" | "lg";
    icon?: IconName;
    disabled?: boolean;
    busy?: boolean;
    type?: "button" | "submit";
    title?: string;
    onclick?: (e: MouseEvent) => void;
    children?: Snippet;
  } = $props();
</script>

<button {type} class={`btn ${variant} ${size}`} disabled={disabled || busy} aria-busy={busy} {title} {onclick}>
  {#if busy}
    <span class="spinner" aria-hidden="true"></span>
  {:else if icon}
    <Icon name={icon} size={size === "lg" ? 16 : 14} />
  {/if}
  {#if children}<span class="label">{@render children()}</span>{/if}
</button>

<style>
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 28px;
    padding: 0 12px;
    border-radius: var(--r-ctl);
    border: 1px solid var(--control-border);
    background: var(--control);
    color: var(--text);
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
    transition:
      background 120ms var(--ease),
      border-color 120ms var(--ease),
      transform 80ms var(--ease);
  }
  .btn:hover:not(:disabled) {
    background: var(--control-hover);
  }
  .btn:active:not(:disabled) {
    background: var(--control-active);
    transform: translateY(0.5px);
  }
  .btn:disabled {
    opacity: 0.5;
  }
  .sm {
    height: 24px;
    padding: 0 9px;
    font-size: 12px;
    gap: 5px;
  }
  .lg {
    height: 36px;
    padding: 0 16px;
    font-size: 13px;
    border-radius: 9px;
  }
  .primary {
    background: var(--accent);
    border-color: transparent;
    color: var(--text-on-accent);
  }
  .primary:hover:not(:disabled) {
    background: var(--accent-hover);
  }
  .primary:active:not(:disabled) {
    background: var(--accent-hover);
  }
  .ghost {
    background: transparent;
    border-color: transparent;
    color: var(--text-2);
  }
  .ghost:hover:not(:disabled) {
    background: var(--sunken);
    color: var(--text);
  }
  .danger {
    color: var(--red);
  }
  .danger-solid {
    background: var(--red);
    border-color: transparent;
    color: #fff;
  }
  .danger-solid:hover:not(:disabled) {
    background: var(--red);
    filter: brightness(1.06);
  }
  .spinner {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1.6px solid currentColor;
    border-right-color: transparent;
    animation: spin 700ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
