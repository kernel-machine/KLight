<script lang="ts">
  // Dialog: how many faders a new bank has, over how many pages, their size
  // and mode and what they are bound to in order. The caller sends the command;
  // the core builds and names it.
  import { app } from '../lib/app.svelte';
  import { bankCapacity, channelChoices, fixtureChannelChoices } from '../lib/core';
  import FunctionPickerDialog from './FunctionPickerDialog.svelte';
  import type { FaderBankBinding, SliderMode } from '../lib/protocol';

  let {
    oncreate,
    onclose,
  }: {
    oncreate: (bank: { count: number; pages: number; width: number; height: number; mode: SliderMode; binding: FaderBankBinding }) => void;
    onclose: () => void;
  } = $props();

  /** Faders offered when the binding does not say how many. */
  const USUAL = 8;

  const show = $derived(app.s.show!);
  /** Fixtures and groups with a channel to bind to. */
  const fixtures = $derived(show.fixtures.filter((f) => fixtureChannelChoices(show, f.id).length));
  const groups = $derived(show.groups.filter((g) => channelChoices(show, g.id).length));

  let mode = $state<SliderMode>('Channel');
  let binding = $state<FaderBankBinding>({ type: 'none' });
  let count = $state(USUAL);
  let pages = $state(1);
  let width = $state(70);
  let height = $state(220);
  let picking = $state(false);

  const capacity = $derived(bankCapacity(show, binding));
  /** A field holds anything typed in it: the engine takes whole numbers only. */
  const whole = (n: number, from: number, to: number) => Number.isInteger(n) && n >= from && n <= to;
  const countValid = $derived(whole(count, 1, capacity));
  /** Every page has a fader at least. */
  const pagesValid = $derived(whole(pages, 1, count));
  const sizeValid = $derived(whole(width, 30, 1000) && whole(height, 30, 1000));
  const valid = $derived(countValid && pagesValid && sizeValid);

  /** Takes a binding, with as many faders as it has something for. */
  function bind(next: FaderBankBinding) {
    binding = next;
    const most = bankCapacity(show, next);
    count = next.type === 'none' ? Math.min(USUAL, most) : Math.max(1, most);
  }

  function setMode(next: SliderMode) {
    mode = next;
    bind({ type: 'none' });
  }

  function pickKind(type: string) {
    if (type === 'group') {
      const g = groups[0];
      const c = g && channelChoices(show, g.id)[0];
      if (g && c) bind({ type, group: g.id, attribute: c.attribute, index: c.index });
    } else if (type === 'fixture') {
      const f = fixtures[0];
      if (f) bind({ type, fixture: f.id, first_channel: 0 });
    } else if (type === 'functions') {
      picking = true;
    } else {
      bind({ type: 'none' });
    }
  }

  function pickGroup(id: number) {
    const c = channelChoices(show, id)[0];
    if (c) bind({ type: 'group', group: id, attribute: c.attribute, index: c.index });
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !picking && onclose()} />

<div class="backdrop" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog panel" role="dialog" aria-modal="true" aria-label="Fader bank">
    <h2>Fader bank</h2>
    <label>Mode <select aria-label="Faders mode" value={mode} onchange={(e) => setMode(e.currentTarget.value as SliderMode)}>
      <option>Channel</option><option>Playback</option><option>Submaster</option></select></label>

    <label>Bind to <select aria-label="Bind to" value={binding.type} onchange={(e) => { pickKind(e.currentTarget.value); e.currentTarget.value = binding.type; }}>
      <option value="none">Nothing yet</option>
      {#if mode === 'Channel'}
        <option value="group" disabled={!groups.length}>A channel of each light of a group</option>
        <option value="fixture" disabled={!fixtures.length}>Consecutive channels of a fixture</option>
      {:else}
        <option value="functions" disabled={!show.functions.length}>Functions, one per fader</option>
      {/if}
    </select></label>

    {#if binding.type === 'group'}
      {@const b = binding}
      {@const choices = channelChoices(show, b.group)}
      <label>Group <select aria-label="Group" value={b.group} onchange={(e) => pickGroup(Number(e.currentTarget.value))}>
        {#each groups as g (g.id)}<option value={g.id}>{g.name}</option>{/each}</select></label>
      <label>Channel <select aria-label="Channel" value="{b.attribute}:{b.index}" onchange={(e) => { const c = choices.find((c) => `${c.attribute}:${c.index}` === e.currentTarget.value); if (c) bind({ ...b, attribute: c.attribute, index: c.index }); }}>
        {#each choices as c (`${c.attribute}:${c.index}`)}<option value="{c.attribute}:{c.index}">{c.name}</option>{/each}</select></label>
    {:else if binding.type === 'fixture'}
      {@const b = binding}
      <label>Fixture <select aria-label="Fixture" value={b.fixture} onchange={(e) => bind({ ...b, fixture: Number(e.currentTarget.value), first_channel: 0 })}>
        {#each fixtures as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</select></label>
      <label>First channel <select aria-label="First channel" value={b.first_channel} onchange={(e) => bind({ ...b, first_channel: Number(e.currentTarget.value) })}>
        {#each fixtureChannelChoices(show, b.fixture) as c (c.channel)}<option value={c.channel}>{c.channel + 1}: {c.name}</option>{/each}</select></label>
    {:else if binding.type === 'functions'}
      <div class="row">
        <span class="grow muted">{binding.functions.map((id) => show.functions.find((f) => f.id === id)?.name ?? `#${id}`).join(', ')}</span>
        <button onclick={() => (picking = true)}>Choose functions…</button>
      </div>
    {/if}

    <div class="row">
      <label>Faders <input type="number" min="1" max={capacity} style="width:70px" bind:value={count} /></label>
      <label title="The faders are spread over the pages of the frame">Pages <input type="number" min="1" max={count} style="width:70px" bind:value={pages} /></label>
      <label>Fader width <input type="number" min="30" max="1000" step="10" style="width:80px" bind:value={width} /></label>
      <label>Fader height <input type="number" min="30" max="1000" step="10" style="width:80px" bind:value={height} /></label>
    </div>
    {#if !countValid}<p class="muted">Between 1 and {capacity} faders, a whole number.</p>
    {:else if !pagesValid}<p class="muted">Between 1 and {count} pages, a whole number.</p>
    {:else if !sizeValid}<p class="muted">A fader is 30 to 1000 wide and high, in whole numbers.</p>{/if}

    <div class="row end">
      <button onclick={onclose}>Cancel</button>
      <button class="primary" disabled={!valid} onclick={() => oncreate({ count, pages, width, height, mode, binding })}>Create bank</button>
    </div>
  </div>
</div>

{#if picking}
  <FunctionPickerDialog
    title="Functions of the faders"
    initial={null}
    ordering={{ title: 'Fader order', hint: 'Tick functions above; they appear here in the order of the faders.' }}
    empty="There are no functions yet."
    confirmLabel={(n) => `Use ${n} function${n === 1 ? '' : 's'}`}
    onconfirm={(functions) => { picking = false; bind({ type: 'functions', functions }); }}
    onclose={() => (picking = false)}
  />
{/if}

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: flex; align-items: center; justify-content: center; z-index: 40; }
  .dialog { width: min(460px, 94vw); max-height: 88vh; display: flex; flex-direction: column; gap: 10px; overflow: auto; }
  label { display: flex; flex-direction: column; gap: 4px; }
  .grow { flex: 1; }
  .end { justify-content: flex-end; }
</style>
