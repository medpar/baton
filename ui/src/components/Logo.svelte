<script lang="ts">
  // An arrow crossing a screen edge: the pointer moving to the next computer.
  let { size = 26 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 28 28" aria-hidden="true">
  <defs>
    <linearGradient id="baton-logo-g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#4593ff" />
      <stop offset="1" stop-color="#0a57e0" />
    </linearGradient>
  </defs>
  <rect width="28" height="28" rx="7" fill="url(#baton-logo-g)" />
  <rect x="15.4" y="5.5" width="2" height="17" rx="1" fill="#fff" opacity="0.42" />
  <path d="M6.5 14h14.2" stroke="#fff" stroke-width="2.6" stroke-linecap="round" />
  <path d="M16.6 9.6 21 14l-4.4 4.4" fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" />
</svg>
