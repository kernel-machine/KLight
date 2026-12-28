<script lang="ts">
  import Icon from '../Icon.svelte';
  import { untrack } from 'svelte';
  // Fixture editor (SPEC §13.1). The model, the checks and the helpers are the
  // core's (core.ts); this only edits a definition and asks to save it.
  import Dialog from '../Dialog.svelte';
  import ChannelIcon from '../ChannelIcon.svelte';
  import { app, run, notify } from '../../lib/app.svelte';
  import { defKey } from '../../lib/show';
  import {
    checkDefinition, capabilityPresets, definitionFromQxf, definitionToQxf, userDefinitionId, withFineChannel,
    withRepeatedHeads, withoutChannel, withoutModeChannel, withMovedModeChannel,
  } from '../../lib/core';
  import {
    ATTRIBUTES, CAPABILITY_TYPES, FIXTURE_KINDS, blankDefinition, capabilityKindOf, deleteUserDefinition, downloadText,
    hasErrors, issuesAt, saveUserDefinition, sourceLabel,
  } from '../../lib/fixtureEditor';
  import type { Capability, FixtureDefinition, LibraryEntry, Physical } from '../../lib/protocol';

  let { start = null, onclose, onsaved }: { start?: FixtureDefinition | null; onclose: () => void; onsaved?: () => void } = $props();

  type Tab = 'identity' | 'channels' | 'modes' | 'physical';
  let tab = $state<Tab>('identity');
  // The editor works on its own copy of where it starts from.
  let def = $state<FixtureDefinition>(untrack(() => (start ? structuredClone($state.snapshot(start)) : blankDefinition())));
  let channelIdx = $state(0);
  let modeIdx = $state(0);
  let library = $state<LibraryEntry[]>([]);
  let saving = $state(false);
  let repeatCopies = $state(4);
  let repeatGroup = $state<number[]>([]);

  const issues = $derived(checkDefinition(def));
  const blocked = $derived(hasErrors(issues));
  const key = $derived(defKey(def));
  const id = $derived(userDefinitionId(def.manufacturer, def.model));
  // "Start from a copy of": the library split by brand, then by model.
  let copyBrand = $state('');
  const brands = $derived([...new Set(library.map((e) => e.manufacturer))].sort((a, b) => a.localeCompare(b)));
  const brandModels = $derived(library.filter((e) => e.manufacturer === copyBrand).sort((a, b) => a.model.localeCompare(b.model)));
  const existing = $derived(library.find((e) => e.key === key));
  const showCopy = $derived(app.s.show?.definitions.find((d) => defKey(d) === key));
  const channel = $derived(def.channels[channelIdx]);
  const mode = $derived(def.modes[modeIdx]);
  const bad = (field: string) => issuesAt(issues, field).some((i) => i.severity === 'error');
  const warned = (field: string) => issuesAt(issues, field).some((i) => i.severity === 'warning');

  async function loadLibrary() {
    try {
      const r = await fetch('/api/library');
      library = r.ok ? ((await r.json()) as LibraryEntry[]) : [];
    } catch {
      library = [];
    }
  }
  $effect(() => {
    void loadLibrary();
  });

  function replace(next: FixtureDefinition) {
    def = next;
    channelIdx = Math.min(channelIdx, Math.max(0, def.channels.length - 1));
    modeIdx = Math.min(modeIdx, Math.max(0, def.modes.length - 1));
  }
  function attempt(f: () => void) {
    try {
      f();
    } catch (e) {
      notify(String(e instanceof Error ? e.message : e), 'error');
    }
  }

  // ---- start points
  async function copyOf(k: string) {
    if (!k) return;
    const r = await fetch(`/api/library/definition?key=${encodeURIComponent(k)}`);
    if (r.ok) replace((await r.json()) as FixtureDefinition);
    else notify('Definition not available', 'error');
  }
  async function importQxf(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    attempt(async () => replace(definitionFromQxf(await file.text())));
  }

  // ---- channels
  function addChannel() {
    def.channels.push({ name: `Channel ${def.channels.length + 1}`, attribute: 'Other', byte: 'Coarse', default: 0, capabilities: [] });
    channelIdx = def.channels.length - 1;
  }
  function addFine() {
    attempt(() => {
      const r = withFineChannel($state.snapshot(def), channelIdx, def.modes[modeIdx]?.channels.includes(channelIdx) ? modeIdx : null);
      replace(r.definition);
      channelIdx = r.channel;
    });
  }
  function removeChannel() {
    attempt(() => replace(withoutChannel($state.snapshot(def), channelIdx)));
  }
  function addCapability() {
    if (!channel) return;
    const last = channel.capabilities.at(-1);
    const min = last ? Math.min(255, last.max + 1) : 0;
    channel.capabilities.push({ min, max: 255, name: '', kind: { type: 'Generic' } });
  }
  function applyPreset(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    const preset = channel && capabilityPresets(channel.attribute).find((p) => p.id === select.value);
    select.value = '';
    if (preset && channel) channel.capabilities = structuredClone(preset.capabilities);
  }
  function setKind(cap: Capability, type: Capability['kind']['type']) {
    cap.kind = capabilityKindOf(type);
  }
  const hex = (c: { r: number; g: number; b: number }) => `#${[c.r, c.g, c.b].map((v) => v.toString(16).padStart(2, '0')).join('')}`;
  const rgb = (h: string) => ({ r: parseInt(h.slice(1, 3), 16), g: parseInt(h.slice(3, 5), 16), b: parseInt(h.slice(5, 7), 16) });
  const capColor = (c: Capability) => (c.kind.type === 'Color' ? hex(c.kind.color) : c.kind.type === 'ShutterClosed' ? '#000' : 'var(--panel-2)');

  // ---- modes
  function addMode() {
    def.modes.push({ name: `Mode ${def.modes.length + 1}`, channels: [], heads: [], physical: null });
    modeIdx = def.modes.length - 1;
  }
  function removeMode() {
    def.modes.splice(modeIdx, 1);
    modeIdx = Math.max(0, modeIdx - 1);
  }
  function addToMode(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    const raw = select.value;
    select.value = '';
    const c = Number(raw);
    if (mode && raw !== '' && Number.isInteger(c) && !mode.channels.includes(c)) mode.channels.push(c);
  }
  const move = (from: number, to: number) => attempt(() => replace(withMovedModeChannel($state.snapshot(def), modeIdx, from, to)));
  const takeOut = (pos: number) => attempt(() => replace(withoutModeChannel($state.snapshot(def), modeIdx, pos)));
  function repeatAsHeads() {
    attempt(() => {
      const group = repeatGroup.map((pos) => mode?.channels[pos]).filter((c): c is number => c !== undefined);
      replace(withRepeatedHeads($state.snapshot(def), modeIdx, group, repeatCopies));
      repeatGroup = [];
    });
  }
  function overridePhysical(on: boolean) {
    if (mode) mode.physical = on ? { ...def.physical } : null;
  }
  const headOf = (pos: number) => mode?.heads.findIndex((h) => h.channels.includes(pos)) ?? -1;

  // ---- save, export, delete
  async function save() {
    if (blocked || !id) return;
    saving = true;
    const r = await saveUserDefinition(id, $state.snapshot(def));
    saving = false;
    if (!r.ok) {
      notify(r.error, 'error');
      return;
    }
    for (const w of r.warnings.slice(0, 3)) notify(`${w.field}: ${w.message}`, 'warning');
    notify(`Saved ${def.manufacturer} ${def.model}`, 'info');
    await loadLibrary();
    onsaved?.();
  }
  async function remove() {
    const uid = id && existing?.source === 'user' ? id : null;
    if (!uid) return;
    const error = await deleteUserDefinition(uid);
    if (error) notify(error, 'error');
    else {
      notify('Deleted. A definition from another source with the same name is back, if there was one.', 'info');
      await loadLibrary();
      onsaved?.();
    }
  }
  function exportQxf() {
    attempt(() => downloadText(`${id ?? 'fixture'}.qxf`, definitionToQxf($state.snapshot(def))));
  }
  async function updateShowCopy() {
    if (blocked) return;
    if (await run({ type: 'import_definition', definition: $state.snapshot(def) })) notify("This show's copy is updated (one undo step)", 'info');
  }

  /** Clicking an issue goes to the place it is about. */
  function goTo(field: string) {
    const c = /^channels\[(\d+)\]/.exec(field);
    const m = /^modes\[(\d+)\]/.exec(field);
    if (c) {
      channelIdx = Number(c[1]);
      tab = 'channels';
    } else if (m) {
      modeIdx = Number(m[1]);
      tab = 'modes';
    } else tab = field.startsWith('physical') ? 'physical' : 'identity';
  }
  const physicalFields: [keyof Physical, string][] = [
    ['pan_max_deg', 'Pan range (°)'], ['tilt_max_deg', 'Tilt range (°)'], ['zoom_min_deg', 'Zoom, narrowest beam (°)'],
    ['zoom_max_deg', 'Zoom, widest beam (°)'], ['width_mm', 'Width (mm)'], ['height_mm', 'Height (mm)'], ['depth_mm', 'Depth (mm)'],
  ];
  const hint = (field: string) => issuesAt(issues, `physical.${field}`)[0]?.message;
