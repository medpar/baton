<script lang="ts">
  import Button from "../components/Button.svelte";
  import Callout from "../components/Callout.svelte";
  import ComputerTile from "../components/ComputerTile.svelte";
  import Group from "../components/Group.svelte";
  import Icon from "../components/Icon.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { channelLabel, inputName } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import type { PeerView, Side, Snapshot } from "../lib/types";

  const snap = $derived(app.snap as Snapshot);
  const cfg = $derived(app.config!);

  const rank = (s: Side | null) => (s === "left" ? -2 : s === "top" ? -1 : s === "bottom" ? 1 : s === "right" ? 2 : 3);

  type Entry = { self: true } | { self: false; peer: PeerView };
  const strip = $derived.by<Entry[]>(() => {
    const peers = [...snap.peers].sort((a, b) => rank(a.side) - rank(b.side) || a.name.localeCompare(b.name));
    const before = peers.filter((p) => rank(p.side) < 0).map((peer) => ({ self: false as const, peer }));
    const after = peers.filter((p) => rank(p.side) > 0).map((peer) => ({ self: false as const, peer }));
    return [...before, { self: true as const }, ...after];
  });

  const mouse = $derived(snap.mice.find((m) => m.managed) ?? snap.mice[0] ?? null);
  const paused = $derived(cfg.general.paused);
  const locked = $derived(cfg.switching.locked);
  const monitorOwner = $derived.by(() => {
    const cur = snap.monitor.current_input;
    if (cur === null) return null;
    if (cur === snap.monitor.my_input) return snap.this.name;
    return snap.peers.find((p) => p.monitor_input === cur)?.name ?? null;
  });
  const keyboardText = $derived.by(() => {
    if (!cfg.keyboard.follow) return { title: "Stays here", detail: "Forwarding is off in Mouse & Keyboard" };
    if (snap.forwarding_to) return { title: `Typing on ${snap.forwarding_to}`, detail: "Keys are forwarded from this computer" };
    return { title: `Typing on ${snap.this.name}`, detail: "Follows you when you switch" };
  });
  const mouseMode = $derived(
    cfg.mouse.mode === "easy_switch" ? "Easy-Switch" : cfg.mouse.mode === "network" ? "Network" : "Stays put",
  );

  function use(target: "this" | { peer: string }) {
    app.switchTo(target);
  }
</script>

