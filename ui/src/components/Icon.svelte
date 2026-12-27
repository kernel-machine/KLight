<script lang="ts">
  // The small action icons of the interface (remove, close, delete, folder,
  // rename, lock, settings, link), drawn like FunctionIcon and WidgetIcon:
  // 16 px stroke paths in the current color, the same on every system (no
  // emoji or text symbols). Decorative: the control carries the label.
  export type IconName = 'x' | 'trash' | 'folder' | 'folder-plus' | 'pencil' | 'lock' | 'gear' | 'link' | 'plus' | 'play' | 'copy' | 'arrow-up' | 'arrow-down' | 'undo' | 'redo' | 'release' | 'theme' | 'previous' | 'pause' | 'stop';

  let { name, size = 14 }: { name: IconName; size?: number } = $props();
</script>

<span class="ic" aria-hidden="true" style="width:{size}px; height:{size}px">
  <svg viewBox="0 0 16 16" width={size} height={size} fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
    {#if name === 'x'}
      <path d="M4 4l8 8M12 4l-8 8" />
    {:else if name === 'trash'}
      <path d="M2.5 4h11M6.5 4V2.5h3V4M4 4l.7 9.5h6.6L12 4M6.8 6.5v4.5M9.2 6.5v4.5" />
    {:else if name === 'folder'}
      <path d="M1.5 4a1 1 0 0 1 1-1h3.3l1.5 1.5h6.2a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z" />
    {:else if name === 'folder-plus'}
      <path d="M1.5 4a1 1 0 0 1 1-1h3.3l1.5 1.5h6.2a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z" />
      <path d="M8 7v4M6 9h4" />
    {:else if name === 'pencil'}
      <path d="M10.5 2.5l3 3-8 8H2.5v-3ZM9 4l3 3" />
    {:else if name === 'lock'}
      <rect x="3" y="7" width="10" height="7" rx="1.5" />
      <path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" />
    {:else if name === 'gear'}
      <circle cx="8" cy="8" r="2.2" />
      <path d="M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M3.4 12.6l1.4-1.4M11.2 4.8l1.4-1.4" />
    {:else if name === 'link'}
      <path d="M6.8 9.2a2.5 2.5 0 0 0 3.5 0l2.5-2.5a2.5 2.5 0 0 0-3.5-3.5l-.9.9M9.2 6.8a2.5 2.5 0 0 0-3.5 0L3.2 9.3a2.5 2.5 0 0 0 3.5 3.5l.9-.9" />
    {:else if name === 'copy'}
      <rect x="5" y="5" width="8.5" height="8.5" rx="1.5" />
      <path d="M11 5V3.5a1 1 0 0 0-1-1H3.5a1 1 0 0 0-1 1V10a1 1 0 0 0 1 1H5" />
    {:else if name === 'arrow-up'}
      <path d="M8 13V3M4 7l4-4 4 4" />
    {:else if name === 'arrow-down'}
      <path d="M8 3v10M4 9l4 4 4-4" />
    {:else if name === 'undo'}
      <path d="M5.5 2.5L2.5 5.5l3 3M2.5 5.5h7a4 4 0 0 1 0 8H6" />
    {:else if name === 'redo'}
      <path d="M10.5 2.5l3 3-3 3M13.5 5.5h-7a4 4 0 0 0 0 8H10" />
    {:else if name === 'release'}
      <path d="M3.2 6A5.2 5.2 0 1 1 2.8 8.8M3 2.5V6h3.5" />
    {:else if name === 'theme'}
      <circle cx="8" cy="8" r="5.8" />
      <path d="M8 2.2a5.8 5.8 0 0 1 0 11.6Z" fill="currentColor" />
    {:else if name === 'previous'}
      <path d="M11.5 3l-8 5 8 5Z" fill="currentColor" />
    {:else if name === 'pause'}
      <path d="M5.5 3.5v9M10.5 3.5v9" stroke-width="2.6" />
    {:else if name === 'stop'}
      <rect x="3.5" y="3.5" width="9" height="9" rx="0.5" fill="currentColor" />
    {:else if name === 'plus'}
      <path d="M8 3v10M3 8h10" />
    {:else}
      <path d="M4.5 3l8 5-8 5Z" fill="currentColor" />
    {/if}
  </svg>
</span>

<style>
  .ic { display: inline-flex; flex: none; line-height: 0; vertical-align: middle; }
</style>