</script>

<Dialog title="Fixture editor" subtitle={existing ? `${key} · ${sourceLabel(existing.source)}` : 'New definition'} width={880} {onclose}>
  <div class="fx-seg" role="tablist">
    {#each ['identity', 'channels', 'modes', 'physical'] as t (t)}
      <button role="tab" aria-selected={tab === t} class:active={tab === t} onclick={() => (tab = t as Tab)}>{t[0]!.toUpperCase() + t.slice(1)}</button>
    {/each}
  </div>

  {#if tab === 'identity'}
    <div class="col section">
      <div class="row">
        <label class="fx-field"><span>Manufacturer</span><input class:invalid={bad('manufacturer')} bind:value={def.manufacturer} /></label>
        <label class="fx-field"><span>Model</span><input class:invalid={bad('model')} bind:value={def.model} /></label>
        <label class="fx-field"><span>Kind</span><select bind:value={def.kind}>{#each FIXTURE_KINDS as k (k)}<option>{k}</option>{/each}</select></label>
      </div>
      <div class="row">
        <span class="muted">Start from</span>
        <button onclick={() => replace(blankDefinition())}>Blank</button>
        <select aria-label="Brand to copy from" bind:value={copyBrand}>
          <option value="">A copy of… (brand)</option>
          {#each brands as b (b)}<option value={b}>{b}</option>{/each}
        </select>
        <select aria-label="Model to copy" disabled={!copyBrand} onchange={(e) => { void copyOf(e.currentTarget.value); e.currentTarget.value = ''; copyBrand = ''; }}>
          <option value="">Model…</option>
          {#each brandModels as e (e.key)}<option value={e.key}>{e.model} ({sourceLabel(e.source)})</option>{/each}
        </select>
        <label class="file">Import a .qxf… <input type="file" accept=".qxf,.xml" onchange={importQxf} hidden /></label>
      </div>
      {#if existing && existing.source !== 'user'}
        <span class="fx-hint">A definition with this name already exists ({sourceLabel(existing.source)}). Saving makes your own copy that wins over it; the original stays untouched and deleting your copy brings it back.</span>
      {/if}
    </div>
  {:else if tab === 'channels'}
    <div class="two section">
      <div class="col">
        <ul class="list picker" aria-label="Channels">
          {#each def.channels as c, i (i)}
            <li><button class:active={i === channelIdx} class:invalid={bad(`channels[${i}]`)} onclick={() => (channelIdx = i)}><ChannelIcon attribute={c.attribute} /> {c.name || '(no name)'}{c.byte === 'Fine' ? ' (fine)' : ''} <span class="muted">{c.attribute}</span></button></li>
          {/each}
        </ul>
        <button onclick={addChannel}>Add channel</button>
      </div>
      {#if channel}
        <div class="col">
          <div class="row">
            <label class="fx-field"><span>Name</span><input class:invalid={bad(`channels[${channelIdx}].name`)} bind:value={channel.name} /></label>
            <label class="fx-field"><span>Attribute</span><select bind:value={channel.attribute}>{#each ATTRIBUTES as a (a)}<option>{a}</option>{/each}</select></label>
            <label class="fx-field"><span>Byte</span><select bind:value={channel.byte}><option>Coarse</option><option>Fine</option></select></label>
            <label class="fx-field"><span>Default</span><input type="number" min="0" max="255" bind:value={channel.default} style="width:80px" /></label>
          </div>
          <div class="row">
            <button onclick={addFine} disabled={channel.byte === 'Fine'}>Add its fine channel</button>
            <button onclick={removeChannel}>Remove channel</button>
            {#if capabilityPresets(channel.attribute).length}
              <select aria-label="Preset" onchange={applyPreset}>
                <option value="">Preset…</option>
                {#each capabilityPresets(channel.attribute) as p (p.id)}<option value={p.id}>{p.label}</option>{/each}
              </select>
            {/if}
          </div>
          <div class="bar" aria-label="Capability ranges" class:invalid={bad(`channels[${channelIdx}].capabilities`)}>
            {#each channel.capabilities as c, j (j)}
              {#if c.min <= c.max}<span style:left={`${(c.min / 256) * 100}%`} style:width={`${((c.max - c.min + 1) / 256) * 100}%`} style:background={capColor(c)} title={`${c.min}–${c.max} ${c.name}`}></span>{/if}
            {/each}
          </div>
          {#each channel.capabilities as c, j (j)}
            <div class="row cap" class:invalid={bad(`channels[${channelIdx}].capabilities[${j}]`)} class:warn={warned(`channels[${channelIdx}].capabilities[${j}]`)}>
              <input type="number" min="0" max="255" bind:value={c.min} aria-label="From" style="width:64px" />–<input type="number" min="0" max="255" bind:value={c.max} aria-label="To" style="width:64px" />
              <input bind:value={c.name} placeholder="Name" aria-label="Capability name" />
              <select value={c.kind.type} onchange={(e) => setKind(c, e.currentTarget.value as Capability['kind']['type'])} aria-label="Type">{#each CAPABILITY_TYPES as t (t)}<option>{t}</option>{/each}</select>
              {#if c.kind.type === 'Color'}
                <input type="color" value={hex(c.kind.color)} oninput={(e) => c.kind.type === 'Color' && (c.kind.color = rgb(e.currentTarget.value))} aria-label="Color" />
                <label class="row"><input type="checkbox" checked={c.kind.color2 !== null} onchange={(e) => c.kind.type === 'Color' && (c.kind.color2 = e.currentTarget.checked ? { ...c.kind.color } : null)} />split</label>
                {#if c.kind.color2}<input type="color" value={hex(c.kind.color2)} oninput={(e) => c.kind.type === 'Color' && (c.kind.color2 = rgb(e.currentTarget.value))} aria-label="Second color" />{/if}
              {:else if c.kind.type === 'Strobe'}
                <input type="number" step="0.1" min="0" value={c.kind.hz_min} oninput={(e) => c.kind.type === 'Strobe' && (c.kind.hz_min = e.currentTarget.value === '' ? null : Number(e.currentTarget.value))} aria-label="Hz from" style="width:64px" />–<input type="number" step="0.1" min="0" value={c.kind.hz_max} oninput={(e) => c.kind.type === 'Strobe' && (c.kind.hz_max = e.currentTarget.value === '' ? null : Number(e.currentTarget.value))} aria-label="Hz to" style="width:64px" /> Hz
              {:else if c.kind.type === 'Dimmer'}
                <label class="row" title="The range goes from 100% at its start down to 0% at its end"><input type="checkbox" checked={c.kind.reversed} onchange={(e) => c.kind.type === 'Dimmer' && (c.kind.reversed = e.currentTarget.checked)} />100% → 0%</label>
              {:else if c.kind.type === 'Service'}
                <select bind:value={c.kind.action} aria-label="Action"><option>LampOn</option><option>LampOff</option><option>Reset</option><option>Other</option></select>
              {/if}
              <button aria-label="Remove range" onclick={() => channel.capabilities.splice(j, 1)}><Icon name="x" /></button>
            </div>
          {/each}
          <button onclick={addCapability}>Add range</button>
        </div>
      {/if}
    </div>
  {:else if tab === 'modes'}
    <div class="col section">
      <div class="row">
        <select bind:value={modeIdx} aria-label="Mode">{#each def.modes as m, i (i)}<option value={i}>{m.name || '(no name)'}</option>{/each}</select>
        <button onclick={addMode}>Add mode</button>
        <button onclick={removeMode} disabled={def.modes.length < 2}>Remove mode</button>
        {#if mode}<span class="badge" class:danger={mode.channels.length > 512}>{mode.channels.length} / 512 channels</span>{/if}
      </div>
      {#if mode}
        <label class="fx-field"><span>Name</span><input class:invalid={bad(`modes[${modeIdx}].name`)} bind:value={mode.name} /></label>
        <ol class="list order" aria-label="Channel order">
          {#each mode.channels as c, pos (pos)}
            <li class="row" class:invalid={bad(`modes[${modeIdx}].channels[${pos}]`)}>
              <span class="num">{pos + 1}</span>
              {#if def.channels[c]}<ChannelIcon attribute={def.channels[c].attribute} />{/if}
              <span class="grow">{def.channels[c]?.name ?? `(missing ${c})`}</span>
              {#if headOf(pos) >= 0}<span class="badge">head {headOf(pos) + 1}</span>{/if}
              <button aria-label="Move up" disabled={pos === 0} onclick={() => move(pos, pos - 1)}>↑</button>
              <button aria-label="Move down" disabled={pos === mode.channels.length - 1} onclick={() => move(pos, pos + 1)}>↓</button>
              <button aria-label="Take out of the mode" onclick={() => takeOut(pos)}><Icon name="x" /></button>
            </li>
          {/each}
        </ol>
        <select aria-label="Add a channel to the mode" onchange={addToMode}>
          <option value="">Add a channel…</option>
          {#each def.channels as c, i (i)}{#if !mode.channels.includes(i)}<option value={i}>{c.name}</option>{/if}{/each}
        </select>
        <fieldset class="col">
          <legend>Heads ({mode.heads.length})</legend>
          <span class="fx-hint">Repeat the ticked channels as N heads (pixel bars): each copy becomes a head.</span>
          <div class="row">
            {#each mode.channels as c, pos (pos)}
              <label class="row"><input type="checkbox" checked={repeatGroup.includes(pos)} onchange={(e) => (repeatGroup = e.currentTarget.checked ? [...repeatGroup, pos] : repeatGroup.filter((p) => p !== pos))} />{def.channels[c]?.name}</label>
            {/each}
          </div>
          <div class="row">
            <label>Copies <input type="number" min="1" max="512" bind:value={repeatCopies} style="width:70px" /></label>
            <button disabled={!repeatGroup.length} onclick={repeatAsHeads}>Repeat as heads</button>
            <button disabled={!mode.heads.length} onclick={() => (mode.heads = [])}>Clear heads</button>
          </div>
        </fieldset>
        <label class="row"><input type="checkbox" checked={mode.physical !== null} onchange={(e) => overridePhysical(e.currentTarget.checked)} /> This mode has its own physical data (pan/tilt, zoom, size)</label>
        {#if mode.physical}
          <div class="phys">
            {#each physicalFields as [f, label] (f)}
              <label class="fx-field"><span>{label}</span><input type="number" min="0" step="any" bind:value={mode.physical[f]} /></label>
            {/each}
          </div>
        {/if}
      {/if}
    </div>
  {:else}
    <div class="phys section">
      {#each physicalFields as [f, label] (f)}
        <label class="fx-field"><span>{label}</span><input type="number" min="0" step="any" class:warn={warned(`physical.${f}`)} bind:value={def.physical[f]} />{#if hint(f)}<span class="fx-hint">{hint(f)}</span>{/if}</label>
      {/each}
    </div>
  {/if}

  <ul class="issues" aria-label="Problems">
    {#each issues as i, n (n)}
      <li><button class={i.severity === 'error' ? 'badge danger' : 'badge warn'} onclick={() => goTo(i.field)}>{i.severity}</button> <span class="muted">{i.field}</span> {i.message}</li>
    {:else}
      <li class="muted">No problems found.</li>
    {/each}
  </ul>

  {#snippet footer()}
    <div class="row foot">
      <button onclick={exportQxf} disabled={blocked}>Export .qxf</button>
      <span class="fx-hint grow">To share it, send the .qxf to QLC+ (github.com/mcallegari/qlcplus, <code>resources/fixtures</code>).</span>
      {#if showCopy}<button onclick={updateShowCopy} disabled={blocked} title="The show keeps its own copy of each definition; this replaces it with this one.">Update this show's copy</button>{/if}
      {#if existing?.source === 'user'}<button onclick={remove}>Delete my copy</button>{/if}
      <button class="primary" disabled={blocked || !id || saving} onclick={save}>Save</button>
    </div>
  {/snippet}
</Dialog>

<style>
  /* The tab bar must never shrink away (it has overflow: hidden) and stays in view while the body scrolls. */
  :global(.fx-seg[role='tablist']) { flex: none; position: sticky; top: -14px; z-index: 1; background: var(--panel); }
  .section { margin-top: 12px; }
  .two { display: grid; grid-template-columns: minmax(180px, 240px) 1fr; gap: 12px; }
  /* flex: none keeps the dialog body (not the list) in charge of shrinking and scrolling. */
  .list { list-style: none; margin: 0; padding: 0; max-height: 300px; overflow: auto; display: flex; flex: none; flex-direction: column; gap: 2px; }
  .list button { text-align: left; }
  .picker button { width: 100%; }
  .order { max-height: none; overflow: visible; }
  .order .row { flex-wrap: nowrap; align-items: center; }
  .order .row button { flex: none; width: auto; }
  .list button.active { background: var(--accent); border-color: var(--accent); color: var(--on-fill); }
  .invalid, input.invalid { outline: 1px solid var(--danger); }
  .warn { outline: 1px solid var(--warn); }
  .bar { position: relative; height: 18px; background: var(--panel); border: 1px solid var(--border); border-radius: var(--radius); }
  .bar span { position: absolute; top: 0; bottom: 0; border-right: 1px solid var(--border); box-sizing: border-box; }
  .cap input:not([type]) { flex: 1; min-width: 100px; }
  .phys { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 12px; }
  .issues { list-style: none; padding: 0; margin: 12px 0 0; max-height: 130px; overflow: auto; font-size: 13px; display: flex; flex-direction: column; gap: 3px; }
  .num { width: 32px; color: var(--muted); font-variant-numeric: tabular-nums; }
  .grow { flex: 1; }
  .file { cursor: pointer; padding: 4px 10px; border: 1px solid var(--border); border-radius: var(--radius); }
  fieldset { border: 1px solid var(--border); border-radius: var(--radius); }
  .foot { width: 100%; }
</style>
