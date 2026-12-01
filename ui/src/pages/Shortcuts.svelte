<script lang="ts">
  import Button from "../components/Button.svelte";
  import Group from "../components/Group.svelte";
  import Icon from "../components/Icon.svelte";
  import Page from "../components/Page.svelte";
  import Select from "../components/Select.svelte";
  import ShortcutRecorder from "../components/ShortcutRecorder.svelte";
  import Toggle from "../components/Toggle.svelte";
  import * as api from "../lib/api";
  import { actionLabel, sameAction } from "../lib/format";
  import { app } from "../lib/store.svelte";
  import type { HotkeyAction, HotkeyBinding, Snapshot } from "../lib/types";

  const snap = $derived(app.snap as Snapshot);
  const hotkeys = $derived(app.config!.hotkeys);
  const os = $derived(app.os);

  const DEFAULTS: HotkeyBinding[] = [
    { action: { kind: "switch_next" }, shortcut: "Ctrl+Alt+Super+Right", enabled: true },
    { action: { kind: "switch_previous" }, shortcut: "Ctrl+Alt+Super+Left", enabled: true },
    { action: { kind: "monitor_next" }, shortcut: "Ctrl+Alt+Super+M", enabled: true },
    { action: { kind: "toggle_lock" }, shortcut: "Ctrl+Alt+Super+L", enabled: true },
    { action: { kind: "take_back" }, shortcut: "Ctrl+Alt+Super+Escape", enabled: true },
  ];

  const conflicts = $derived.by(() => {
    const seen = new Map<string, number>();
    for (const h of hotkeys) if (h.enabled && h.shortcut) seen.set(h.shortcut, (seen.get(h.shortcut) ?? 0) + 1);
    return new Set([...seen].filter(([, n]) => n > 1).map(([s]) => s));
  });

  // Actions that can still be added.
  const addable = $derived.by(() => {
    const all: HotkeyAction[] = [
      { kind: "switch_to", peer: "self" },
      ...snap.peers.map((p) => ({ kind: "switch_to", peer: p.id }) as HotkeyAction),
      { kind: "switch_next" },
      { kind: "switch_previous" },
      { kind: "monitor_next" },
      { kind: "toggle_lock" },
      { kind: "toggle_pause" },
      { kind: "take_back" },
    ];
    return all.filter((a) => !hotkeys.some((h) => sameAction(h.action, a)));
  });

  let addChoice = $state<number>(-1);

  function update(i: number, patch: Partial<HotkeyBinding>) {
    app.setConfig((c) => Object.assign(c.hotkeys[i], patch));
  }

  function remove(i: number) {
    app.setConfig((c) => c.hotkeys.splice(i, 1));
  }

  function add(a: HotkeyAction) {
    app.setConfig((c) => c.hotkeys.push({ action: a, shortcut: "", enabled: true }));
    addChoice = -1;
  }

  let raycastDir = $state<string | null>(null);
  let installing = $state(false);
  async function installRaycast() {
    installing = true;
    try {
      raycastDir = await api.installRaycastScripts();
      app.toast("success", "Raycast commands installed");
    } catch (e) {
      app.toast("error", `Could not install the Raycast commands: ${e}`, 6000);
    } finally {
      installing = false;
    }
  }

  const cli = $derived(app.info?.cliPath ?? "baton");
  const cliShort = $derived(os === "windows" ? "baton.exe" : "baton");
</script>

