<script lang="ts">
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import PairingModal from "./components/PairingModal.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import Toasts from "./components/Toasts.svelte";
  import { isTauri } from "./lib/api";
  import { app } from "./lib/store.svelte";
  import type { SectionId } from "./lib/types";
  import Clipboard from "./pages/Clipboard.svelte";
  import Computers from "./pages/Computers.svelte";
  import Devices from "./pages/Devices.svelte";
  import General from "./pages/General.svelte";
  import Monitor from "./pages/Monitor.svelte";
  import Overview from "./pages/Overview.svelte";
  import Shortcuts from "./pages/Shortcuts.svelte";
  import Switching from "./pages/Switching.svelte";
  import Updates from "./pages/Updates.svelte";

  const pages = {
    overview: Overview,
    computers: Computers,
    switching: Switching,
    shortcuts: Shortcuts,
    devices: Devices,
    monitor: Monitor,
    clipboard: Clipboard,
    general: General,
    updates: Updates,
  };
  const order = Object.keys(pages) as SectionId[];

  const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);
  // With a transparent macOS title bar the web view fills the whole window:
  // leave room for the traffic lights and make the top draggable.
  let overlay = $state(false);
  let main: HTMLElement | undefined = $state();

  onMount(() => {
    overlay = isTauri && new URLSearchParams(location.search).get("titlebar") === "overlay";
    app.init().then(() => {
      // The app checks on its own schedule too; this keeps the page current.
      if (app.config?.updates.auto_check && !app.update) app.checkUpdate(true);
    });
  });

  $effect(() => {
    void app.section;
    main?.scrollTo({ top: 0 });
  });

  function keydown(e: KeyboardEvent) {
    const mod = isMac ? e.metaKey : e.ctrlKey;
    if (!mod || e.altKey || e.shiftKey) return;
    const n = Number(e.key);
    if (n >= 1 && n <= order.length) {
      e.preventDefault();
      app.section = order[n - 1];
    }
  }

  const Current = $derived(pages[app.section]);
</script>

<svelte:window onkeydown={keydown} />

<div class="shell" class:overlay>
  {#if overlay}<div class="drag-strip" data-tauri-drag-region></div>{/if}
  <Sidebar />
  <main bind:this={main}>
    {#if app.snap && app.config}
      {#key app.section}
        <div in:fade={{ duration: 120 }}>
          <Current />
        </div>
      {/key}
    {:else if app.loadError}
      <div class="state">
        <p class="title">Baton isn't responding</p>
        <p>{app.loadError}</p>
      </div>
    {:else}
      <div class="state"><span class="spinner" aria-label="Loading"></span></div>
    {/if}
  </main>
  <PairingModal />
  <Toasts />
  {#if !isTauri}
    {#await import("./components/DevPanel.svelte") then m}
      <m.default />
    {/await}
  {/if}
</div>

<style>
  .shell {
    position: relative;
    display: flex;
    height: 100%;
    background: var(--content);
  }
  .drag-strip {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 28px;
    z-index: 5;
  }
  main {
    flex: 1;
    min-width: 0;
    height: 100%;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-gutter: stable;
  }
  .overlay main {
    padding-top: 12px;
  }
  .state {
    display: grid;
    place-items: center;
    align-content: center;
    gap: 6px;
    height: 100%;
    color: var(--text-2);
    text-align: center;
    padding: 24px;
  }
  .state .title {
    color: var(--text);
    font-weight: 600;
  }
  .spinner {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 2px solid var(--text-3);
    border-right-color: transparent;
    animation: spin 800ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
