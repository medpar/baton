<script lang="ts">
  import { app } from "../lib/store.svelte";
  import type { SectionId } from "../lib/types";
  import Icon, { type IconName } from "./Icon.svelte";
  import Logo from "./Logo.svelte";

  const items: { id: SectionId; label: string; icon: IconName }[] = [
    { id: "overview", label: "Overview", icon: "overview" },
    { id: "computers", label: "Computers", icon: "computers" },
    { id: "switching", label: "Switching", icon: "switching" },
    { id: "shortcuts", label: "Shortcuts", icon: "keyboard" },
    { id: "devices", label: "Mouse & Keyboard", icon: "mouse" },
    { id: "monitor", label: "Monitor", icon: "monitor" },
    { id: "clipboard", label: "Clipboard", icon: "clipboard" },
    { id: "general", label: "General", icon: "general" },
    { id: "updates", label: "Updates & About", icon: "updates" },
  ];

  const snap = $derived(app.snap);
  const paused = $derived(app.config?.general.paused ?? false);
  const badge = $derived<Partial<Record<SectionId, "warn" | "info">>>({
    overview: snap && !snap.permissions.all_granted ? "warn" : undefined,
    computers: snap?.pairing ? "info" : undefined,
    updates: app.update?.available ? "info" : undefined,
  });

  let buttons: HTMLButtonElement[] = $state([]);

  function onkey(e: KeyboardEvent, i: number) {
    const d = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const j = (i + d + items.length) % items.length;
    app.section = items[j].id;
    buttons[j]?.focus();
  }
</script>

<nav class="sidebar" aria-label="Settings sections">
  <div class="brand" data-tauri-drag-region>
    <Logo />
    <div class="brand-text" data-tauri-drag-region>
      <div class="app-name" data-tauri-drag-region>Baton</div>
      <div class="status" data-tauri-drag-region>
        {#if !snap}
          <span>Starting…</span>
        {:else if paused}
          <span class="dot warn"></span><span>Paused</span>
        {:else if snap.switching}
          <span class="dot on pulse"></span><span>Switching…</span>
        {:else if snap.is_active}
          <span class="dot on"></span><span>In use here</span>
        {:else}
          <Icon name="arrow" size={12} /><span class="trunc">Using {snap.active_name}</span>
        {/if}
      </div>
    </div>
  </div>

  <ul>
    {#each items as item, i (item.id)}
      <li>
        <button
          bind:this={buttons[i]}
          class:current={app.section === item.id}
          aria-current={app.section === item.id ? "page" : undefined}
          tabindex={app.section === item.id ? 0 : -1}
          onclick={() => (app.section = item.id)}
          onkeydown={(e) => onkey(e, i)}
        >
          <Icon name={item.icon} size={16} />
          <span class="label">{item.label}</span>
          {#if badge[item.id]}<span class={`badge ${badge[item.id]}`} aria-label="needs attention"></span>{/if}
        </button>
      </li>
    {/each}
  </ul>

  <div class="foot">
    {#if snap}<span>Baton {snap.this.version}</span>{/if}
  </div>
</nav>

<style>
  .sidebar {
    display: flex;
    flex-direction: column;
    width: var(--sidebar-w);
    flex: none;
    height: 100%;
    background: var(--sidebar);
    border-right: 1px solid var(--hairline);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 18px 16px 14px;
  }
  :global(.overlay) .brand {
    padding-top: 44px;
  }
  .brand-text {
    min-width: 0;
  }
  .app-name {
    font-family: var(--font-display);
    font-size: 15px;
    font-weight: 650;
    line-height: 1.1;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 3px;
    font-size: 11.5px;
    color: var(--text-2);
    min-width: 0;
  }
  .trunc {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pulse {
    animation: pulse 1s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
  ul {
    list-style: none;
    margin: 4px 0 0;
    padding: 0 8px;
    flex: 1;
    overflow-y: auto;
  }
  li + li {
    margin-top: 1px;
  }
  button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 30px;
    padding: 0 10px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text);
    font-size: 13px;
    text-align: left;
    transition: background 120ms var(--ease);
  }
  button :global(.icon) {
    color: var(--text-2);
  }
  button:hover {
    background: var(--sunken);
  }
  button.current {
    background: var(--accent-soft-2);
    color: var(--text);
    font-weight: 500;
  }
  button.current :global(.icon) {
    color: var(--accent);
  }
  .label {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
  }
  .badge.warn {
    background: var(--amber);
  }
  .foot {
    padding: 12px 18px 14px;
    font-size: 11px;
    color: var(--text-3);
  }
</style>
