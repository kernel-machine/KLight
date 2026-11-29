<script lang="ts">
  // What a channel fader drives: a channel of a fixture, the same channel of a
  // group or a raw DMX address. The channels offered come from the core.
  import { app } from '../lib/app.svelte';
  import { channelChoices, fixtureChannelChoices } from '../lib/core';
  import type { ChannelBinding } from '../lib/protocol';

  let { value, onchange }: { value: ChannelBinding | null; onchange: (b: ChannelBinding | null) => void } = $props();

  const show = $derived(app.s.show!);
  /** Fixtures and groups with a channel to bind to: picking any other would do nothing. */
  const fixtures = $derived(show.fixtures.filter((f) => fixtureChannelChoices(show, f.id).length));
  const groups = $derived(show.groups.filter((g) => channelChoices(show, g.id).length));
  /** What a list offers: those, and the one bound now even if its channels are gone. */
  const offered = <T extends { id: number }>(all: T[], usable: T[], bound: number) => all.filter((x) => x.id === bound || usable.includes(x));

  /** The first binding of a kind: always one the engine accepts. */
  function first(type: string): ChannelBinding | null {
    if (type === 'fixture_channel') {
      const f = fixtures[0];
      const c = f && fixtureChannelChoices(show, f.id)[0];
      if (f && c) return { type, fixture: f.id, channel: c.channel };
    } else if (type === 'group_channel') {
      const g = groups[0];
      const c = g && channelChoices(show, g.id)[0];
      if (g && c) return { type, group: g.id, attribute: c.attribute, index: c.index };
    } else if (type === 'raw' && show.universes[0]) {
      return { type, universe: show.universes[0].id, address: 1 };
    }
    return null;
  }

  function pickFixture(id: number) {
    const c = fixtureChannelChoices(show, id)[0];
    if (c) onchange({ type: 'fixture_channel', fixture: id, channel: c.channel });
  }
  function pickGroup(id: number) {
    const c = channelChoices(show, id)[0];
    if (c) onchange({ type: 'group_channel', group: id, attribute: c.attribute, index: c.index });
  }
</script>

<label>Drives <select aria-label="Channel binding" value={value?.type ?? ''} onchange={(e) => onchange(first(e.currentTarget.value))}>
  <option value="">— nothing —</option>
  <option value="fixture_channel" disabled={!fixtures.length}>Channel of a fixture</option>
  <option value="group_channel" disabled={!groups.length}>Channel of a group</option>
  <option value="raw" disabled={!show.universes.length}>DMX address</option>
</select></label>

{#if value?.type === 'fixture_channel'}
  {@const choices = fixtureChannelChoices(show, value.fixture)}
  <label>Fixture <select aria-label="Fixture" value={value.fixture} onchange={(e) => pickFixture(Number(e.currentTarget.value))}>
    {#each offered(show.fixtures, fixtures, value.fixture) as f (f.id)}<option value={f.id}>{f.name}</option>{/each}</select></label>
  <label>Channel <select aria-label="Channel" value={value.channel} onchange={(e) => onchange({ ...value, channel: Number(e.currentTarget.value) })}>
    {#if !choices.some((c) => c.channel === value.channel)}<option value={value.channel} disabled>Channel {value.channel + 1} (missing)</option>{/if}
    {#each choices as c (c.channel)}<option value={c.channel}>{c.channel + 1}: {c.name}{c.wide ? ' (16-bit)' : ''}</option>{/each}</select></label>
{:else if value?.type === 'group_channel'}
  {@const choices = channelChoices(show, value.group)}
  {@const current = `${value.attribute}:${value.index}`}
  {@const members = show.groups.find((g) => g.id === value.group)?.members.length ?? 0}
  <label>Group <select aria-label="Group" value={value.group} onchange={(e) => pickGroup(Number(e.currentTarget.value))}>
    {#each offered(show.groups, groups, value.group) as g (g.id)}<option value={g.id}>{g.name}</option>{/each}</select></label>
  <label>Channel <select aria-label="Channel" value={current} onchange={(e) => { const c = choices.find((c) => `${c.attribute}:${c.index}` === e.currentTarget.value); if (c) onchange({ ...value, attribute: c.attribute, index: c.index }); }}>
    {#if !choices.some((c) => `${c.attribute}:${c.index}` === current)}<option value={current} disabled>{value.attribute} (missing)</option>{/if}
    {#each choices as c (`${c.attribute}:${c.index}`)}<option value="{c.attribute}:{c.index}">{c.name}{c.lights < members ? ` (${c.lights} of ${members} lights)` : ''}</option>{/each}</select></label>
{:else if value?.type === 'raw'}
  <label>Universe <select aria-label="Universe" value={value.universe} onchange={(e) => onchange({ ...value, universe: Number(e.currentTarget.value) })}>
    {#each show.universes as u (u.id)}<option value={u.id}>{u.id}: {u.name}</option>{/each}</select></label>
  <label>Address <input type="number" min="1" max="512" aria-label="DMX address" value={value.address} onchange={(e) => onchange({ ...value, address: Math.max(1, Math.min(512, Math.floor(Number(e.currentTarget.value)) || 1)) })} /></label>
{/if}

<style>
  label { display: flex; flex-direction: column; gap: 4px; }
</style>
