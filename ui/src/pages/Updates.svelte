<script lang="ts">
  import Button from "../components/Button.svelte";
  import Group from "../components/Group.svelte";
  import Icon from "../components/Icon.svelte";
  import Logo from "../components/Logo.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Toggle from "../components/Toggle.svelte";
  import * as api from "../lib/api";
  import { osLabel } from "../lib/format";
  import { app } from "../lib/store.svelte";

  const u = $derived(app.config!.updates);
  const info = $derived(app.info);
  const upd = $derived(app.update);
  const state = $derived(app.updateState);
  const REPO = "https://github.com/medpar/baton";

  const checked = $derived(
    app.updateCheckedAt ? new Date(app.updateCheckedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : null,
  );
</script>

<Page title="Updates & About" subtitle="Baton updates itself from GitHub releases.">
  <section class="about">
    <Logo size={52} />
    <div class="about-text">
      <div class="app">Baton</div>
      <div class="ver">
        Version {info?.version ?? app.snap?.this.version ?? "—"}
        {#if info}· {osLabel(info.os)} {info.arch === "aarch64" ? "Apple silicon" : info.arch}{/if}
      </div>
    </div>
  </section>

  <Group title="Updates">
    {#if upd?.available}
      <div class="available">
        <span class="badge"><Icon name="sparkle" size={14} /></span>
        <div class="av-text">
          <div class="av-title">Baton {upd.version} is available</div>
          {#if upd.notes}<div class="av-notes">{upd.notes}</div>{/if}
        </div>
        <Button variant="primary" busy={state === "installing"} disabled={state === "done"} onclick={() => app.installUpdate()}
          >{state === "done" ? "Restarting…" : "Install and restart"}</Button
        >
      </div>
    {/if}
    <Row
      label="Check for updates"
      description={upd && !upd.available ? `You're on the latest version${checked ? ` (checked at ${checked})` : ""}.` : "Looks for a newer release on GitHub."}
    >
      <Button icon="refresh" busy={state === "checking"} onclick={() => app.checkUpdate()}>Check now</Button>
    </Row>
    <Row label="Check automatically" description="Daily, and when Baton starts.">
      <Toggle label="Check automatically" checked={u.auto_check} onchange={(v) => app.setConfig((c) => (c.updates.auto_check = v))} />
    </Row>
    <Row
      label="Install automatically"
      description="Download in the background and restart Baton while you're away from the keyboard."
      disabled={!u.auto_check}
    >
      <Toggle
        label="Install automatically"
        checked={u.auto_install}
        disabled={!u.auto_check}
        onchange={(v) => app.setConfig((c) => (c.updates.auto_install = v))}
      />
    </Row>
  </Group>

  <Group title="Project">
    <Row label="Source code" description="github.com/medpar/baton">
      <Button icon="external" onclick={() => api.openUrl(REPO)}>Open</Button>
    </Row>
    <Row label="Release notes" description="What changed in each version.">
      <Button icon="external" onclick={() => api.openUrl(`${REPO}/releases`)}>Open</Button>
    </Row>
    <Row label="Report a problem" description="Include the log file from General → Files.">
      <Button icon="external" onclick={() => api.openUrl(`${REPO}/issues/new`)}>Open</Button>
    </Row>
  </Group>

  <p class="legal">Baton is open source under the MIT license. Logitech, Easy-Switch, NuPhy and Dell are trademarks of their owners.</p>
</Page>

<style>
  .about {
    display: flex;
    align-items: center;
    gap: 16px;
    margin-bottom: 24px;
  }
  .app {
    font-family: var(--font-display);
    font-size: 18px;
    font-weight: 650;
  }
  .ver {
    margin-top: 2px;
    color: var(--text-2);
  }
  .available {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 16px;
    background: var(--accent-soft);
    border-bottom: 1px solid var(--hairline);
  }
  .badge {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: var(--accent);
    color: #fff;
  }
  .av-text {
    flex: 1;
    min-width: 0;
  }
  .av-title {
    font-weight: 600;
  }
  .av-notes {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-2);
  }
  .legal {
    margin-top: 20px;
    font-size: 11.5px;
    color: var(--text-3);
    text-align: center;
  }
</style>
