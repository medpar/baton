<script lang="ts">
  // The relay baton, in motion.
  let { size = 26 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="100 100 824 824" aria-hidden="true">
  <defs>
    <linearGradient id="baton-logo-bg" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#3543B8" />
      <stop offset="1" stop-color="#1B2168" />
    </linearGradient>
    <radialGradient id="baton-logo-glow" cx="0.32" cy="0.1" r="0.85">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.18" />
      <stop offset="0.65" stop-color="#FFFFFF" stop-opacity="0" />
    </radialGradient>
    <linearGradient id="baton-logo-body" x1="-290" y1="0" x2="290" y2="0" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#FFC93F" />
      <stop offset="0.5" stop-color="#FF8B3A" />
      <stop offset="1" stop-color="#FF4571" />
    </linearGradient>
    <linearGradient id="baton-logo-shade" x1="0" y1="-74" x2="0" y2="74" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.32" />
      <stop offset="0.38" stop-color="#FFFFFF" stop-opacity="0" />
      <stop offset="0.66" stop-color="#4A0620" stop-opacity="0" />
      <stop offset="1" stop-color="#4A0620" stop-opacity="0.32" />
    </linearGradient>
    <linearGradient id="baton-logo-inside" x1="0" y1="-74" x2="0" y2="74" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#6E0F33" />
      <stop offset="1" stop-color="#C62B58" />
    </linearGradient>
    <clipPath id="baton-logo-clip"><rect x="100" y="100" width="824" height="824" rx="186" /></clipPath>
  </defs>
  <rect x="100" y="100" width="824" height="824" rx="186" fill="url(#baton-logo-bg)" />
  <rect x="100" y="100" width="824" height="824" rx="186" fill="url(#baton-logo-glow)" />
  <g clip-path="url(#baton-logo-clip)">
    <g transform="translate(534 490) rotate(-35)">
      <g stroke="#FFFFFF" stroke-linecap="round" stroke-width="24">
        <line x1="-440" y1="-44" x2="-364" y2="-44" stroke-opacity="0.28" />
        <line x1="-486" y1="0" x2="-364" y2="0" stroke-opacity="0.46" />
        <line x1="-414" y1="44" x2="-364" y2="44" stroke-opacity="0.28" />
      </g>
      <path d="M -290 -74 H 290 A 37 74 0 0 1 290 74 H -290 A 37 74 0 0 1 -290 -74 Z" fill="url(#baton-logo-body)" />
      <path d="M -290 -74 H 290 A 37 74 0 0 1 290 74 H -290 A 37 74 0 0 1 -290 -74 Z" fill="url(#baton-logo-shade)" />
      <rect x="-250" y="-52" width="470" height="20" rx="10" fill="#FFFFFF" fill-opacity="0.38" />
      <ellipse cx="290" cy="0" rx="37" ry="74" fill="url(#baton-logo-inside)" />
      <ellipse cx="290" cy="0" rx="37" ry="74" fill="none" stroke="#FFD5E0" stroke-opacity="0.75" stroke-width="7" />
    </g>
  </g>
</svg>