<Page title="Shortcuts" subtitle="Switch without touching the screen edges. Shortcuts work on whichever computer the keyboard is connected to — even while it types on another one.">
  <Group title="Keyboard shortcuts">
    {#snippet actions()}
      <Button size="sm" variant="ghost" icon="refresh" onclick={() => app.setConfig((c) => (c.hotkeys = structuredClone(DEFAULTS)))}
        >Reset to defaults</Button
      >
    {/snippet}
    {#each hotkeys as h, i (i)}
      {@const label = actionLabel(h.action, snap.peers, snap.this.name)}
      <div class="hk" class:off={!h.enabled}>
        <div class="hk-text">
          <div class="hk-title">{label.title}</div>
          <div class="hk-detail">
            {#if conflicts.has(h.shortcut)}
              <span class="conflict"><Icon name="alert" size={12} /> Used by another shortcut</span>
            {:else}
              {label.detail}
            {/if}
          </div>
        </div>
        <ShortcutRecorder value={h.shortcut} {os} label={label.title} disabled={!h.enabled} onchange={(v) => update(i, { shortcut: v })} />
        <Toggle label={`Enable ${label.title}`} checked={h.enabled} onchange={(v) => update(i, { enabled: v })} />
        <button class="icon-btn" aria-label={`Remove ${label.title}`} title="Remove" onclick={() => remove(i)}>
          <Icon name="trash" size={14} />
        </button>
      </div>
    {:else}
      <div class="hk empty">No shortcuts. Add one below or reset to the defaults.</div>
    {/each}
    {#if addable.length}
      <div class="hk add">
        <Icon name="plus" size={14} />
        <Select
          label="Add a shortcut"
          value={addChoice}
          options={[{ value: -1, label: "Add a shortcut for…", disabled: true }, ...addable.map((a, i) => ({ value: i, label: actionLabel(a, snap.peers, snap.this.name).title }))]}
          onchange={(i) => i >= 0 && add(addable[i])}
          width={260}
        />
      </div>
    {/if}
  </Group>

  <Group title="Raycast" note="Raycast runs Baton's command-line tool, so Raycast hotkeys and aliases work too.">
    <div class="raycast">
      <div class="rc-head">
        <Icon name="terminal" size={18} />
        <div>
          <div class="rc-title">Raycast commands</div>
          <div class="rc-sub">Switch to next / previous / a named computer, switch the monitor, lock, pause and take back.</div>
        </div>
        <Button variant="primary" busy={installing} onclick={installRaycast}>Install commands</Button>
      </div>
      <ol>
        <li>Open Raycast Settings → <b>Extensions</b>.</li>
        <li>Click <b>+</b> → <b>Add Script Directory</b>.</li>
        <li>
          Choose
          <code class="selectable">{raycastDir ?? app.info?.raycastDir ?? "the Baton Raycast folder"}</code>, then give each command a hotkey.
        </li>
      </ol>
    </div>
  </Group>

  <Group title="Command line">
    <div class="cli">
      <p>Use the same commands from any terminal or automation tool:</p>
      <pre class="selectable"><code>{cliShort} switch next
{cliShort} switch "{snap.peers[0]?.name ?? "HP EliteBook"}"
{cliShort} switch this
{cliShort} monitor next
{cliShort} lock toggle
{cliShort} status</code></pre>
      <p class="path">Full path: <code class="selectable">{cli}</code></p>
    </div>
  </Group>
</Page>

<style>
  .hk {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 52px;
    padding: 8px 12px 8px 16px;
  }
  .hk + .hk {
    border-top: 1px solid var(--hairline);
  }
  .hk.off .hk-text {
    opacity: 0.55;
  }
  .hk.empty {
    color: var(--text-2);
    font-size: 12px;
  }
  .hk.add {
    gap: 10px;
    color: var(--text-2);
  }
  .hk-text {
    flex: 1;
    min-width: 0;
  }
  .hk-title {
    font-weight: 500;
  }
  .hk-detail {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-2);
  }
  .conflict {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--amber);
  }
  .icon-btn {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-3);
  }
  .icon-btn:hover {
    background: var(--sunken);
    color: var(--red);
  }
  .raycast {
    padding: 14px 16px;
  }
  .rc-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .rc-head > div {
    flex: 1;
    min-width: 0;
  }
  .rc-head > :global(.icon) {
    color: var(--accent);
  }
  .rc-title {
    font-weight: 600;
  }
  .rc-sub {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-2);
  }
  ol {
    margin: 12px 0 0;
    padding: 12px 16px 12px 34px;
    border-radius: 10px;
    background: var(--sunken);
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.7;
  }
  ol b {
    color: var(--text);
    font-weight: 600;
  }
  code {
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--sunken);
    color: var(--text);
    word-break: break-all;
  }
  ol code {
    background: var(--card);
  }
  .cli {
    padding: 14px 16px;
    color: var(--text-2);
    font-size: 12.5px;
  }
  pre {
    margin: 10px 0;
    padding: 12px 14px;
    border-radius: 10px;
    background: var(--sunken);
    overflow-x: auto;
    line-height: 1.6;
  }
  pre code {
    padding: 0;
    background: none;
    word-break: normal;
  }
  .path {
    font-size: 12px;
  }
</style>
