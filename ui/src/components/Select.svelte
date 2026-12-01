<script lang="ts" generics="T">
  let {
    value,
    options,
    label,
    onchange,
    disabled = false,
    width,
  }: {
    value: T;
    options: { value: T; label: string; disabled?: boolean }[];
    label: string;
    onchange: (value: T) => void;
    disabled?: boolean;
    width?: number;
  } = $props();

  const index = $derived(options.findIndex((o) => o.value === value));

  function change(e: Event) {
    const i = Number((e.currentTarget as HTMLSelectElement).value);
    const opt = options[i];
    if (opt) onchange(opt.value);
  }
</script>

<span class="wrap" style:width={width ? `${width}px` : undefined}>
  <select aria-label={label} value={String(index)} {disabled} onchange={change}>
    {#if index < 0}<option value="-1" disabled>—</option>{/if}
    {#each options as opt, i (i)}
      <option value={String(i)} disabled={opt.disabled}>{opt.label}</option>
    {/each}
  </select>
  <svg class="chev" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
    <path d="M2.5 3.8 5 6.3l2.5-2.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
</span>

<style>
  .wrap {
    position: relative;
    display: inline-flex;
    min-width: 0;
  }
  select {
    -webkit-appearance: none;
    appearance: none;
    width: 100%;
    height: 28px;
    padding: 0 28px 0 10px;
    border-radius: var(--r-ctl);
    border: 1px solid var(--control-border);
    background: var(--control);
    font-size: 13px;
    text-overflow: ellipsis;
    transition: border-color 120ms var(--ease);
  }
  select:hover:not(:disabled) {
    background: var(--control-hover);
  }
  select:focus-visible {
    border-color: var(--accent);
  }
  select:disabled {
    opacity: 0.5;
  }
  .chev {
    position: absolute;
    right: 9px;
    top: 50%;
    transform: translateY(-50%);
    pointer-events: none;
    color: var(--text-2);
  }
</style>
