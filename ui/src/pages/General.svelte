<script lang="ts">
  import Button from "../components/Button.svelte";
  import Group from "../components/Group.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Toggle from "../components/Toggle.svelte";
  import * as api from "../lib/api";
  import { app } from "../lib/store.svelte";
  import type { Snapshot } from "../lib/types";

  const snap = $derived(app.snap as Snapshot);
  const g = $derived(app.config!.general);
  const net = $derived(app.config!.network);
  const isMac = $derived(app.os === "macos");
  const isWindows = $derived(app.os === "windows");

  let helper = $state<{ supported: boolean; installed: boolean; running: boolean } | null>(null);
  let helperBusy = $state(false);
  async function refreshHelper() {
    helper = await api.helperStatus().catch(() => null);
  }
  $effect(() => {
    if (isWindows) refreshHelper();
  });
  async function toggleHelper() {
    if (!helper) return;
    helperBusy = true;
    try {
      await api.installHelper(helper.installed);
      // The elevated installer runs separately; poll until it finishes.
      for (let i = 0; i < 20; i++) {
        await new Promise((r) => setTimeout(r, 1000));
        const was = helper.installed;
        await refreshHelper();
        if (helper && helper.installed !== was) break;
      }
    } catch (e) {
      app.toast("error", String(e));
    } finally {
      helperBusy = false;
    }
  }

  let name = $state<string | null>(null);
  let port = $state<string | null>(null);
  const portValue = $derived(port ?? String(net.port));
  const portValid = $derived(/^\d+$/.test(portValue) && Number(portValue) >= 1024 && Number(portValue) <= 65535);

  function commitName() {
    const v = (name ?? g.name).trim();
    if (v && v !== g.name) app.setConfig((c) => (c.general.name = v));
    name = null;
  }

  function commitPort() {
    if (port === null) return;
    if (portValid && Number(port) !== net.port) {
      app.setConfig((c) => (c.network.port = Number(port)));
      app.toast("info", "The new port is used after Baton restarts");
    }
    port = null;
  }
</script>

<Page title="General" subtitle="How Baton starts, looks and talks to your other computers.">
  <Group title="This computer">
    <Row label="Computer name" description="Shown on your other computers, in the menu and in Raycast.">
      <input
        class="field wide"
        type="text"
        aria-label="Computer name"
        value={name ?? g.name}
        oninput={(e) => (name = e.currentTarget.value)}
        onblur={commitName}
        onkeydown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            name = null;
            e.currentTarget.blur();
          }
        }}
      />
    </Row>
    <Row label="Launch at login" description="Start Baton quietly in the {isMac ? 'menu bar' : 'system tray'} when you sign in.">
      <Toggle label="Launch at login" checked={g.launch_at_login} onchange={(v) => app.setConfig((c) => (c.general.launch_at_login = v))} />
    </Row>
    {#if isMac}
      <Row label="Show switch indicator" description="Briefly name the computer you switched to, on its screen.">
        <Toggle label="Show switch indicator" checked={g.show_hud} onchange={(v) => app.setConfig((c) => (c.general.show_hud = v))} />
      </Row>
    {/if}
    <Row
      label="Stay awake while I use another computer"
      description="Keeps this computer awake and unlocked while it sends its keyboard elsewhere. A locked {isMac ? 'Mac' : 'PC'} can't forward keys."
    >
      <Toggle label="Stay awake" checked={g.keep_awake} onchange={(v) => app.setConfig((c) => (c.general.keep_awake = v))} />
    </Row>
  </Group>

  <Group title="Network" note={`This computer: ${snap.this.addresses.join(", ") || "local network"} · identity ${snap.this.fingerprint}`}>
    <Row label="Find computers automatically" description="Announce and discover Baton on the local network (Bonjour/mDNS).">
      <Toggle label="Discovery" checked={net.discovery} onchange={(v) => app.setConfig((c) => (c.network.discovery = v))} />
    </Row>
    <Row
      label="Low-latency mode"
      description="Keeps Wi-Fi from napping while you control another computer, avoiding laggy first keystrokes. Uses slightly more battery."
    >
      <Toggle label="Low-latency mode" checked={net.low_latency} onchange={(v) => app.setConfig((c) => (c.network.low_latency = v))} />
    </Row>
    <Row label="Port" description={portValid ? "UDP port Baton listens on. Takes effect after a restart." : "Use a number from 1024 to 65535."}>
      <input
        class="field port"
        class:invalid={!portValid}
        type="text"
        inputmode="numeric"
        aria-label="Port"
        value={portValue}
        oninput={(e) => (port = e.currentTarget.value.replace(/[^0-9]/g, ""))}
        onblur={commitPort}
        onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
    </Row>
  </Group>

  {#if isWindows && helper?.supported}
    <Group title="Windows sign-in screen" note="Windows doesn't let apps type on the sign-in or lock screen. Baton Helper is a small system service that types your forwarded keys there, so you can enter your PIN from this keyboard. For safety it never types into UAC prompts or administrator apps, and only the Baton app can use it. Installing it asks for administrator rights once and adds a firewall rule for Baton. Leave it off if you unlock with Windows Hello or the laptop's own keyboard.">
      <Row
        label="Baton Helper"
        description={helper.installed ? (helper.running ? "Installed and running" : "Installed, not running") : "Not installed: forwarded keys stop at the sign-in screen"}
      >
        <Button onclick={toggleHelper} disabled={helperBusy}>{helperBusy ? "Waiting…" : helper.installed ? "Remove" : "Install…"}</Button>
      </Row>
    </Group>
  {/if}

  <Group title="Files">
    <Row label="Logs" description={app.info?.logDir ?? ""}>
      <Button icon="folder" onclick={() => api.openFolder("logs")}>Open</Button>
    </Row>
    {#each snap.peers.filter((p) => p.connected) as p (p.id)}
      <Row label="Log from {p.name}" description="Copies its recent log into this computer's log folder, for troubleshooting.">
        <Button onclick={() => app.send({ cmd: "fetch_logs", target: { peer: p.id } })}>Get</Button>
      </Row>
    {/each}
    <Row label="Settings and identity" description={app.info?.dataDir ?? ""}>
      <Button icon="folder" onclick={() => api.openFolder("data")}>Open</Button>
    </Row>
  </Group>

  <Group>
    <Row label="Quit Baton" description="Your keyboard and mouse stay on the computer you are using.">
      <Button variant="danger" icon="power" onclick={() => api.quit()}>Quit</Button>
    </Row>
  </Group>
</Page>

<style>
  .wide {
    width: 220px;
  }
  .port {
    width: 90px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .invalid {
    border-color: var(--red);
  }
</style>
