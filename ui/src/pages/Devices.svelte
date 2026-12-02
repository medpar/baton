<script lang="ts">
  import Group from "../components/Group.svelte";
  import Icon from "../components/Icon.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Segmented from "../components/Segmented.svelte";
  import Select from "../components/Select.svelte";
  import Slider from "../components/Slider.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { channelLabel, superLabel } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import type { MouseMode, RemapPreset, Snapshot } from "../lib/types";

  const snap = $derived(app.snap as Snapshot);
  const m = $derived(app.config!.mouse);
  const kb = $derived(app.config!.keyboard);
  const os = $derived(app.os);

  const modes: { value: MouseMode; label: string }[] = [
    { value: "easy_switch", label: "Easy-Switch" },
    { value: "network", label: "Network" },
    { value: "off", label: "Stay put" },
  ];
  const modeHelp: Record<MouseMode, string> = {
    easy_switch:
      "The mouse reconnects to the other computer through its Easy-Switch channel. Input there is native; the hop takes about a second.",
    network: "The mouse stays connected here and its movement is sent over the network. Instant, but this computer must stay on.",
    off: "The mouse never moves. The keyboard and monitor still follow.",
  };

  const thisChannel = $derived(snap.mice.find((x) => x.managed)?.channel ?? m.this_channel);
  const channelCount = $derived(snap.mice.find((x) => x.managed)?.channels ?? 3);
  const channelOptions = $derived([
    { value: null as number | null, label: "Not set" },
    ...Array.from({ length: channelCount }, (_, i) => ({
      value: i as number | null,
      label: `Channel ${i + 1}${i === thisChannel ? " (this computer)" : ""}`,
      disabled: i === thisChannel,
    })),
  ]);

  const deviceOptions = $derived([
    { value: null as string | null, label: "First one found" },
    ...snap.mice.map((d) => ({ value: d.unit_id as string | null, label: d.name })),
    ...(m.device && !snap.mice.some((d) => d.unit_id === m.device)
      ? [{ value: m.device as string | null, label: "Saved mouse (not connected)" }]
      : []),
  ]);

  const remapOptions = $derived(
    [
      { value: "none" as RemapPreset, label: "Keep keys as they are" },
      { value: "swap_super_ctrl" as RemapPreset, label: os === "macos" ? "Swap ⌘ and Ctrl" : `Swap ${superLabel(os)} and Ctrl` },
      { value: "custom" as RemapPreset, label: "Custom (config file)", disabled: true },
    ] as { value: RemapPreset; label: string; disabled?: boolean }[],
  );
  const remapHelp = (peerOs: string) =>
    os === "macos" && peerOs === "windows"
      ? "Swap so ⌘C, ⌘V and ⌘Z work there like on your Mac."
      : os === "windows" && peerOs === "macos"
        ? "Swap so Ctrl+C, Ctrl+V and Ctrl+Z work there like on Windows."
        : "Remap modifiers only while typing on that computer.";
</script>

