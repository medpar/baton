<script lang="ts">
  import {
    chordFromEvent,
    chordHasModifier,
    chordIsValid,
    chordParts,
    chordToShortcut,
    emptyChord,
    type Chord,
  } from "../lib/keys";
  import type { Os } from "../lib/types";
  import Keys from "./Keys.svelte";
  import { engine } from "../lib/api";
  import { onDestroy } from "svelte";

  let {
    value,
    os,
    label,
    onchange,
    disabled = false,
  }: { value: string; os: Os; label: string; onchange: (shortcut: string) => void; disabled?: boolean } = $props();

  let recording = $state(false);
  let live = $state<Chord>(emptyChord());
  let hint = $state("");

  // Global shortcuts would fire instead of being recorded; pause them.
  function suspend(on: boolean) {
    engine({ cmd: "suspend_hotkeys", suspend: on }).catch(() => {});
  }
  onDestroy(() => {
    if (recording) suspend(false);
  });

  function start() {
    if (disabled) return;
    suspend(true);
    recording = true;
    live = emptyChord();
    hint = "";
  }

  function stop() {
    if (recording) suspend(false);
    recording = false;
    hint = "";
  }

  function keydown(e: KeyboardEvent) {
    if (!recording) {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        start();
      }
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    const c = chordFromEvent(e);
    if (e.code === "Escape" && !chordHasModifier(c)) {
      stop();
      return;
    }
    if (c.key === null) {
      live = c;
      hint = "";
      return;
    }
    if (chordIsValid(c)) {
      onchange(chordToShortcut(c));
      stop();
    } else {
      live = c;
      hint = "Add ⌃, ⌥, ⇧ or ⌘";
      if (os !== "macos") hint = "Add Ctrl, Alt, Shift or Win";
    }
  }

  function keyup(e: KeyboardEvent) {
    if (!recording) return;
    e.preventDefault();
    live = { ...chordFromEvent(e), key: null };
  }

  const liveParts = $derived(chordParts(live, os));
</script>

<button
  type="button"
  class="recorder"
  class:recording
  aria-label={recording ? `Recording shortcut for ${label}. Press keys, Escape to cancel.` : `${label}: ${value || "none"}. Press to record.`}
  {disabled}
  onclick={start}
  onkeydown={keydown}
  onkeyup={keyup}
  onblur={stop}
>
  {#if recording}
    {#if liveParts.length}
      <span class="live">{#each liveParts as p, i (i)}<kbd>{p}</kbd>{/each}</span>
    {:else}
      <span class="placeholder">Type shortcut…</span>
    {/if}
    {#if hint}<span class="hint">{hint}</span>{/if}
  {:else if value}
    <Keys shortcut={value} {os} />
  {:else}
    <span class="placeholder">Record shortcut</span>
  {/if}
</button>

<style>
  .recorder {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    min-width: 132px;
    height: 30px;
    padding: 0 6px;
    border-radius: var(--r-ctl);
    border: 1px solid transparent;
    background: transparent;
    transition:
      background 120ms var(--ease),
      border-color 120ms var(--ease);
  }
  .recorder:hover:not(:disabled) {
    background: var(--sunken);
  }
  .recorder.recording {
    justify-content: center;
    border-color: var(--accent);
    background: var(--accent-soft);
    box-shadow: var(--focus);
  }
  .recorder:disabled {
    opacity: 0.5;
  }
  .placeholder {
    font-size: 12px;
    color: var(--text-2);
  }
  .recording .placeholder {
    color: var(--accent);
    font-weight: 500;
  }
  .hint {
    font-size: 11px;
    color: var(--amber);
  }
  .live {
    display: inline-flex;
    gap: 3px;
  }
  kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 22px;
    padding: 0 6px;
    border-radius: 5px;
    background: var(--control);
    border: 1px solid var(--accent);
    font-family: var(--font);
    font-size: 12px;
    font-weight: 500;
  }
</style>
