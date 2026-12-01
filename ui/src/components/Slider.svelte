<script lang="ts">
  let {
    value,
    min,
    max,
    step = 1,
    label,
    format = (v: number) => String(v),
    onchange,
    disabled = false,
    width = 180,
  }: {
    value: number;
    min: number;
    max: number;
    step?: number;
    label: string;
    format?: (v: number) => string;
    onchange: (v: number) => void;
    disabled?: boolean;
    width?: number;
  } = $props();

  let local = $state<number | null>(null);
  const shown = $derived(local ?? value);
  const pct = $derived(((shown - min) / (max - min)) * 100);

  function input(e: Event) {
    const v = Number((e.currentTarget as HTMLInputElement).value);
    local = v;
    onchange(v);
  }
</script>

<div class="slider" style:width={`${width}px`} class:disabled>
  <input
    type="range"
    {min}
    {max}
    {step}
    value={shown}
    {disabled}
    aria-label={label}
    aria-valuetext={format(shown)}
    style:--pct={`${pct}%`}
    oninput={input}
    onchange={() => (local = null)}
    onpointerup={() => (local = null)}
    onblur={() => (local = null)}
  />
  <output>{format(shown)}</output>
</div>

<style>
  .slider {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .slider.disabled {
    opacity: 0.45;
  }
  output {
    min-width: 58px;
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
    font-size: 12px;
  }
  input[type="range"] {
    -webkit-appearance: none;
    appearance: none;
    flex: 1;
    min-width: 0;
    height: 20px;
    margin: 0;
    background: transparent;
  }
  input[type="range"]::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 999px;
    background: linear-gradient(to right, var(--accent) var(--pct), var(--track) var(--pct));
  }
  input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none;
    width: 16px;
    height: 16px;
    margin-top: -6px;
    border-radius: 50%;
    background: #fff;
    border: 0.5px solid rgb(0 0 0 / 0.08);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.3);
    transition: transform 120ms var(--ease);
  }
  input[type="range"]:active::-webkit-slider-thumb {
    transform: scale(1.08);
  }
  input[type="range"]:focus-visible {
    box-shadow: none;
  }
  input[type="range"]:focus-visible::-webkit-slider-thumb {
    box-shadow:
      0 1px 3px rgb(0 0 0 / 0.3),
      var(--focus);
  }
</style>
