<script lang="ts">
  import Group from "../components/Group.svelte";
  import Page from "../components/Page.svelte";
  import Row from "../components/Row.svelte";
  import Slider from "../components/Slider.svelte";
  import Toggle from "../components/Toggle.svelte";
  import { app } from "../lib/store.svelte";

  const c = $derived(app.config!.clipboard);
</script>

<Page title="Clipboard" subtitle="Copy on one computer, paste on the other. The clipboard travels with you when you switch.">
  <Group note="Only sent to computers you paired, encrypted end to end, and only when something new was copied. Sharing and images apply to all your computers.">
    <Row label="Share the clipboard" description="Send what you copied to the computer you switch to.">
      <Toggle label="Share the clipboard" checked={c.enabled} onchange={(v) => app.setConfig((x) => (x.clipboard.enabled = v))} />
    </Row>
    <Row label="Include images" description="Screenshots and copied pictures, sent as PNG." disabled={!c.enabled}>
      <Toggle
        label="Include images"
        checked={c.images}
        disabled={!c.enabled}
        onchange={(v) => app.setConfig((x) => (x.clipboard.images = v))}
      />
    </Row>
    <Row label="Largest item" description="Bigger clipboard contents stay on this computer." disabled={!c.enabled}>
      <Slider
        label="Largest clipboard item"
        value={c.max_mb}
        min={1}
        max={128}
        step={1}
        format={(v) => `${v} MB`}
        disabled={!c.enabled}
        onchange={(v) => app.setConfig((x) => (x.clipboard.max_mb = v), 250)}
      />
    </Row>
  </Group>
</Page>
