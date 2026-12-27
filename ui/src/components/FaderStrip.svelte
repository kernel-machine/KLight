<script lang="ts">
  // One vertical channel fader with its labels, as in the Simple Desk and in
  // the scene editor.
  import Icon from './Icon.svelte';
  import ChannelIcon from './ChannelIcon.svelte';
  import type { Attribute } from '../lib/protocol';

  let {
    address,
    channel,
    attribute,
    value,
    label,
    subject = label,
    title,
    patched = true,
    alt = false,
    first = false,
    set = false,
    holder = undefined,
    scene = false,
    unset = false,
    paired = false,
    disabled = false,
    now = undefined,
    onchoose,
    oninput,
    onslideend,
    onentry,
    onrelease,
  }: {
    /** Top line: the DMX address. */
    address: string | number;
    channel: string;
    attribute: Attribute | null;
    value: number;
    /** Accessible name of the controls. */
    label: string;
    /** How the channel is named inside "Presets of …" and "Release …". */
    subject?: string;
    title: string;
    patched?: boolean;
    /** Alternate tint, to tell neighbouring fixtures apart. */
    alt?: boolean;
    /** First channel of its fixture. */
    first?: boolean;
    /** Set by hand: it can be released. */
    set?: boolean;
    /** The channel fader of the console holding it, if any. */
    holder?: { name: string; releasing: boolean };
    /** Set by a scene value. */
    scene?: boolean;
    /** Nothing sets it (default value). */
    unset?: boolean;
    /** Driven only because the other byte of its channel is set by hand. */
    paired?: boolean;
    disabled?: boolean;
    /** Value on the output right now, when shown. */
    now?: number | null;
    /** The channel has named ranges: opens their list. */
    onchoose?: (e: MouseEvent) => void;
    /** While the fader moves. */
    oninput: (value: number) => void;
    /** When the fader is let go. */
    onslideend?: (value: number) => void;
    /** A value typed in the number field. */
    onentry: (value: number) => void;
    onrelease: () => void;
  } = $props();

  const clamp = (text: string) => Math.max(0, Math.min(255, Math.round(Number(text) || 0)));
</script>

