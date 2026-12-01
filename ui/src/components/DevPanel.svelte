<script lang="ts">
  // Only rendered in a plain browser: pokes the mock backend.
  import { mock } from "../lib/mock";

  let open = $state(false);
  let os = $state(mock.currentOs);
</script>

<div class="dev" class:open>
  <button class="toggle" onclick={() => (open = !open)} aria-expanded={open}>Mock</button>
  {#if open}
    <div class="body">
      <button onclick={() => mock.simulateIncomingPairing()}>Incoming pairing request</button>
      <button onclick={() => mock.toggleConnection()}>Toggle HP connection</button>
      <button onclick={() => mock.togglePermissions()}>Toggle permissions</button>
      <button
        onclick={() => {
          mock.toggleOs();
          os = mock.currentOs;
        }}>OS: {os === "macos" ? "macOS" : "Windows"}</button
      >
      <button onclick={() => mock.simulateError()}>Simulate error</button>
    </div>
  {/if}
</div>

<style>
  .dev {
    position: fixed;
    left: calc(var(--sidebar-w) + 12px);
    bottom: 12px;
    z-index: 80;
    font-size: 11px;
  }
  .toggle {
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px dashed var(--text-3);
    background: var(--card);
    color: var(--text-2);
  }
  .body {
    display: grid;
    gap: 4px;
    margin-bottom: 6px;
    padding: 8px;
    border-radius: 10px;
    background: var(--card);
    border: 1px solid var(--card-border);
    box-shadow: var(--shadow-pop);
    position: absolute;
    bottom: 28px;
    left: 0;
    width: 190px;
  }
  .body button {
    text-align: left;
    padding: 5px 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
  }
  .body button:hover {
    background: var(--sunken);
  }
</style>
