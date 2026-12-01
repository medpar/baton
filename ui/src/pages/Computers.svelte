<script lang="ts">
  import Arrangement from "../components/Arrangement.svelte";
  import Button from "../components/Button.svelte";
  import Group from "../components/Group.svelte";
  import Icon from "../components/Icon.svelte";
  import Modal from "../components/Modal.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Select from "../components/Select.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { osLabel, rtt, sideLabel } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import type { PeerView, Side, Snapshot } from "../lib/types";

  const snap = $derived(app.snap as Snapshot);
  let selected = $state<string | null>(null);
  let address = $state("");
  let confirmUnpair = $state<PeerView | null>(null);
  let names = $state<Record<string, string>>({});

  const discovered = $derived(snap.discovered.filter((d) => !d.paired));

  function place(id: string, side: Side | null) {
    app.patchPeer(id, { side });
  }

  function commitName(p: PeerView) {
    const v = (names[p.id] ?? p.name).trim();
    if (v && v !== p.name) app.patchPeer(p.id, { name: v });
    delete names[p.id];
  }

  function pair(addr: string) {
    const a = addr.trim();
    if (!a) return;
    app.send({ cmd: "pair", address: a });
    address = "";
  }

  const sideOptions: { value: Side | null; label: string }[] = [
    { value: "left", label: "Left" },
    { value: "right", label: "Right" },
    { value: "top", label: "Above" },
    { value: "bottom", label: "Below" },
    { value: null, label: "Not placed" },
  ];
</script>

<Page title="Computers" subtitle="Place your computers the way they sit on your desk. Pushing the pointer past that edge switches to them.">
  <Group title="Arrangement" note="Drag a computer to a side, or select it and use the arrow keys. Only one computer fits on each side.">
    {#if snap.peers.length}
      <Arrangement peers={snap.peers} thisName={snap.this.name} thisOs={snap.this.os} bind:selected onplace={place} />
    {:else}
      <div class="empty">
        <Icon name="computers" size={28} stroke={1.3} />
        <p>No paired computers yet.</p>
        <p class="sub">Install Baton on your other computer, then add it below.</p>
      </div>
    {/if}
  </Group>

  {#each snap.peers as p (p.id)}
    <Group title={p.name}>
      {#snippet actions()}
        <span class="status">
          <span class={`dot ${p.connected && p.enabled ? "on" : "off"}`}></span>
          {#if !p.enabled}Disabled{:else if p.connected}Connected · {rtt(p.rtt_ms)}{:else}Offline{/if}
        </span>
      {/snippet}
      <Row label="Name" description={`${osLabel(p.os)}${p.version ? ` · Baton ${p.version}` : ""}`}>
        <input
          class="field name"
          type="text"
          aria-label={`Name of ${p.name}`}
          value={names[p.id] ?? p.name}
          oninput={(e) => (names[p.id] = e.currentTarget.value)}
          onblur={() => commitName(p)}
          onkeydown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") {
              delete names[p.id];
              e.currentTarget.blur();
            }
          }}
        />
      </Row>
      <Row label="Position" description="Which edge of this computer leads to it.">
        <Select label={`Position of ${p.name}`} value={p.side} options={sideOptions} onchange={(v) => place(p.id, v)} width={150} />
      </Row>
      <Row label="Address" description={p.connected ? "Reached directly on your network." : "Baton keeps trying this address and anything found on the network."}>
        <span class="mono selectable addr">{p.address ?? "—"}</span>
      </Row>
      <Row label="Use this computer" description="Turn off to keep it paired but never switch to it.">
        <Toggle label={`Enable ${p.name}`} checked={p.enabled} onchange={(v) => app.patchPeer(p.id, { enabled: v })} />
      </Row>
      <Row label="Unpair" description="Both computers forget each other. You can pair again any time.">
        <Button variant="danger" icon="trash" onclick={() => (confirmUnpair = p)}>Unpair…</Button>
      </Row>
    </Group>
  {/each}

  <Group title="Add a computer" note="Baton must be running on the other computer. Both computers confirm a matching code before they trust each other.">
    {#each discovered as d (d.id)}
      <Row label={d.name} description={`${osLabel(d.os)} · ${d.address}`}>
        <Button variant="primary" icon="plus" disabled={!!snap.pairing} onclick={() => pair(d.id)}>Pair</Button>
      </Row>
    {:else}
      <div class="searching">
        <span class="spinner" aria-hidden="true"></span>
        <span>Looking for computers running Baton on this network…</span>
      </div>
    {/each}
    <Row label="Add by address" description="For computers this network can't discover, e.g. 192.168.1.20 or a Tailscale name.">
      <form
        class="addr-form"
        onsubmit={(e) => {
          e.preventDefault();
          pair(address);
        }}
      >
        <input class="field" type="text" placeholder="192.168.1.20" aria-label="Address of the other computer" bind:value={address} />
        <Button type="submit" disabled={!address.trim() || !!snap.pairing}>Pair</Button>
      </form>
    </Row>
  </Group>
</Page>

<Modal open={!!confirmUnpair} title={`Unpair ${confirmUnpair?.name ?? ""}?`} onclose={() => (confirmUnpair = null)}>
  {#snippet children()}
    <p>
      Baton stops switching to {confirmUnpair?.name}. If your keyboard and mouse are there right now, they come back to this
      computer.
    </p>
  {/snippet}
  {#snippet footer()}
    <Button onclick={() => (confirmUnpair = null)}>Cancel</Button>
    <Button
      variant="danger-solid"
      onclick={() => {
        if (confirmUnpair) app.send({ cmd: "unpair", id: confirmUnpair.id });
        confirmUnpair = null;
      }}>Unpair</Button
    >
  {/snippet}
</Modal>

<style>
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 28px 16px;
    color: var(--text-2);
    text-align: center;
  }
  .empty p {
    margin-top: 6px;
    color: var(--text);
    font-weight: 500;
  }
  .empty .sub {
    margin-top: 0;
    color: var(--text-2);
    font-weight: 400;
    font-size: 12px;
  }
  .status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-2);
  }
  .name {
    width: 200px;
  }
  .addr {
    color: var(--text-2);
  }
  .addr-form {
    display: flex;
    gap: 8px;
  }
  .addr-form .field {
    width: 180px;
  }
  .searching {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 16px;
    color: var(--text-2);
    font-size: 12px;
  }
  .searching + :global(.row) {
    border-top: 1px solid var(--hairline);
  }
  .spinner {
    width: 13px;
    height: 13px;
    border-radius: 50%;
    border: 1.6px solid var(--text-3);
    border-right-color: transparent;
    animation: spin 900ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