<Page title="Mouse & Keyboard" subtitle="Choose how your Logitech mouse and your keyboard follow you.">
  <Group title="Mouse">
    <Row label="When you switch" description={modeHelp[m.mode]} stacked>
      <Segmented label="Mouse behavior" value={m.mode} options={modes} onchange={(v) => app.setConfig((c) => (c.mouse.mode = v))} />
    </Row>
    {#if snap.mice.length}
      {#each snap.mice as d (d.unit_id)}
        <Row label={d.name} description={`Connected here on ${channelLabel(d.channel).toLowerCase()} of ${d.channels}${d.battery !== null ? ` · battery ${d.battery}%` : ""}`}>
          {#if d.managed}<span class="pill"><Icon name="check" size={12} /> Moves with you</span>{/if}
        </Row>
      {/each}
    {:else}
      <Row
        label="No Logitech mouse here"
        description={snap.is_active
          ? "Connect a Logitech mouse with Easy-Switch over Bluetooth."
          : `It's probably with ${snap.active_name} right now.`}
      />
    {/if}
    {#if snap.mice.length > 1 || m.device}
      <Row label="Mouse to move" description="Which Logitech device follows you.">
        <Select label="Mouse to move" value={m.device} options={deviceOptions} width={200} onchange={(v) => app.setConfig((c) => (c.mouse.device = v))} />
      </Row>
    {/if}
  </Group>

  {#if m.mode === "easy_switch"}
    <Group
      title="Easy-Switch channels"
      note="Baton learns each channel automatically the first time the mouse connects to a computer running Baton. Set it here if it hasn't been learned yet."
    >
      <Row label="This computer" description={thisChannel === null ? "Not learned yet" : "Learned automatically"}>
        <span class="value">{channelLabel(thisChannel)}</span>
      </Row>
      {#each snap.peers as p (p.id)}
        <Row label={p.name} description={p.mouse_channel === null ? "Unknown — press the mouse's Easy-Switch button for it once, or pick it" : "Channel the mouse uses there"}>
          <Select
            label={`Easy-Switch channel of ${p.name}`}
            value={p.mouse_channel}
            options={channelOptions}
            width={200}
            onchange={(v) => app.patchPeer(p.id, { mouse_channel: v })}
          />
        </Row>
      {:else}
        <Row label="No paired computers" description="Pair a computer first in Computers." />
      {/each}
    </Group>
  {/if}

  <Group title="Behavior">
    <Row
      label="Include this laptop's own trackpad"
      description="Off: the trackpad keeps controlling this laptop while another computer is in use."
    >
      <Toggle label="Trackpad follows" checked={m.forward_trackpad} onchange={(v) => app.setConfig((c) => (c.mouse.forward_trackpad = v))} />
    </Row>
    <Row
      label="Use the network when Easy-Switch can't"
      description="If the other computer's channel is unknown or the mouse isn't reachable, forward its movement instead."
      disabled={m.mode !== "easy_switch"}
    >
      <Toggle
        label="Network fallback"
        checked={m.network_fallback}
        disabled={m.mode !== "easy_switch"}
        onchange={(v) => app.setConfig((c) => (c.mouse.network_fallback = v))}
      />
    </Row>
    <Row
      label="Follow the mouse's own button"
      description="Pressing Easy-Switch on the mouse makes that computer active, so the keyboard and monitor follow too."
      disabled={m.mode === "off"}
    >
      <Toggle
        label="Follow manual switch"
        checked={m.follow_manual_switch}
        disabled={m.mode === "off"}
        onchange={(v) => app.setConfig((c) => (c.mouse.follow_manual_switch = v))}
      />
    </Row>
    <Row label="Pointer speed" description="For movement forwarded over the network.">
      <Slider
        label="Pointer speed"
        value={m.pointer_speed}
        min={0.25}
        max={3}
        step={0.05}
        format={(v) => `${v.toFixed(2)}×`}
        onchange={(v) => app.setConfig((c) => (c.mouse.pointer_speed = v), 250)}
      />
    </Row>
    <Row label="Scroll speed" description="For scrolling forwarded over the network.">
      <Slider
        label="Scroll speed"
        value={m.scroll_speed}
        min={0.25}
        max={4}
        step={0.05}
        format={(v) => `${v.toFixed(2)}×`}
        onchange={(v) => app.setConfig((c) => (c.mouse.scroll_speed = v), 250)}
      />
    </Row>
  </Group>

  <Group
    title="Keyboard"
    note="Keyboards like the NuPhy Air can't be switched between computers by software, so your keyboard stays paired to its computer and Baton sends what you type to the computer in use. Its profile light doesn't change."
  >
    <Row label="Send keys to the computer in use" description="External USB and Bluetooth keyboards connected here follow you when you switch.">
      <Toggle label="Keyboard follows" checked={kb.follow} onchange={(v) => app.setConfig((c) => (c.keyboard.follow = v))} />
    </Row>
    <Row
      label="Include this laptop's own keyboard"
      description="Off: the built-in keyboard keeps typing on this laptop, whichever computer is in use."
      disabled={!kb.follow}
    >
      <Toggle label="Built-in keyboard follows" checked={kb.builtin} disabled={!kb.follow} onchange={(v) => app.setConfig((c) => (c.keyboard.builtin = v))} />
    </Row>
    {#each snap.peers as p (p.id)}
      <Row label={`Modifier keys on ${p.name}`} description={remapHelp(p.os)} disabled={!kb.follow}>
        <Select
          label={`Modifier keys on ${p.name}`}
          value={p.key_remap.preset}
          options={remapOptions}
          width={200}
          disabled={!kb.follow}
          onchange={(v) => app.patchPeer(p.id, { key_remap: { preset: v, custom: p.key_remap.custom } })}
        />
      </Row>
    {/each}
  </Group>
</Page>

<style>
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--green-soft);
    color: var(--green);
    font-size: 11.5px;
    font-weight: 500;
  }
  .value {
    color: var(--text-2);
  }
</style>
