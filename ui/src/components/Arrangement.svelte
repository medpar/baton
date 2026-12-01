<script lang="ts">
  import { sideLabel } from "../lib/format";
  import type { Os, PeerView, Side } from "../lib/types";
  import ComputerTile from "./ComputerTile.svelte";

  let {
    peers,
    thisName,
    thisOs,
    selected = $bindable<string | null>(null),
    onplace,
  }: {
    peers: PeerView[];
    thisName: string;
    thisOs: Os;
    selected?: string | null;
    onplace: (id: string, side: Side | null) => void;
  } = $props();

  type Cell = { side: Side | "self" | null; area: string };
  const cells: Cell[] = [
    { side: null, area: "tl" },
    { side: "top", area: "t" },
    { side: null, area: "tr" },
    { side: "left", area: "l" },
    { side: "self", area: "c" },
    { side: "right", area: "r" },
    { side: null, area: "bl" },
    { side: "bottom", area: "b" },
    { side: null, area: "br" },
  ];

  const bySide = $derived(new Map(peers.filter((p) => p.side).map((p) => [p.side as Side, p])));
  const unplaced = $derived(peers.filter((p) => !p.side));

  // ------------------------------------------------------------ dragging
  let drag = $state<{ id: string; x: number; y: number; started: boolean; sx: number; sy: number } | null>(null);
  let over = $state<string | null>(null);

  function targetAt(x: number, y: number): string | null {
    const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop]");
    return el?.dataset.drop ?? null;
  }

  function down(e: PointerEvent, id: string) {
    if (e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { id, x: e.clientX, y: e.clientY, sx: e.clientX, sy: e.clientY, started: false };
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    const started = drag.started || Math.hypot(e.clientX - drag.sx, e.clientY - drag.sy) > 4;
    drag = { ...drag, x: e.clientX, y: e.clientY, started };
    if (started) over = targetAt(e.clientX, e.clientY);
  }

  function up(e: PointerEvent) {
    if (!drag) return;
    const d = drag;
    drag = null;
    if (!d.started) {
      selected = d.id;
      over = null;
      return;
    }
    const t = targetAt(e.clientX, e.clientY);
    over = null;
    selected = d.id;
    if (t === "tray") onplace(d.id, null);
    else if (t === "left" || t === "right" || t === "top" || t === "bottom") onplace(d.id, t);
  }

  function key(e: KeyboardEvent, p: PeerView) {
    const map: Record<string, Side> = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "top", ArrowDown: "bottom" };
    if (map[e.key]) {
      e.preventDefault();
      selected = p.id;
      onplace(p.id, map[e.key]);
      requestAnimationFrame(() => document.querySelector<HTMLElement>(`[data-peer="${p.id}"]`)?.focus());
    } else if (e.key === "Backspace" || e.key === "Delete") {
      e.preventDefault();
      onplace(p.id, null);
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      selected = p.id;
    }
  }

  // Clicking an empty side places the selected computer there.
  function clickCell(side: Side) {
    if (selected && !bySide.get(side)) onplace(selected, side);
  }

  const dragged = $derived(drag?.started ? peers.find((p) => p.id === drag!.id) : undefined);
</script>

{#snippet peerTile(p: PeerView)}
  <div
    class="peer"
    class:dragging={drag?.started && drag.id === p.id}
    role="button"
    tabindex="0"
    data-peer={p.id}
    aria-label={`${p.name}, ${p.side ? `${sideLabel(p.side).toLowerCase()} of this computer` : "not placed"}. Arrow keys move it.`}
    aria-pressed={selected === p.id}
    onpointerdown={(e) => down(e, p.id)}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={() => {
      drag = null;
      over = null;
    }}
    onkeydown={(e) => key(e, p)}
  >
    <ComputerTile name={p.name} os={p.os} active={p.active} connected={p.connected} enabled={p.enabled} selected={selected === p.id} size="sm" />
  </div>
{/snippet}

<div class="editor">
  <div class="grid">
    {#each cells as c (c.area)}
      {#if c.side === "self"}
        <div class="cell self" style:grid-area={c.area}>
          <ComputerTile name={thisName} os={thisOs} self size="sm" subtitle="This computer" />
        </div>
      {:else if c.side}
        {@const side = c.side}
        {@const occupant = bySide.get(side)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="cell drop"
          class:over={over === side}
          class:empty={!occupant}
          class:can-place={!occupant && !!selected}
          style:grid-area={c.area}
          data-drop={side}
          onclick={() => clickCell(side)}
        >
          {#if occupant}
            {@render peerTile(occupant)}
          {:else}
            <span class="hint">{sideLabel(side)}</span>
          {/if}
        </div>
      {:else}
        <div class="cell corner" style:grid-area={c.area}></div>
      {/if}
    {/each}
  </div>

  <div class="tray" class:over={over === "tray"} data-drop="tray">
    <span class="tray-label">Not placed</span>
    {#each unplaced as p (p.id)}
      <div class="tray-item">{@render peerTile(p)}</div>
    {:else}
      <span class="tray-empty">Drag a computer here to stop switching through edges</span>
    {/each}
  </div>
</div>

{#if dragged && drag}
  <div class="ghost" style:left={`${drag.x}px`} style:top={`${drag.y}px`} aria-hidden="true">
    <ComputerTile name={dragged.name} os={dragged.os} connected={dragged.connected} size="sm" />
  </div>
{/if}

<style>
  .editor {
    padding: 20px 16px 16px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(3, 132px);
    grid-template-rows: repeat(3, 88px);
    grid-template-areas:
      "tl t tr"
      "l c r"
      "bl b br";
    gap: 10px;
    justify-content: center;
  }
  .cell {
    border-radius: 12px;
    min-width: 0;
  }
  .drop.empty {
    display: grid;
    place-items: center;
    border: 1.5px dashed var(--hairline);
    transition:
      background 120ms var(--ease),
      border-color 120ms var(--ease);
  }
  .drop.empty.can-place:hover {
    border-color: var(--text-3);
  }
  .drop.over {
    border: 1.5px dashed var(--accent);
    background: var(--accent-soft);
  }
  .hint {
    font-size: 12px;
    color: var(--text-3);
  }
  .peer {
    width: 100%;
    height: 100%;
    border-radius: 12px;
    touch-action: none;
    cursor: grab;
  }
  .peer:active {
    cursor: grabbing;
  }
  .peer.dragging {
    opacity: 0.35;
  }
  .peer:focus-visible {
    box-shadow: var(--focus);
  }
  .tray {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 64px;
    margin-top: 16px;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1.5px dashed var(--hairline);
    transition:
      background 120ms var(--ease),
      border-color 120ms var(--ease);
  }
  .tray.over {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .tray-label {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-2);
    flex: none;
  }
  .tray-empty {
    font-size: 12px;
    color: var(--text-3);
  }
  .tray-item {
    width: 132px;
    height: 72px;
  }
  .ghost {
    position: fixed;
    z-index: 70;
    width: 132px;
    height: 88px;
    transform: translate(-50%, -50%) rotate(-1.5deg);
    pointer-events: none;
    filter: drop-shadow(0 10px 24px rgb(0 0 0 / 0.22));
  }
</style>
