<script lang="ts">
  // Blackout, tempo and grand master: always reachable.
  import { app, client, notify, run } from '../lib/app.svelte';
  import { enterDesignMode } from '../lib/designMode';
  import { askText } from '../lib/dialogs.svelte';
  import { createBeatLamp } from '../lib/beatLamp.svelte';
  import { syncState } from '../lib/core';
  import { commitSandbox, discardSandbox, enterSandbox, followLive } from '../lib/sandboxActions';

  const rt = $derived(app.s.runtime?.state);
  const disabled = $derived(app.s.connection !== 'connected' || app.s.permission === 'read_only');
  const beat = createBeatLamp();
  const sync = $derived(rt ? syncState(rt.tempo) : 'Off');

  const sb = $derived(app.sandbox);
  const full = $derived(app.s.permission === 'full');
  // The engine keeps the live in Show mode while a sandbox is open.
  const modeLocked = $derived(sb.other && rt?.mode === 'Show');

  async function toggleMode() {
    if (!rt) return;
    if (rt.mode === 'Show') {
      await enterDesignMode(
        (command) => client.command(command),
        () => askText('Design mode', { label: 'PIN', secret: true }),
      ).catch((e: Error) => notify(e.message, 'error'));
    } else {
      await run({ type: 'set_mode', mode: 'Show', pin: null });
    }
  }
</script>

<aside class="master" aria-label="Master controls">
  <button
    class="mode"
    class:show={rt?.mode === 'Show'}
    disabled={disabled || modeLocked}
    title={sb.mine ? 'Edit or test in the sandbox: the lights are not touched' : modeLocked ? 'A sandbox is open' : ''}
    onclick={toggleMode}
  >
    {rt?.mode === 'Show' ? (sb.mine ? 'Test' : 'SHOW mode') : sb.mine ? 'Edit' : 'Design mode'}
  </button>
  {#if sb.mine}
    <div class="sandbox" role="group" aria-label="Sandbox">
      <span class="tag">SANDBOX · {sb.edits} edit{sb.edits === 1 ? '' : 's'}</span>
      <button class="primary" disabled={disabled || sb.committing || sb.edits === 0} title="Hand the edits over to the live show, as one undo step" onclick={commitSandbox}>
        {sb.committing ? 'Committing…' : 'Commit'}
      </button>
      <button disabled={disabled || sb.committing} title="Close the sandbox leaving the live show as it was" onclick={() => discardSandbox(sb.edits)}>Discard</button>
      <button
        disabled={disabled || sb.detached.length === 0}
        title="What you played in the sandbox takes the state it has on the live and follows the live again"
        onclick={() => followLive(null)}
      >Follow live{sb.detached.length ? ` (${sb.detached.length})` : ''}</button>
    </div>
  {:else}
    <!-- Always there, so the bar stays still when the mode changes. -->
    <button
      class="enter"
      disabled={disabled || rt?.mode !== 'Show' || !full || sb.open}
      title={sb.open
        ? 'A sandbox is already open'
        : rt?.mode !== 'Show'
          ? 'Switch to Show mode first: in Design mode you edit the live show itself'
          : 'Edit during the show without touching the lights'}
      onclick={() => enterSandbox()}
    >
      Sandbox
    </button>
  {/if}
  <button
    class="blackout"
    class:on={rt?.blackout}
    aria-pressed={rt?.blackout ?? false}
    {disabled}
    onclick={() => run({ type: 'set_blackout', on: !rt?.blackout })}
  >
    {rt?.blackout ? 'BLACKOUT ON' : 'Blackout'}
  </button>
  <button class="tap" class:beat={beat.on} class:down={beat.on && beat.down} {disabled} onclick={() => run({ type: 'tap_tempo' })}>
    Tap
    <span class="bpm">{rt ? rt.tempo.bpm.toFixed(1) : '--'} BPM</span>
  </button>
  <!-- There as long as an external source is chosen, so the bar stays still when a tap suspends it. -->
  {#if sync !== 'Off'}
    <button
      class="sync"
      class:suspended={sync === 'Suspended'}
      disabled={disabled || sync !== 'Suspended'}
      title={sync === 'Suspended' ? 'Follow the tempo source again' : 'The tempo source drives the clock'}
      onclick={() => run({ type: 'resume_sync' })}
    >
      Sync
    </button>
  {/if}
  <button
    {disabled}
    title={sb.mine ? 'Stops everything in the sandbox only: the stage plays on' : ''}
    onclick={() => run({ type: 'stop_all' })}
  >{sb.mine ? 'Stop all (sandbox)' : 'Stop all'}</button>
  <label class="gm">
    <span class="val">{Math.round((rt?.grand_master ?? 1) * 100)}%</span>
    <input
      class="fader"
      style:--p={rt?.grand_master ?? 1}
      style:--fill="var(--accent)"
      style:--ticks="60%"
      type="range"
      min="0"
      max="1"
      step="0.005"
      aria-label="Grand master"
      value={rt?.grand_master ?? 1}
      {disabled}
      oninput={(e) => run({ type: 'set_grand_master', level: Number(e.currentTarget.value) })}
    />
    <span class="title">GM</span>
  </label>
</aside>

<style>
  .master { display: flex; flex-direction: column; gap: 8px; padding: 10px 8px; width: 112px; background: var(--chassis); border-left: 1px solid var(--border); min-height: 0; }
  .master button { width: 100%; padding: 10px 4px; font-weight: 600; }
  /* Room for two lines: their text wraps in some states and the bar stays still. */
  .master .mode, .master .blackout { flex: none; height: 60px; }
  .blackout.on { background: var(--sheen), var(--danger); border-color: var(--danger); color: var(--on-fill); font-weight: 800; }
  .mode.show { background: var(--sheen), var(--warn); color: var(--on-fill); border-color: var(--warn); font-weight: 800; }
  .sandbox { display: flex; flex-direction: column; gap: 4px; padding: 4px; border: 1px solid var(--accent); border-radius: var(--radius); }
  .sandbox .tag { font-size: 11px; font-weight: 800; color: var(--accent-text); text-align: center; }
  .sandbox button { padding: 6px 4px; }
  .tap { display: flex; flex-direction: column; align-items: center; gap: 2px; }
  .tap.beat { background: color-mix(in srgb, var(--accent) 45%, var(--panel-2)); border-color: var(--accent); }
  .tap.beat.down { background: var(--accent); color: var(--on-fill); }
  .tap.beat .bpm { color: inherit; }
  .master .sync.suspended { background: var(--sheen), var(--warn); border-color: var(--warn); color: var(--on-fill); font-weight: 800; }
  .bpm { font-size: 12px; font-weight: 400; color: var(--muted); font-variant-numeric: tabular-nums; }
  .gm { flex: 1; display: flex; flex-direction: column; align-items: center; gap: 6px; min-height: 160px; border-top: 1px solid var(--border); padding-top: 8px; }
  .gm input { flex: 1; width: 56px; min-height: 120px; --cap-h: 28px; }
  .val { font-variant-numeric: tabular-nums; font-weight: 700; font-size: 16px; }
  .title { font-weight: 800; font-size: 13px; color: var(--muted); }
</style>
