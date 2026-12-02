<script lang="ts">
  import Button from "../components/Button.svelte";
  import Callout from "../components/Callout.svelte";
  import Group from "../components/Group.svelte";
  import Icon from "../components/Icon.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Segmented from "../components/Segmented.svelte";
  import Select from "../components/Select.svelte";
  import Slider from "../components/Slider.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { inputName, ms } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import type { MonitorSwitchOn, Snapshot } from "../lib/types";

  const snap = $derived(app.snap as Snapshot);
  const mc = $derived(app.config!.monitor);
  const mon = $derived(snap.monitor);

  const inputOptions = $derived(mon.inputs.map(([code, name]) => ({ value: code as number | null, label: name })));
  const myOptions = $derived([
    {
      value: null as number | null,
      label: mon.detected_input !== null ? `Detected: ${inputName(mon.detected_input, mon.inputs)}` : "Detect automatically",
    },
    ...inputOptions,
  ]);
  const peerOptions = $derived([{ value: null as number | null, label: "Not set" }, ...inputOptions]);

  const switchOn: { value: MonitorSwitchOn; label: string }[] = [
    { value: "always", label: "Every switch" },
    { value: "shortcuts_only", label: "Shortcuts & menu only" },
  ];

  const duplicate = $derived.by(() => {
    const mine = mon.my_input;
    if (mine === null) return null;
    return snap.peers.find((p) => p.monitor_input === mine)?.name ?? null;
  });
</script>

<Page title="Monitor" subtitle="Baton switches the monitor's input over DDC/CI, so the screen follows you too.">
  <Group note="This switch and “When to switch” apply to all your computers: change them on either one.">
    <Row label="Switch the monitor input" description="Turn off if each computer has its own screen.">
      <Toggle label="Switch the monitor input" checked={mc.enabled} onchange={(v) => app.setConfig((c) => (c.monitor.enabled = v))} />
    </Row>
  </Group>

  <Group title="Monitor">
    {#snippet actions()}
      <Button size="sm" variant="ghost" icon="refresh" onclick={() => app.send({ cmd: "refresh_devices" })}>Refresh</Button>
    {/snippet}
    {#if mon.available}
      <div class="monitor">
        <div class="screen" aria-hidden="true"><Icon name="monitor" size={30} stroke={1.3} /></div>
        <div>
          <div class="mon-name">{mon.name ?? "External display"}</div>
          <div class="mon-sub">Now showing <b>{inputName(mon.current_input, mon.inputs)}</b></div>
        </div>
      </div>
    {:else}
      <div class="monitor">
        <div class="screen off" aria-hidden="true"><Icon name="monitor" size={30} stroke={1.3} /></div>
        <div>
          <div class="mon-name">No monitor found</div>
          <div class="mon-sub">{mon.error ?? "Connect a monitor with DDC/CI turned on in its menu."}</div>
        </div>
      </div>
    {/if}
  </Group>

  <Group title="Inputs" note="Each computer's input is the port its cable uses on the monitor. Press Detect while the monitor shows this computer.">
    <Row label={`${snap.this.name} (this computer)`} description="The input this computer is plugged into.">
      <Select
        label="This computer's input"
        value={mc.input}
        options={myOptions}
        width={190}
        onchange={(v) => app.setConfig((c) => (c.monitor.input = v))}
      />
      <Button onclick={() => app.send({ cmd: "detect_monitor_input" })}>Detect</Button>
    </Row>
    {#each snap.peers as p (p.id)}
      <Row label={p.name} description="Set on that computer with Detect, or pick it here.">
        <Select
          label={`Input of ${p.name}`}
          value={p.monitor_input}
          options={peerOptions}
          width={190}
          onchange={(v) => app.patchPeer(p.id, { monitor_input: v })}
        />
      </Row>
    {/each}
  </Group>

  {#if duplicate}
    <Callout tone="warn" title="Two computers use the same input">
      {#snippet children()}This computer and {duplicate} are both set to {inputName(mon.my_input, mon.inputs)}. Fix one of them so
        the monitor can tell them apart.{/snippet}
    </Callout>
  {/if}

  <Group title="When to switch">
    <Row label="Switch the monitor on" description="With “Shortcuts & menu only”, moving through a screen edge leaves the monitor alone." stacked disabled={!mc.enabled}>
      <Segmented
        label="Switch the monitor on"
        value={mc.switch_on}
        options={switchOn}
        disabled={!mc.enabled}
        onchange={(v) => app.setConfig((c) => (c.monitor.switch_on = v))}
      />
    </Row>
    <Row label="Delay" description="Wait before changing the input, if your monitor needs a moment." disabled={!mc.enabled}>
      <Slider
        label="Monitor delay"
        value={mc.delay_ms}
        min={0}
        max={2000}
        step={50}
        format={ms}
        disabled={!mc.enabled}
        onchange={(v) => app.setConfig((c) => (c.monitor.delay_ms = v), 250)}
      />
    </Row>
  </Group>

  <Group title="Try it" note="Switches only the monitor. Your keyboard and mouse stay where they are.">
    <div class="try">
      <Button icon="monitor" disabled={!mon.available} onclick={() => app.send({ cmd: "monitor", target: "this" })}>Show {snap.this.name}</Button>
      {#each snap.peers as p (p.id)}
        <Button icon="monitor" disabled={p.monitor_input === null} onclick={() => app.send({ cmd: "monitor", target: { peer: p.id } })}
          >Show {p.name}</Button
        >
      {/each}
    </div>
  </Group>
</Page>

<style>
  .monitor {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 16px;
  }
  .screen {
    display: grid;
    place-items: center;
    width: 52px;
    height: 44px;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .screen.off {
    background: var(--sunken);
    color: var(--text-3);
  }
  .mon-name {
    font-weight: 600;
  }
  .mon-sub {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-2);
  }
  .mon-sub b {
    color: var(--text);
    font-weight: 600;
  }
  .try {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 14px 16px;
  }
</style>
