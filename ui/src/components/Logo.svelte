<script lang="ts">
  // The relay baton crossing the seam between two computers.
  let { size = 26 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="100 100 824 824" aria-hidden="true">
  <defs>
    <clipPath id="baton-logo-clip"><rect x="100" y="100" width="824" height="824" rx="186" /></clipPath>
    <linearGradient id="baton-logo-left" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#1D2452" />
      <stop offset="1" stop-color="#121736" />
    </linearGradient>
    <linearGradient id="baton-logo-right" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#3A4BB0" />
      <stop offset="1" stop-color="#26317A" />
    </linearGradient>
    <linearGradient id="baton-logo-baton" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" stop-color="#FFA21F" />
      <stop offset="1" stop-color="#FF3D6E" />
    </linearGradient>
  </defs>
  <g clip-path="url(#baton-logo-clip)">
    <rect x="100" y="100" width="412" height="824" fill="url(#baton-logo-left)" />
    <rect x="512" y="100" width="412" height="824" fill="url(#baton-logo-right)" />
  </g>
  <rect x="202" y="428" width="620" height="168" rx="84" transform="rotate(-34 512 512)" fill="url(#baton-logo-baton)" />
</svg>