<div class="strip" class:set class:held={holder !== undefined} class:scene class:unset class:paired class:patched class:alt class:first title={holder ? `${title}
${holder.releasing ? 'Being released by' : 'Held by'} the console fader "${holder.name}"` : title}>
  {#if onchoose}
    <button class="head choose" title="Choose: {channel}" aria-label="Presets of {subject}" aria-haspopup="listbox" {disabled} onclick={onchoose}>
      {@render head()}
    </button>
  {:else}
    <div class="head">{@render head()}</div>
  {/if}
  <input
    class="fader"
    type="range"
    min="0"
    max="255"
    step="1"
    {value}
    {disabled}
    style:--p={value / 255}
    aria-label={label}
    oninput={(e) => oninput(Number(e.currentTarget.value))}
    onchange={(e) => onslideend?.(Number(e.currentTarget.value))}
  />
  <input
    class="num"
    type="number"
    min="0"
    max="255"
    {value}
    {disabled}
    aria-label="{label} value"
    onfocus={(e) => e.currentTarget.select()}
    onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
    onchange={(e) => onentry(clamp(e.currentTarget.value))}
  />
  {#if now !== undefined}
    <div class="now" class:differs={now !== null && now !== value} title="Value on the output now">{now ?? '—'}</div>
  {/if}
  {#if holder}
    <div class="holder" data-testid="channel-holder">VC: {holder.name}{holder.releasing ? ' ↓' : ''}</div>
  {/if}
  <button class="release" title="Release" aria-label="Release {subject}" disabled={!set} onclick={onrelease}><Icon name="release" /></button>
</div>

{#snippet head()}
  <span class="top">
    <span class="addr">{address}</span>
    {#if attribute !== null}<ChannelIcon {attribute} size={20} />{/if}
    {#if onchoose}<span class="caret">▾</span>{/if}
  </span>
  <span class="ch">{channel}</span>
{/snippet}

<style>
  /* Compact strip: address, icon and a two-line name on top (the whole header
     opens the presets), a long fader whose track fills up to the cap in the
     colour of the state, a large value that turns into a field when clicked,
     and a round Release badge under the value, always there, active only while it can release. */
  .strip { position: relative; display: flex; flex-direction: column; align-items: center; gap: 4px; padding-bottom: 6px; border-radius: var(--radius); background: var(--panel); border: 1px solid var(--border); min-width: 0; }
  .strip.patched { background: color-mix(in srgb, var(--accent) 8%, var(--panel)); }
  .strip.patched.alt { background: color-mix(in srgb, var(--ok) 8%, var(--panel)); }
  .strip.first { border-left: 3px solid var(--accent); }
  .strip.scene { border-color: var(--accent); }
  .strip.paired { border-style: dashed; border-color: var(--warn); }
  .strip.set { border-color: var(--warn); box-shadow: inset 0 0 0 1px var(--warn); }
  .strip.held { border-color: var(--accent); box-shadow: inset 0 0 0 1px var(--accent); }
  .strip.unset input { opacity: 0.55; }

  .head { display: grid; gap: 2px; justify-items: center; width: 100%; padding: 5px 2px; border: none; border-bottom: 1px solid var(--border); border-radius: var(--radius) var(--radius) 0 0; background: transparent; color: var(--text); font: inherit; }
  button.head { cursor: pointer; }
  button.head:hover:not(:disabled) { background: color-mix(in srgb, var(--accent) 15%, transparent); }
  button.head:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .top { display: inline-flex; align-items: center; justify-content: center; gap: 4px; min-height: 20px; }
  .addr { font-weight: 700; font-size: 13px; font-variant-numeric: tabular-nums; }
  .caret { font-size: 9px; color: var(--muted); margin-left: -2px; }
  .ch { width: 100%; font-size: 11px; line-height: 1.2; min-height: 2.4em; text-align: center; overflow: hidden; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }

  .fader { height: 150px; width: 38px; --cap-h: 22px; --ticks: 60%; }
  .set .fader { --fill: color-mix(in srgb, var(--warn) 80%, transparent); }
  .paired .fader { --fill: color-mix(in srgb, var(--warn) 45%, transparent); }
  .scene .fader { --fill: color-mix(in srgb, var(--accent) 70%, transparent); }
  .held .fader { --fill: var(--accent); }

  .num { width: 100%; padding: 2px 0; text-align: center; font-size: 16px; font-weight: 600; font-variant-numeric: tabular-nums; border: 1px solid transparent; background: transparent; cursor: text; -moz-appearance: textfield; appearance: textfield; }
  .num::-webkit-inner-spin-button, .num::-webkit-outer-spin-button { appearance: none; margin: 0; }
  .num:hover:not(:disabled) { border-color: var(--border); }
  .num:focus { border-color: var(--accent); background: var(--panel-2); }
  .unset .num { color: var(--muted); }
  .now { font-size: 11px; color: var(--muted); font-variant-numeric: tabular-nums; }
  .now.differs { color: var(--warn-text); font-weight: 700; }
  .holder { font-size: 11px; color: var(--accent-text); width: 100%; padding: 0 3px; text-align: center; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  /* Sits on the corner, partly outside the strip, so the fader keeps its length. */
  .release { flex: none; display: grid; place-items: center; width: 24px; height: 24px; padding: 0; border-radius: 50%; border: 1px solid var(--warn); background: var(--panel); color: var(--warn-text); font-size: 14px; line-height: 1; }
  .release:disabled { border-color: var(--border); color: var(--muted); opacity: 0.45; cursor: default; }
  .release:hover:not(:disabled) { background: color-mix(in srgb, var(--warn) 25%, var(--panel)); border-color: var(--warn); }
</style>