<Page title="Overview" subtitle="Your keyboard, mouse and monitor follow you between computers.">
  {#if !snap.permissions.all_granted}
    <Callout tone="warn" title="Baton needs permission to move your keyboard and mouse">
      {#snippet children()}
        Allow Baton in System Settings → Privacy &amp; Security → Accessibility and Input Monitoring.
      {/snippet}
      {#snippet actions()}
        <Button size="sm" variant="primary" onclick={() => app.send({ cmd: "request_permissions" })}>Grant access</Button>
        <Button size="sm" onclick={() => app.send({ cmd: "open_permission_settings", kind: "accessibility" })}
          >Open Settings</Button
        >
      {/snippet}
    </Callout>
  {/if}
  {#if snap.secure_input}
    <Callout tone="warn" title="Secure keyboard entry is on">
      {#snippet children()}
        Another app is protecting a password field, so keys can't reach the other computer. Close that field or turn off
        Secure Keyboard Entry.
      {/snippet}
    </Callout>
  {/if}
  {#each snap.hints.filter((h) => !h.startsWith("Grant Accessibility")) as hint (hint)}
    <Callout tone="info">{#snippet children()}{hint}{/snippet}</Callout>
  {/each}

  <section class="stage" class:paused aria-label="Computers">
    <div class="headline">
      {#if paused}
        <h2>Baton is paused</h2>
        <p>Nothing switches until you resume.</p>
      {:else if snap.is_active}
        <h2>You're using {snap.this.name}</h2>
        <p>
          {#if snap.peers.some((p) => p.connected)}Move the pointer off an edge or press a shortcut to switch.{:else}Pair
            another computer to start switching.{/if}
        </p>
      {:else}
        <h2>You're using {snap.active_name}</h2>
        <p>This computer sends its keyboard{cfg.mouse.mode === "network" ? " and mouse" : ""} there.</p>
      {/if}
    </div>

    <div class="strip">
      {#each strip as e (e.self ? "self" : e.peer.id)}
        <div class="slot">
          <div class="tile-wrap">
            {#if e.self}
              <ComputerTile name={snap.this.name} os={snap.this.os} self active={snap.is_active} size="lg" />
            {:else}
              <ComputerTile
                name={e.peer.name}
                os={e.peer.os}
                active={e.peer.active}
                connected={e.peer.connected}
                enabled={e.peer.enabled}
                size="lg"
              />
            {/if}
          </div>
          <div class="slot-action">
            {#if e.self}
              {#if !snap.is_active}
                <Button variant="primary" icon="arrow" disabled={paused || snap.switching} onclick={() => use("this")}
                  >Use this computer</Button
                >
              {/if}
            {:else if !e.peer.active}
              <Button
                variant={snap.is_active ? "primary" : "secondary"}
                icon="arrow"
                disabled={!e.peer.connected || !e.peer.enabled || paused || snap.switching}
                onclick={() => use({ peer: e.peer.id })}>Use {e.peer.name}</Button
              >
            {/if}
          </div>
        </div>
      {/each}
    </div>
  </section>

  <div class="devices">
    <div class="device">
      <div class="dev-head"><Icon name="mouse" size={18} /><span>Mouse</span><span class="mode">{mouseMode}</span></div>
      {#if mouse}
        <div class="dev-title">{mouse.name}</div>
        {#if mouse.battery !== null}
          <div class="battery" aria-label={`Battery ${mouse.battery}%`}>
            <span class="bar"><span class="fill" class:low={mouse.battery <= 15} style:width={`${mouse.battery}%`}></span></span>
            <span class="pct">{mouse.battery}%</span>
          </div>
        {/if}
        <div class="dev-sub">Here on {channelLabel(mouse.channel).toLowerCase()} of {mouse.channels}</div>
      {:else if !snap.is_active && cfg.mouse.mode === "easy_switch"}
        <div class="dev-title">With {snap.active_name}</div>
        <div class="dev-sub">Comes back when you switch</div>
      {:else}
        <div class="dev-title muted">No Logitech mouse</div>
        <div class="dev-sub">Easy-Switch needs a Logitech mouse connected here</div>
      {/if}
    </div>

    <div class="device">
      <div class="dev-head"><Icon name="keyboard" size={18} /><span>Keyboard</span></div>
      <div class="dev-title">{keyboardText.title}</div>
      <div class="dev-sub">{keyboardText.detail}</div>
    </div>

    <div class="device">
      <div class="dev-head"><Icon name="monitor" size={18} /><span>Monitor</span></div>
      {#if snap.monitor.available}
        <div class="dev-title">{snap.monitor.name ?? "External display"}</div>
        <div class="dev-sub">
          Showing {inputName(snap.monitor.current_input, snap.monitor.inputs)}{monitorOwner ? ` · ${monitorOwner}` : ""}
        </div>
        {#if !cfg.monitor.enabled}<div class="dev-sub">Input switching is off</div>{/if}
      {:else}
        <div class="dev-title muted">Not detected</div>
        <div class="dev-sub">{snap.monitor.error ?? "Connect a monitor that supports DDC/CI"}</div>
      {/if}
    </div>
  </div>

  <Group title="Quick controls">
    <Row label="Pause Baton" description="Stop switching and forwarding until you resume.">
      <Toggle label="Pause Baton" checked={paused} onchange={(v) => app.send({ cmd: "set_paused", paused: v })} />
    </Row>
    <Row label="Lock pointer to this computer" description="Screen edges stop switching; shortcuts still work.">
      <Toggle label="Lock pointer" checked={locked} onchange={(v) => app.send({ cmd: "set_locked", locked: v })} />
    </Row>
    {#if !snap.is_active}
      <Row label="Take control back" description="Stop forwarding and use the computer this keyboard is plugged into.">
        <Button variant="danger" onclick={() => app.send({ cmd: "take_back" })}>Take back</Button>
      </Row>
    {/if}
  </Group>
</Page>

<style>
  .stage {
    margin-top: 16px;
    padding: 20px 20px 18px;
    border-radius: 14px;
    background:
      radial-gradient(120% 140% at 50% 0%, var(--accent-soft) 0%, transparent 60%),
      var(--card);
    border: 1px solid var(--card-border);
    box-shadow: var(--shadow-card);
  }
  :global(.callout) + .stage {
    margin-top: 16px;
  }
  .stage.paused {
    background: var(--card);
  }
  .headline {
    text-align: center;
  }
  .headline h2 {
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: 650;
    letter-spacing: -0.01em;
  }
  .headline p {
    margin-top: 4px;
    color: var(--text-2);
  }
  .strip {
    display: flex;
    justify-content: center;
    gap: 12px;
    margin-top: 18px;
    flex-wrap: wrap;
  }
  .slot {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    flex: 0 1 172px;
    min-width: 128px;
  }
  .tile-wrap {
    width: 100%;
    height: 112px;
  }
  .slot-action {
    height: 28px;
    display: flex;
    align-items: center;
  }
  .slot-action :global(.btn) {
    max-width: 172px;
  }
  .slot-action :global(.btn .label) {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .devices {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(148px, 1fr));
    gap: 12px;
    margin: 16px 0 24px;
  }
  .device {
    padding: 14px 16px;
    border-radius: var(--r-card);
    background: var(--card);
    border: 1px solid var(--card-border);
    box-shadow: var(--shadow-card);
    min-width: 0;
  }
  .dev-head {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-2);
    font-size: 12px;
    font-weight: 500;
  }
  .mode {
    margin-left: auto;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--sunken);
    font-size: 11px;
  }
  .dev-title {
    margin-top: 10px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .dev-title.muted {
    color: var(--text-2);
  }
  .dev-sub {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-2);
  }
  .battery {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
  }
  .bar {
    flex: 1;
    height: 6px;
    border-radius: 999px;
    background: var(--track);
    overflow: hidden;
  }
  .fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--green);
  }
  .fill.low {
    background: var(--red);
  }
  .pct {
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
  }
</style>
