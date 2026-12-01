<script lang="ts">
  let {
    checked = false,
    disabled = false,
    label,
    onchange,
  }: { checked?: boolean; disabled?: boolean; label: string; onchange?: (value: boolean) => void } = $props();
</script>

<button
  type="button"
  role="switch"
  class="toggle"
  aria-checked={checked}
  aria-label={label}
  {disabled}
  onclick={() => onchange?.(!checked)}
>
  <span class="knob"></span>
</button>

<style>
  .toggle {
    position: relative;
    width: 34px;
    height: 20px;
    flex: none;
    padding: 0;
    border: none;
    border-radius: 999px;
    background: var(--track);
    transition: background 160ms var(--ease);
  }
  .toggle[aria-checked="true"] {
    background: var(--accent);
  }
  .toggle:disabled {
    opacity: 0.45;
  }
  .knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    box-shadow:
      0 1px 2px rgb(0 0 0 / 0.25),
      0 0 0 0.5px rgb(0 0 0 / 0.06);
    transition: transform 180ms var(--ease);
  }
  .toggle[aria-checked="true"] .knob {
    transform: translateX(14px);
  }
</style>
