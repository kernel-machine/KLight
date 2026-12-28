<script lang="ts">
  // The profile wizard: makes the LED profile of a controller that has none,
  // by asking what the pads show while the engine sends them values. It only
  // collects answers; the engine builds, checks and saves the profile.
  import Icon from '../Icon.svelte';
  import { untrack } from 'svelte';
  import Dialog from '../Dialog.svelte';
  import { client, notify } from '../../lib/app.svelte';
  import { CommandFailed, LearnCancelled } from '../../lib/client';
  import { describeInputMessage } from '../../lib/show';
  import { saveUserProfile } from '../../lib/profilesApi';
  import {
    answer,
    buildDraft,
    LAST_VALUE,
    newWizardData,
    onReturnTo,
    paletteOf,
    ProbeSession,
    simpleLed,
    simpleLedMessage,
    stop,
    SWATCHES,
    TEST_COLORS,
    testable,
    valueProbe,
    wizardProfileId,
    type WizardKind,
    type WizardStep,
  } from '../../lib/profileWizard';
  import type { InputMessage, InputProfileInfo, ProfilePreviewState, ProfileProbe } from '../../lib/protocol';

  let {
    device,
    profiles,
    saved,
    onclose,
  }: {
    device: string;
    profiles: InputProfileInfo[];
    /** Called with the profile once it is saved, to select it. */
    saved: (info: InputProfileInfo) => void;
    onclose: () => void;
  } = $props();

  type Step = WizardStep;

  const session = new ProbeSession({ probe: (d, p) => client.profileProbe(d, p), probeEnd: (d) => client.profileProbeEnd(d) }, untrack(() => device));
  let step = $state<Step>('pad');
  let history = $state<Step[]>([]);
  let data = $state(newWizardData());
  let pad = $state<InputMessage | null>(null);
  let custom = $state('#ff8000');
  let busy = $state(false);
  let error = $state('');
  let learnAbort: AbortController | null = null;

  const id = $derived(wizardProfileId(data.name, profiles));
  const replaces = $derived(profiles.some((p) => p.origin === 'user' && p.id === id));
  const draft = $derived(buildDraft(data));

  function go(next: Step) {
    history = [...history, step];
    step = next;
    error = '';
  }
  function back() {
    const previous = history.at(-1);
    if (!previous) return;
    history = history.slice(0, -1);
    step = previous;
    error = '';
    const action = onReturnTo(previous);
    if (action === 'restart-scan') {
      data.scan = newWizardData().scan;
      probeValue(0);
    } else if (action === 'show-dim') tryColor('#ffffff', 'inactive');
    else if (action === 'end-test') session.end();
  }
  function close() {
    learnAbort?.abort();
    session.end();
    onclose();
  }
  // Closing the dialog any other way (navigating away) also gives the LEDs back.
  $effect(() => () => session.end());

  /** Waits for a control of this controller; null if cancelled or from another device. */
  async function learnControl(): Promise<InputMessage | null> {
    learnAbort = new AbortController();
    busy = true;
    try {
      const l = await client.learn({ signal: learnAbort.signal });
      if (l.device !== device) {
        error = `That was ${l.device}. Use ${device}.`;
        return null;
      }
      if (!testable(l.message)) {
        error = 'Use a pad or button that sends a note or a controller value.';
        return null;
      }
      return l.message;
    } catch (e) {
      if (!(e instanceof LearnCancelled)) throw e;
      if (e.reason !== 'cancelled') error = e.message;
      return null;
    } finally {
      busy = false;
      learnAbort = null;
    }
  }

  async function pickPad() {
    error = '';
    const m = await learnControl();
    if (m) {
      pad = m;
      go('type');
    }
  }

  // ---- What the pad shows. The engine builds the bytes; a refusal (a bad
  // template, say) is shown under the step.
  async function show(probe: ProfileProbe) {
    error = '';
    try {
      await session.send(probe);
    } catch (e) {
      error = e instanceof CommandFailed && e.error.kind === 'malformed' ? e.error.reason : e instanceof Error ? e.message : String(e);
    }
  }
  /** `message` as the profile being made would light it. */
  const preview = (message: InputMessage, state: ProfilePreviewState, color = '#ffffff') =>
    show({ type: 'preview', request: { draft, message, state, color } });

  // ---- Palette scan
  const probeValue = (value: number) => pad && show(valueProbe(pad, value));
  function choose(kind: WizardKind) {
    data.kind = kind;
    if (kind === 'palette') {
      data.scan = newWizardData().scan;
      go('scan');
      probeValue(0);
    } else go(kind === 'on_off' ? 'onoff' : 'sysex');
  }
  function after(next: Step) {
    session.end();
    go(next);
  }
  function reply(r: Parameters<typeof answer>[1]) {
    data.scan = answer(data.scan, r);
    if (data.scan.done) after('buttons');
    else probeValue(data.scan.next);
  }
  function stopHere() {
    data.scan = stop(data.scan);
    after('buttons');
  }
  function scanKey(e: KeyboardEvent) {
    if (step !== 'scan' || (e.target instanceof HTMLInputElement && e.target.type !== 'color')) return;
    if (e.key === 's' || e.key === 'S') reply({ type: 'same' });
    else if (e.key === 'o' || e.key === 'O') reply({ type: 'off' });
    else if (/^[1-9]$/.test(e.key)) reply({ type: 'color', hex: SWATCHES[Number(e.key) - 1].hex });
    else return;
    e.preventDefault();
  }

  // ---- SysEx
  const tryColor = (hex: string, state: ProfilePreviewState = 'active') => pad && preview(pad, state, hex);

  // ---- Single-color buttons
  async function addButton() {
    error = '';
    const m = await learnControl();
    const led = m && simpleLed(m, 127);
    if (!led) return;
    if (data.simple.some((s) => s.note === led.note && s.index === led.index)) error = `${describeInputMessage(m)} is already in the list.`;
    else data.simple = [...data.simple, led];
  }
  const tryButton = (i: number, on: boolean) => {
    const s = data.simple[i];
    const channel = pad?.type === 'midi_note' || pad?.type === 'midi_cc' ? pad.channel : 0;
    if (s) preview(simpleLedMessage(s, channel), on ? 'active' : 'dark');
  };

  // ---- Dim level
  let dimTimer: ReturnType<typeof setTimeout> | undefined;
  function dimmed() {
    clearTimeout(dimTimer);
    dimTimer = setTimeout(() => tryColor('#ffffff', 'inactive'), 120);
  }

  // ---- Save
  async function save() {
    busy = true;
    error = '';
    try {
      const info = await saveUserProfile(id, draft);
      session.end();
      notify(`Profile "${info.name}" saved`, 'info');
      saved(info);
      onclose();
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  const TITLES: Record<Step, string> = {
    pad: '1 · Pick a pad',
    type: '2 · What do the pads do?',
    scan: '3 · What does the pad show?',
    onoff: '3 · On and off',
    sysex: '3 · SysEx template',
    buttons: '4 · Buttons with a single color',
    dim: '5 · Dim level',
    save: 'Name and save',
  };
  const scanned = $derived(data.scan.answers.length);
  const found = $derived(paletteOf(data.scan));
</script>

<svelte:window onkeydown={scanKey} />

<Dialog title="New controller profile" subtitle="{device} · {TITLES[step]}" width={560} onclose={close}>
  {#if step === 'pad'}
    <p>Make sure <b>{device}</b> is connected. KLight will send values to one pad and ask what its LED shows.</p>
    <p class="muted">Press a pad that has a colored LED.</p>
    <div class="row"><button class="primary" disabled={busy} onclick={pickPad}>{busy ? 'Press a pad…' : 'Pick a pad'}</button>{#if busy}<button onclick={() => learnAbort?.abort()}>Cancel</button>{/if}</div>
  {:else if step === 'type'}
    <p>Pad: <b>{pad ? describeInputMessage(pad) : ''}</b></p>
    <div class="choices">
      <button onclick={() => choose('palette')}><b>My pads show colors</b><span class="muted">Each value gives another color (most controllers).</span></button>
      <button onclick={() => choose('on_off')}><b>My pads only turn on and off</b><span class="muted">A single color.</span></button>
      <button onclick={() => choose('sysex')}><b>Advanced: exact RGB with SysEx</b><span class="muted">You have the manufacturer's SysEx for a color.</span></button>
    </div>
  {:else if step === 'scan'}
    <p>Value <b class="big">{data.scan.next}</b> of {LAST_VALUE} is on the pad. What color is it?</p>
    <div class="swatches">
      {#each SWATCHES as s, i (s.hex)}
        <button class="swatch" style:--c={s.hex} title="{s.name} (key {i + 1})" onclick={() => reply({ type: 'color', hex: s.hex })}><i></i>{s.name}</button>
      {/each}
      <label class="swatch custom" title="Another color"><input type="color" bind:value={custom} /><button onclick={() => reply({ type: 'color', hex: custom })}>Use this color</button></label>
    </div>
    <div class="row">
      <button onclick={() => reply({ type: 'same' })} title="Key S">Same as the one before</button>
      <button onclick={() => reply({ type: 'off' })} title="Key O">Dark</button>
      <span class="grow"></span>
      <button disabled={!scanned} onclick={stopHere}>Stop here</button>
    </div>
    <p class="muted small">Keys: 1–9 the colors, S same, O dark. Many controllers repeat their colors after a while: stop when they do. {found.length} different {found.length === 1 ? 'color' : 'colors'} so far.</p>
  {:else if step === 'onoff'}
    <p>Which value turns the LED on, and which turns it off?</p>
    <div class="row">
      <label class="num">On <input type="number" min="0" max="127" bind:value={data.on} /></label>
      <button onclick={() => tryColor('#ffffff', 'active')}>Try on</button>
      <label class="num">Off <input type="number" min="0" max="127" bind:value={data.off} /></label>
      <button onclick={() => tryColor('#ffffff', 'dark')}>Try off</button>
    </div>
  {:else if step === 'sysex'}
    <label class="field">Template
      <input type="text" spellcheck="false" placeholder="F0 00 20 29 02 0C 03 03 {'{index}'} {'{r}'} {'{g}'} {'{b}'} F7" bind:value={data.template} />
    </label>
    <p class="muted small">Hex bytes from F0 to F7. <code>{'{index}'}</code> is the note or controller number; <code>{'{r}'}</code> <code>{'{g}'}</code> <code>{'{b}'}</code> are the color, scaled to the maximum below.</p>
    <label class="num">Maximum of r, g, b <input type="number" min="1" max="127" bind:value={data.max} /></label>
    <div class="row">
      {#each TEST_COLORS as s (s.hex)}<button class="swatch" style:--c={s.hex} disabled={!data.template.trim()} onclick={() => tryColor(s.hex)}><i></i>{s.name}</button>{/each}
      <button disabled={!data.template.trim()} onclick={() => tryColor('#000000', 'dark')}>Off</button>
    </div>
  {:else if step === 'buttons'}
    <p>Round buttons and other controls with a plain LED (no colors) can be added here. Skip this if there are none.</p>
    <ul class="list">
      {#each data.simple as s, i (`${s.note}:${s.index}`)}
        <li>
          <span class="grow">{s.note ? 'Note' : 'CC'} {s.index}</span>
          <label class="num">On <input type="number" min="0" max="127" bind:value={s.on} /></label>
          <button onclick={() => tryButton(i, true)}>On</button>
          <button onclick={() => tryButton(i, false)}>Off</button>
          <button aria-label="Remove" onclick={() => (data.simple = data.simple.filter((_, j) => j !== i))}><Icon name="x" /></button>
        </li>
      {/each}
    </ul>
    <div class="row"><button disabled={busy} onclick={addButton}>{busy ? 'Press the button…' : 'Add a button'}</button>{#if busy}<button onclick={() => learnAbort?.abort()}>Cancel</button>{/if}</div>
  {:else if step === 'dim'}
    <p>How bright should a pad be when its widget is off? The pad shows it now.</p>
    <div class="row">
      <input class="grow" type="range" min="0" max="1" step="0.05" bind:value={data.dim} oninput={dimmed} aria-label="Dim level" />
      <span class="num">{Math.round(data.dim * 100)}%</span>
      <button onclick={() => tryColor('#ffffff')}>Show full</button>
    </div>
    <p class="muted small">Controllers that show colors by value cannot always dim: then the nearest color is used.</p>
  {:else}
    <label class="field">Name
      <input type="text" bind:value={data.name} placeholder="My controller" maxlength="60" />
    </label>
    <p class="muted small">Saved as <code>{id}.toml</code> in your profiles. {#if replaces}It <b>replaces</b> your profile of that name.{/if}</p>
  {/if}
  {#if error}<div class="error" role="alert">{error}</div>{/if}

  {#snippet footer()}
    <button disabled={!history.length || busy} onclick={back}>Back</button>
    <span class="grow"></span>
    {#if step === 'onoff'}<button class="primary" onclick={() => after('save')}>Next</button>
    {:else if step === 'sysex'}<button class="primary" disabled={!data.template.trim()} onclick={() => after('buttons')}>Next</button>
    {:else if step === 'buttons'}<button class="primary" onclick={() => { session.end(); go('dim'); tryColor('#ffffff', 'inactive'); }}>Next</button>
    {:else if step === 'dim'}<button class="primary" onclick={() => after('save')}>Next</button>
    {:else if step === 'save'}<button class="primary" disabled={busy || !data.name.trim()} onclick={save}>Save profile</button>
    {/if}
    <button onclick={close}>Cancel</button>
  {/snippet}
</Dialog>

<style>
  p { margin: 0 0 8px; }
  .big { font-size: 22px; }
  .small { font-size: 12px; }
  .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin: 8px 0; }
  .grow { flex: 1; }
  .choices { display: flex; flex-direction: column; gap: 8px; }
  .choices button { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; padding: 10px 12px; text-align: left; }
  .swatches { display: flex; flex-wrap: wrap; gap: 6px; margin: 8px 0; }
  .swatch { display: inline-flex; align-items: center; gap: 6px; }
  .swatch i { display: inline-block; width: 14px; height: 14px; border-radius: 3px; background: var(--c); border: 1px solid var(--border); }
  .swatch.custom { gap: 4px; }
  .field { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 13px; }
  .field input { color: var(--text); }
  .num { display: inline-flex; align-items: center; gap: 6px; color: var(--muted); font-size: 13px; }
  .num input[type='number'] { width: 70px; }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .list li { display: flex; align-items: center; gap: 8px; }
  .error { margin-top: 8px; color: var(--danger-text); font-size: 13px; }
  code { font-size: 12px; }
</style>
