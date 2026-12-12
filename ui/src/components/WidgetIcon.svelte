<script lang="ts">
  // The mark in front of a kind of virtual console widget, in the design
  // toolbar: drawn like FunctionIcon (16 px, stroke), purely decorative since
  // the name of the widget is always next to it.
  export type WidgetIconKind =
    | 'button'
    | 'slider'
    | 'knob'
    | 'cue_list'
    | 'fader_bank'
    | 'animation'
    | 'position_pad'
    | 'focus_pad'
    | 'frame'
    | 'solo_frame'
    | 'frame_from_functions'
    | 'label'
    | 'clock';

  let { kind, size = 16 }: { kind: WidgetIconKind; size?: number } = $props();
</script>

<span class="wi" aria-hidden="true" style="width:{size}px; height:{size}px">
  <svg viewBox="0 0 16 16" width={size} height={size} fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
    {#if kind === 'button'}
      <rect x="2" y="4" width="12" height="8" rx="2.5" />
      <circle cx="8" cy="8" r="1" fill="currentColor" />
    {:else if kind === 'slider'}
      <path d="M8 1.5v13" />
      <rect x="5" y="8" width="6" height="3" rx="1" fill="currentColor" />
    {:else if kind === 'knob'}
      <circle cx="8" cy="8" r="5.5" />
      <path d="M8 8l2.8-2.8" />
    {:else if kind === 'cue_list'}
      <path d="M2.5 2.5l3 2-3 2Z" fill="currentColor" />
      <path d="M8 4.5h6M8 8.5h6M2.5 12.5h11.5" />
    {:else if kind === 'fader_bank'}
      <path d="M3.5 1.5v13M8 1.5v13M12.5 1.5v13" />
      <path d="M2 10h3M6.5 5h3M11 8h3" stroke-width="2.2" />
    {:else if kind === 'animation'}
      <path d="M8 8c-1.3-1.9-2.4-3-3.9-3a3 3 0 0 0 0 6c1.5 0 2.6-1.1 3.9-3s2.4-3 3.9-3a3 3 0 0 1 0 6c-1.5 0-2.6-1.1-3.9-3Z" />
    {:else if kind === 'position_pad'}
      <rect x="1.5" y="1.5" width="13" height="13" rx="2" />
      <path d="M8 4v8M4 8h8" stroke-width="1" opacity="0.6" />
      <circle cx="10.5" cy="5.5" r="1.6" fill="currentColor" />
    {:else if kind === 'focus_pad'}
      <rect x="1.5" y="1.5" width="13" height="13" rx="2" />
      <circle cx="8" cy="8" r="3" />
      <path d="M8 3.5v1.5M8 11v1.5M3.5 8H5M11 8h1.5" />
    {:else if kind === 'frame'}
      <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
      <path d="M1.5 5.5h13" />
    {:else if kind === 'solo_frame'}
      <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
      <path d="M1.5 5.5h13" />
      <circle cx="8" cy="9.5" r="2" />
      <circle cx="8" cy="9.5" r="0.6" fill="currentColor" />
    {:else if kind === 'frame_from_functions'}
      <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
      <path d="M1.5 5.5h13M8 7.5v4M6 9.5h4" />
    {:else if kind === 'label'}
      <path d="M3 3.5h10M8 3.5v9.5" />
    {:else}
      <circle cx="8" cy="8" r="6" />
      <path d="M8 4.5V8l2.5 1.5" />
    {/if}
  </svg>
</span>

<style>
  .wi { display: inline-flex; flex: none; line-height: 0; }
</style>
