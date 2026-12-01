<script lang="ts" module>
  // 20×20 stroke icons, drawn for Baton.
  const PATHS = {
    overview:
      '<rect x="3" y="3" width="6" height="6" rx="1.5"/><rect x="11" y="3" width="6" height="6" rx="1.5"/><rect x="3" y="11" width="6" height="6" rx="1.5"/><rect x="11" y="11" width="6" height="6" rx="1.5"/>',
    computers:
      '<rect x="2.5" y="3.5" width="9.5" height="7" rx="1.2"/><path d="M5 13.5h4.5M7.2 10.5v3"/><rect x="10.5" y="8" width="7" height="5" rx="1"/><path d="M9.5 15.5h9"/>',
    switching: '<path d="M4 7h11.5M12.5 4l3 3-3 3"/><path d="M16 13H4.5M7.5 10l-3 3 3 3"/>',
    keyboard:
      '<rect x="2.5" y="5" width="15" height="10" rx="2"/><path d="M5.5 8h.01M8.5 8h.01M11.5 8h.01M14.5 8h.01M6.5 12h7"/>',
    mouse: '<rect x="5.5" y="2.5" width="9" height="15" rx="4.5"/><path d="M10 5.5v3"/>',
    monitor: '<rect x="2.5" y="3.5" width="15" height="10" rx="1.5"/><path d="M7 17h6M10 13.5V17"/>',
    clipboard:
      '<rect x="4.5" y="4" width="11" height="13.5" rx="1.8"/><path d="M7.5 4v-.8c0-.4.3-.7.7-.7h3.6c.4 0 .7.3.7.7V4"/><path d="M7.5 9h5M7.5 12h5"/>',
    general: '<path d="M3 6h8M15 6h2M3 14h2M9 14h8"/><circle cx="13" cy="6" r="2"/><circle cx="7" cy="14" r="2"/>',
    updates:
      '<path d="M10 3v9M6.5 8.5 10 12l3.5-3.5"/><path d="M3.5 13.5V15a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-1.5"/>',
    laptop: '<rect x="4" y="4.5" width="12" height="8.5" rx="1.3"/><path d="M2.5 15.5h15"/>',
    desktop: '<rect x="2.5" y="3.5" width="15" height="10" rx="1.5"/><path d="M7 17h6M10 13.5V17"/>',
    check: '<path d="m4.5 10.5 3.5 3.5 7.5-8"/>',
    x: '<path d="M5.5 5.5l9 9M14.5 5.5l-9 9"/>',
    alert: '<path d="M10 3.2 17.6 16.5H2.4z"/><path d="M10 8.3v3.6M10 14.2v.01"/>',
    info: '<circle cx="10" cy="10" r="7.5"/><path d="M10 9v4.5M10 6.6v.01"/>',
    lock: '<rect x="4.5" y="9" width="11" height="8" rx="1.8"/><path d="M7 9V6.5a3 3 0 0 1 6 0V9"/>',
    unlock: '<rect x="4.5" y="9" width="11" height="8" rx="1.8"/><path d="M7 9V6.5a3 3 0 0 1 5.8-1.1"/>',
    pause: '<path d="M7.5 5v10M12.5 5v10"/>',
    play: '<path d="M7 4.8v10.4L15.5 10z"/>',
    external:
      '<path d="M8.5 4.5h-3a1 1 0 0 0-1 1v9a1 1 0 0 0 1 1h9a1 1 0 0 0 1-1v-3"/><path d="M11.5 3.5h5v5M16.5 3.5 9.5 10.5"/>',
    plus: '<path d="M10 4.5v11M4.5 10h11"/>',
    trash: '<path d="M4 6h12M8 6V4.5h4V6M6 6l.7 10.2c0 .5.5.8 1 .8h4.6c.5 0 1-.3 1-.8L14 6"/>',
    refresh: '<path d="M16 10a6 6 0 1 1-1.8-4.3"/><path d="M16.2 3.4v3.4h-3.4"/>',
    chevron: '<path d="m8 5 5 5-5 5"/>',
    arrow: '<path d="M4 10h12M11.5 5.5 16 10l-4.5 4.5"/>',
    network:
      '<path d="M3 8a10 10 0 0 1 14 0M5.5 10.8a6.5 6.5 0 0 1 9 0M8 13.5a3 3 0 0 1 4 0"/><path d="M10 16.2v.01"/>',
    folder:
      '<path d="M2.5 6A1.5 1.5 0 0 1 4 4.5h3.5l1.8 2H16A1.5 1.5 0 0 1 17.5 8v7a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 15z"/>',
    power: '<path d="M10 3v6"/><path d="M6.2 5.6a6 6 0 1 0 7.6 0"/>',
    terminal: '<rect x="2.5" y="4" width="15" height="12" rx="2"/><path d="m6 8.5 2.5 2-2.5 2M10.5 12.5H14"/>',
    cursor: '<path d="M5.5 3.5 15 9l-4.3 1.3L8.4 15z"/>',
    edge: '<path d="M16.5 3v14"/><path d="M4 6.5 12.2 10l-3.3 1L7.5 14.3z"/>',
    shield: '<path d="M10 2.8 16 5v4.6c0 3.7-2.6 6.2-6 7.6-3.4-1.4-6-3.9-6-7.6V5z"/>',
    copy:
      '<rect x="7" y="7" width="9.5" height="9.5" rx="1.6"/><path d="M13 7V5a1.5 1.5 0 0 0-1.5-1.5h-6A1.5 1.5 0 0 0 4 5v6a1.5 1.5 0 0 0 1.5 1.5H7"/>',
    grip: '<path d="M8 6h.01M12 6h.01M8 10h.01M12 10h.01M8 14h.01M12 14h.01"/>',
    battery: '<rect x="2.5" y="6" width="13" height="8" rx="2"/><path d="M17.5 8.6v2.8"/>',
    pencil: '<path d="M12.8 4.2 15.8 7.2 7.5 15.5H4.5v-3z"/>',
    sparkle: '<path d="M10 3v3M10 14v3M3 10h3M14 10h3M5.5 5.5l2 2M12.5 12.5l2 2M14.5 5.5l-2 2M7.5 12.5l-2 2"/>',
  } as const;

  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  let {
    name,
    size = 16,
    stroke = 1.6,
    class: klass = "",
    title,
  }: { name: IconName; size?: number; stroke?: number; class?: string; title?: string } = $props();
</script>

<svg
  class={`icon ${klass}`}
  width={size}
  height={size}
  viewBox="0 0 20 20"
  fill="none"
  stroke="currentColor"
  stroke-width={stroke}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden={title ? undefined : "true"}
  role={title ? "img" : undefined}
>
  {#if title}<title>{title}</title>{/if}
  {@html PATHS[name]}
</svg>

<style>
  .icon {
    flex: none;
    display: block;
  }
</style>
