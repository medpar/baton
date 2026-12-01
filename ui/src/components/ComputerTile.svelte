<script lang="ts">
  import { osLabel } from "../lib/format";
  import type { Os } from "../lib/types";
  import Icon from "./Icon.svelte";

  let {
    name,
    os,
    self = false,
    active = false,
    connected = true,
    enabled = true,
    size = "md",
    subtitle,
    selected = false,
  }: {
    name: string;
    os: Os;
    self?: boolean;
    active?: boolean;
    connected?: boolean;
    enabled?: boolean;
    size?: "sm" | "md" | "lg";
    subtitle?: string;
    selected?: boolean;
  } = $props();

  const status = $derived(
    !enabled ? "Disabled" : self ? "This computer" : connected ? "Connected" : "Offline",
  );
</script>

<div class={`tile ${size}`} class:active class:offline={!self && (!connected || !enabled)} class:selected>
  <div class="glyph">
    <Icon name={os === "windows" ? "laptop" : "laptop"} size={size === "lg" ? 30 : size === "md" ? 24 : 18} stroke={1.4} />
    <span class="os">{os === "macos" ? "⌘" : os === "windows" ? "⊞" : ""}</span>
  </div>
  <div class="name" title={name}>{name}</div>
  <div class="meta">
    {#if active}
      <span class="badge">In use</span>
    {:else}
      {#if !self}<span class={`dot ${connected && enabled ? "on" : "off"}`}></span>{/if}
      <span>{subtitle ?? (size === "sm" ? status : `${osLabel(os)} · ${status}`)}</span>
    {/if}
  </div>
</div>

<style>
  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    width: 100%;
    height: 100%;
    padding: 10px 8px;
    border-radius: 12px;
    background: var(--card);
    border: 1px solid var(--card-border);
    box-shadow: var(--shadow-card);
    text-align: center;
    transition:
      border-color 160ms var(--ease),
      box-shadow 160ms var(--ease),
      opacity 160ms var(--ease);
  }
  .tile.active {
    border-color: var(--accent);
    box-shadow:
      0 0 0 3px var(--accent-soft-2),
      var(--shadow-card);
  }
  .tile.selected:not(.active) {
    border-color: var(--text-3);
  }
  .tile.offline {
    opacity: 0.62;
  }
  .glyph {
    position: relative;
    color: var(--text-2);
  }
  .active .glyph {
    color: var(--accent);
  }
  .os {
    position: absolute;
    left: 50%;
    top: 44%;
    transform: translate(-50%, -50%);
    font-size: 9px;
    font-weight: 600;
    color: inherit;
  }
  .lg .os {
    font-size: 11px;
  }
  .sm .os {
    font-size: 7px;
  }
  .name {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    font-size: 13px;
  }
  .lg .name {
    font-size: 14px;
  }
  .sm .name {
    font-size: 12px;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    font-size: 11.5px;
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .badge {
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--accent);
    color: var(--text-on-accent);
    font-size: 11px;
    font-weight: 600;
  }
</style>
