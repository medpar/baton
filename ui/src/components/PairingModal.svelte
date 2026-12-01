<script lang="ts">
  import { app } from "../lib/store.svelte";
  import Button from "./Button.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  const p = $derived(app.snap?.pairing ?? null);
  const digits = $derived((p?.code ?? "").replace(/\s/g, "").split(""));

  function cancel() {
    if (!p) return;
    if (p.incoming && !p.local_confirmed) app.send({ cmd: "pair_respond", accept: false });
    else app.send({ cmd: "pair_cancel" });
  }
</script>

<Modal
  open={!!p}
  title={p ? (p.incoming ? `${p.peer_name} wants to pair` : `Pairing with ${p.peer_name}`) : ""}
  onclose={cancel}
  width={420}
>
  {#snippet children()}
    {#if p}
      <p>Check that {p.peer_name} shows the same code. Only confirm if it matches.</p>
      <div class="code" aria-label={`Pairing code ${p.code}`}>
        {#each digits as d, i (i)}
          <span class="digit">{d}</span>{#if i === 2}<span class="gap"></span>{/if}
        {/each}
      </div>
      <div class="parties">
        <div class="party" class:ok={p.local_confirmed}>
          <Icon name={p.local_confirmed ? "check" : "laptop"} size={14} />
          <span>This computer</span>
          <span class="state">{p.local_confirmed ? "Confirmed" : "Waiting for you"}</span>
        </div>
        <div class="party" class:ok={p.remote_confirmed}>
          <Icon name={p.remote_confirmed ? "check" : "laptop"} size={14} />
          <span class="trunc">{p.peer_name}</span>
          <span class="state">{p.remote_confirmed ? "Confirmed" : "Waiting"}</span>
        </div>
      </div>
      <p class="status" aria-live="polite">{p.status}</p>
    {/if}
  {/snippet}
  {#snippet footer()}
    <Button onclick={cancel}>Cancel</Button>
    <Button
      variant="primary"
      icon="check"
      disabled={!p || p.local_confirmed}
      onclick={() => app.send({ cmd: "pair_respond", accept: true })}>{p?.local_confirmed ? "Confirmed" : "Codes match"}</Button
    >
  {/snippet}
</Modal>

<style>
  p {
    line-height: 1.45;
  }
  .code {
    display: flex;
    justify-content: center;
    gap: 6px;
    margin: 18px 0 16px;
  }
  .digit {
    display: grid;
    place-items: center;
    width: 40px;
    height: 50px;
    border-radius: 9px;
    background: var(--sunken);
    border: 1px solid var(--hairline);
    font-family: var(--font-display);
    font-size: 26px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--text);
  }
  .gap {
    width: 10px;
  }
  .parties {
    display: grid;
    gap: 6px;
  }
  .party {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--sunken);
    color: var(--text);
    font-size: 12.5px;
  }
  .party :global(.icon) {
    color: var(--text-3);
  }
  .party.ok :global(.icon) {
    color: var(--green);
  }
  .trunc {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    margin-left: auto;
    color: var(--text-2);
    font-size: 12px;
    white-space: nowrap;
  }
  .ok .state {
    color: var(--green);
  }
  .status {
    margin-top: 12px;
    font-size: 12px;
    color: var(--text-3);
  }
</style>
