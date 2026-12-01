<script lang="ts">
  import Group from "../components/Group.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Segmented from "../components/Segmented.svelte";
  import Select from "../components/Select.svelte";
  import Slider from "../components/Slider.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { modifierLabel, ms } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import type { ModifierKey, Trigger } from "../lib/types";

  const s = $derived(app.config!.switching);
  const os = $derived(app.os);

  const triggers: { value: Trigger; label: string }[] = [
    { value: "edge", label: "Move to the edge" },
    { value: "modifier", label: "Hold a key + edge" },
    { value: "off", label: "Shortcuts only" },
  ];
  const triggerHelp: Record<Trigger, string> = {
    edge: "Push the pointer past the edge where the other computer sits.",
    modifier: "Hold the key below while you push the pointer past the edge, so you never switch by accident.",
    off: "Edges never switch. Use shortcuts, the menu bar or Raycast.",
  };
  const modifiers = $derived(
    (["ctrl", "alt", "shift", "super"] as ModifierKey[]).map((m) => ({ value: m, label: modifierLabel(m, os) })),
  );
</script>

<Page title="Switching" subtitle="Decide how the pointer moves from one computer to the next.">
  <Group title="Trigger">
    <Row label="Switch computers by" description={triggerHelp[s.trigger]} stacked>
      <Segmented
        label="Switch computers by"
        value={s.trigger}
        options={triggers}
        onchange={(v) => app.setConfig((c) => (c.switching.trigger = v))}
      />
    </Row>
    {#if s.trigger === "modifier"}
      <Row label="Key to hold" description="Hold it, then move the pointer into the edge.">
        <Select
          label="Key to hold"
          value={s.modifier}
          options={modifiers}
          width={160}
          onchange={(v) => app.setConfig((c) => (c.switching.modifier = v))}
        />
      </Row>
    {/if}
    <Row label="Lock pointer to this computer" description="Temporarily disable edge switching. Shortcuts still work.">
      <Toggle label="Lock pointer" checked={s.locked} onchange={(v) => app.send({ cmd: "set_locked", locked: v })} />
    </Row>
  </Group>

  <Group title="Edge behavior" note="These apply to the computer you are using. Set them on each computer.">
    <Row label="Switch delay" description="How long to keep pushing against the edge before switching.">
      <Slider
        label="Switch delay"
        value={s.delay_ms}
        min={0}
        max={1000}
        step={25}
        format={ms}
        disabled={s.trigger === "off"}
        onchange={(v) => app.setConfig((c) => (c.switching.delay_ms = v), 250)}
      />
    </Row>
    <Row
      label="Flick to switch instantly"
      description="A fast flick into the edge skips the delay."
      disabled={s.delay_ms === 0 || s.trigger === "off"}
    >
      <Toggle
        label="Flick to switch instantly"
        checked={s.flick}
        disabled={s.delay_ms === 0 || s.trigger === "off"}
        onchange={(v) => app.setConfig((c) => (c.switching.flick = v))}
      />
    </Row>
    <Row label="Ignore corners" description="Keep hot corners and the Start menu working near the screen corners.">
      <Slider
        label="Ignore corners"
        value={s.corner_dead_zone}
        min={0}
        max={100}
        step={2}
        format={(v) => (v === 0 ? "Off" : `${v} px`)}
        disabled={s.trigger === "off"}
        onchange={(v) => app.setConfig((c) => (c.switching.corner_dead_zone = v), 250)}
      />
    </Row>
    <Row label="Don't switch while dragging" description="Holding a mouse button keeps you on this computer.">
      <Toggle
        label="Don't switch while dragging"
        checked={s.block_while_dragging}
        disabled={s.trigger === "off"}
        onchange={(v) => app.setConfig((c) => (c.switching.block_while_dragging = v))}
      />
    </Row>
    <Row label="Cooldown" description="Minimum time between two switches, so you don't bounce back.">
      <Slider
        label="Cooldown"
        value={s.cooldown_ms}
        min={100}
        max={2000}
        step={50}
        format={ms}
        disabled={s.trigger === "off"}
        onchange={(v) => app.setConfig((c) => (c.switching.cooldown_ms = v), 250)}
      />
    </Row>
  </Group>
</Page>
