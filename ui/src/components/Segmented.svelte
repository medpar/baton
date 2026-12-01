<script lang="ts" generics="T extends string | number">
  import Icon, { type IconName } from "./Icon.svelte";

  let {
    value,
    options,
    label,
    onchange,
    disabled = false,
  }: {
    value: T;
    options: { value: T; label: string; icon?: IconName }[];
    label: string;
    onchange: (value: T) => void;
    disabled?: boolean;
  } = $props();

  let buttons: HTMLButtonElement[] = $state([]);

  function onkey(e: KeyboardEvent, i: number) {
    const dir = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!dir) return;
    e.preventDefault();
    const j = (i + dir + options.length) % options.length;
    onchange(options[j].value);
    buttons[j]?.focus();
  }
</script>

<div class="seg" role="radiogroup" aria-label={label} class:disabled>
  {#each options as opt, i (opt.value)}
    <button
      bind:this={buttons[i]}
      type="button"
      role="radio"
      aria-checked={opt.value === value}
      tabindex={opt.value === value ? 0 : -1}
      {disabled}
      onclick={() => onchange(opt.value)}
      onkeydown={(e) => onkey(e, i)}
    >
      {#if opt.icon}<Icon name={opt.icon} size={14} />{/if}
      <span>{opt.label}</span>
    </button>
  {/each}
</div>

<style>
  .seg {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: 8px;
    background: var(--sunken);
    border: 1px solid var(--hairline);
  }
  .seg.disabled {
    opacity: 0.5;
  }
  button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 24px;
    padding: 0 12px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-2);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    transition:
      background 140ms var(--ease),
      color 140ms var(--ease);
  }
  button:hover:not(:disabled) {
    color: var(--text);
  }
  button[aria-checked="true"] {
    background: var(--control);
    color: var(--text);
    box-shadow:
      0 0.5px 1px rgb(0 0 0 / 0.12),
      0 0 0 0.5px rgb(0 0 0 / 0.04);
  }
</style>
