<script lang="ts">
  import { app } from '../lib/app.svelte';
  import { useActivity } from '../lib/activity.svelte';
  import { syncState } from '../lib/core';
  import { tempoLabel } from '../lib/tempo';
  import { modeBadge } from '../lib/sandbox';
  import { saveStatus } from '../lib/saveStatus';
  import { onMount } from 'svelte';
  import { isLocalClient } from '../lib/localClient';
  import { crashBadgeLabel, showCrashBadge } from '../lib/crashReports';
  import CrashReportsDialog from './CrashReportsDialog.svelte';

  const st = $derived(app.s.status);
  const rt = $derived(app.s.runtime?.state);
  const conn = $derived(app.s.connection);
  const tempo = $derived(rt ? tempoLabel(rt.tempo, syncState(rt.tempo), st?.link) : null);
  const showPath = $derived(st?.show_path);

  // The wording of the save badge ("Saved 12 s ago") ages every second.
  let now = $state(Date.now());
  onMount(() => {
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  const save = $derived(saveStatus(st?.last_autosave_ms, st?.autosave_error, now));

  // A save that has just happened is shown with a green flash, so the user
  // notices that the show was saved without having asked for it.
  // A new status arrives every second: the effect must follow the save time
  // only, or each status would cancel the timer that ends the flash. The first
  // status seen is where the engine already was, not a save.
  let justSaved = $state(false);
  const lastSave = $derived(st ? (st.last_autosave_ms ?? null) : undefined);
  let lastSeen: number | null | undefined;
  let flash: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const at = lastSave;
    if (at === undefined) return;
    const seen = lastSeen;
    lastSeen = at;
    if (seen === undefined || !at || at === seen) return;
    justSaved = true;
    clearTimeout(flash);
    flash = setTimeout(() => (justSaved = false), 2000);
  });
  onMount(() => () => clearTimeout(flash));
  // Input activity lamp: lit for a moment whenever a controller sends a message.
  const activity = useActivity(() => st?.inputs ?? []);

  let crashOpen = $state(false);
  const crashes = $derived(st?.crash_reports ?? 0);

  const outClass = (state: string) => (state === 'ok' ? 'ok' : state === 'connecting' ? 'warn' : 'danger');
</script>

<footer>
  <span class="badge {conn === 'connected' ? 'ok' : 'danger'}">Engine: {conn}</span>
  {#if st}
    <span class="badge" title={showPath ?? ''}>Show: {app.s.show?.name ?? 'Unknown'}{showPath ? ` · ${showPath}` : ''}</span>
    {#if st.show_recovery}
      <span
        class="badge warn"
        title={`${st.show_recovery.reason}\nBackup: ${st.show_recovery.backup_path}`}
        role="status"
      >
        Recovered from backup
        {st.show_recovery.modified_ms
          ? ` · ${new Date(st.show_recovery.modified_ms).toLocaleString()}`
          : ''}
      </span>
    {/if}
    {#if showCrashBadge(crashes, isLocalClient())}
      <button class="badge warn crash" title="The engine failed: open the report" onclick={() => (crashOpen = true)}>
        {crashBadgeLabel(crashes)}
      </button>
    {/if}
    {#each st.outputs as o (o.universe)}
      <span class="badge {outClass(o.state)}" title={o.last_error ?? ''}>
        U{o.universe} {o.kind}: {o.state}{o.hardware_buffer ? '' : ' · no hardware buffer'}
      </span>
    {:else}
      <span class="badge warn">No outputs assigned</span>
    {/each}
    <span class="badge">{st.inputs.filter((i) => i.connected).length} controllers</span>
    <span class="badge" title="Lights up when a controller sends MIDI or OS2L messages" aria-label="Input activity">
      <i class="lamp" class:on={activity.any}></i> MIDI
    </span>
    <span class="badge {st.jitter.p99_us > 5000 ? 'warn' : ''}" title="min/avg/max {st.jitter.min_us}/{st.jitter.avg_us}/{st.jitter.max_us} µs">
      Jitter p99 {(st.jitter.p99_us / 1000).toFixed(1)} ms
    </span>
    <span
      class="badge {save.tone === 'danger' ? 'danger' : ''}"
      class:saved={justSaved}
      title={st.autosave_error ?? 'KLight saves the show by itself after every change.'}
    >{save.tone === 'ok' ? '✓ ' : ''}{save.text}</span>
    <span class="badge">{st.clients} clients</span>
  {/if}
  <span class="end">
  {#if rt && tempo}
    <span class="badge mode {app.sandbox.mine ? 'sandbox' : rt.mode === 'Show' ? 'warn' : ''}" title={app.sandbox.mine ? 'Editing a copy: the lights are not touched until you commit' : ''}>{modeBadge(rt.mode, app.sandbox)}</span>
    {#if app.sandbox.mine && app.sandbox.detached.length}
      <span class="badge" title="Played in the sandbox: these no longer follow the live until Follow live">{app.sandbox.detached.length} detached from the live</span>
    {/if}
    {#if app.sandbox.other}
      <span class="badge" title="Another client is editing in a sandbox; you stay on the live">Sandbox open</span>
    {/if}
    <span class="badge {tempo.warn ? 'warn' : ''}">{rt.tempo.bpm.toFixed(1)} BPM · {tempo.text}</span>
  {/if}
  {#if app.s.runtime?.warnings.length}
    <span class="badge warn" title={app.s.runtime.warnings.join('\n')}>{app.s.runtime.warnings.length} warnings</span>
  {/if}
  </span>
</footer>

{#if crashOpen}
  <CrashReportsDialog onclose={() => (crashOpen = false)} />
{/if}

<style>
  .lamp { display: inline-block; width: 9px; height: 9px; border-radius: 50%; background: var(--border); margin-right: 4px; vertical-align: middle; transition: background 0.1s, box-shadow 0.1s; }
  .lamp.on { background: var(--ok, #3ecf6e); box-shadow: 0 0 6px var(--ok, #3ecf6e); }
  /* The flash of a save spills over the gaps: nothing beside it moves. */
  .badge.saved { margin-inline: -8px; background: var(--ok, #3ecf6e); color: var(--on-fill); transition: background 0.3s; }
  .badge.sandbox { background: var(--accent); color: var(--on-fill); font-weight: 800; }
  /* What is fine is plain text; only what needs a look keeps a pill. */
  footer .badge:not(.warn, .danger, .sandbox, .saved) { padding-inline: 0; border-color: transparent; background: none; color: var(--muted); }
  footer .badge.ok::before { content: ''; display: inline-block; width: 8px; height: 8px; margin-right: 6px; border-radius: 50%; background: var(--ok); }
  footer .badge:is(.warn, .danger) { font-weight: 600; }
  footer .badge.warn { background: color-mix(in srgb, var(--warn) 14%, var(--chassis)); }
  footer .badge.danger { background: color-mix(in srgb, var(--danger) 16%, var(--chassis)); }
  /* The same width in every mode: if it grew, the bar could wrap and push the
     master bar up just as the show starts. */
  footer .badge.mode { box-sizing: border-box; min-width: 72px; padding: 1px 8px; text-align: center; font-weight: 600; }
  /* Mode and tempo, read during the show, sit at the end by themselves. */
  .end { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 14px; margin-left: auto; }
  footer { display: flex; align-items: center; gap: 4px 14px; flex-wrap: wrap; padding: 6px 12px; background: var(--chassis); border-top: 1px solid var(--border); font-size: 12px; font-variant-numeric: tabular-nums; }
</style>
