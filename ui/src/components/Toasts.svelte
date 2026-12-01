<script lang="ts">
  import { fly } from "svelte/transition";
  import { flip } from "svelte/animate";
  import { app } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
</script>

<div class="toasts" aria-live="polite">
  {#each app.toasts as t (t.id)}
    <div class={`toast ${t.kind}`} in:fly={{ y: 12, duration: 180 }} out:fly={{ y: 6, duration: 140 }} animate:flip={{ duration: 160 }}>
      <span class="ic"><Icon name={t.kind === "error" ? "alert" : t.kind === "success" ? "check" : "info"} size={15} /></span>
      <span class="msg">{t.message}</span>
      <button class="close" aria-label="Dismiss" onclick={() => app.dismiss(t.id)}><Icon name="x" size={12} /></button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    z-index: 60;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 380px;
    padding: 8px 8px 8px 12px;
    border-radius: 10px;
    background: var(--card);
    border: 1px solid var(--card-border);
    box-shadow: var(--shadow-pop);
    font-size: 12.5px;
  }
  .ic {
    color: var(--accent);
  }
  .error .ic {
    color: var(--red);
  }
  .success .ic {
    color: var(--green);
  }
  .msg {
    flex: 1;
    line-height: 1.4;
  }
  .close {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-3);
  }
  .close:hover {
    background: var(--sunken);
    color: var(--text);
  }
</style>
