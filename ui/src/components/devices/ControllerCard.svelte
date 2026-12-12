<script lang="ts">
  // One controller as one line: activity lamp, name, kind, state, number of
  // mappings and the last message heard. Its settings are in a dialog.
  import Icon from '../Icon.svelte';
  import ControllerSettings from './ControllerSettings.svelte';
  import { newDevice, type ControllerRow } from '../../lib/inputs';
  import type { InputDeviceConfig, InputProfileInfo } from '../../lib/protocol';

  let {
    row,
    devices,
    profiles,
    lit,
    last,
    save,
    reloadProfiles,
  }: {
    row: ControllerRow;
    devices: InputDeviceConfig[];
    profiles: InputProfileInfo[];
    lit: boolean;
    /** Last message heard, described, and whether a mapping uses it. */
    last: { text: string; mapped: boolean } | null;
    save: (devices: InputDeviceConfig[]) => void;
    reloadProfiles: () => Promise<void> | void;
  } = $props();

  let settingsOpen = $state(false);

  const cfg = $derived(row.config);
  const conn = $derived(!row.detected?.connected ? 'not connected' : row.config ? 'connected' : 'not configured');
  const badge = $derived(conn === 'connected' ? 'ok' : conn === 'not connected' ? 'danger' : 'muted');
  const NAMES: Record<string, string> = { midi: 'MIDI', os2l: 'OS2L' };
  const port = $derived(cfg && cfg.device.kind.type !== 'midi' ? ` :${cfg.device.kind.port}` : '');
  const kindLabel = $derived(`${NAMES[cfg?.device.kind.type ?? row.kind] ?? 'MIDI'}${port}`);
  const os2l = $derived((cfg?.device.kind.type ?? row.kind) === 'os2l');
  const mappings = $derived(`${row.mappings} ${row.mappings === 1 ? 'mapping' : 'mappings'}`);
  const setUp = () => save([...devices, newDevice(row.name, row.kind)]);
  // Removing the settings (from the dialog) closes it with them.
  $effect(() => {
    if (!cfg) settingsOpen = false;
  });
</script>

<div class="card controller-card">
  <i class="lamp" class:on={lit} aria-label="Activity"></i>
  <div class="grow main">
    <div class="line"><b>{row.name}</b><span class="muted kind">{kindLabel}</span></div>
    {#if last}
      <div class="muted last" aria-label="Last message">Last: {last.text} — {last.mapped ? 'mapped' : 'not mapped'}</div>
    {:else if !cfg}
      <div class="muted last">{os2l ? 'KLight listens for the DJ software only once it is set up.' : 'Mappings work without it; LED feedback needs it.'}</div>
    {/if}
  </div>
  <span class="badge {badge}">{conn}</span>
  <span class="muted count" title="Mappings that use this controller">{mappings}</span>
  {#if cfg}
    <button class="gear" aria-label="Settings of {row.name}" title="Settings" onclick={() => (settingsOpen = true)}><Icon name="gear" /></button>
  {:else}
    <button onclick={setUp}>Set up</button>
  {/if}
</div>

{#if settingsOpen && cfg}
  <ControllerSettings {row} {devices} {profiles} {last} subtitle="{kindLabel} · {conn} · {mappings}" {save} {reloadProfiles} onclose={() => (settingsOpen = false)} />
{/if}

<style>
  .card { display: flex; align-items: center; gap: 12px; padding: 8px 12px; }
  /* A line between cards; `~` still matches with a settings dialog open between them. */
  :global(.controller-card ~ .controller-card) { border-top: 1px solid var(--border); }
  .main { min-width: 0; }
  .line { display: flex; align-items: baseline; gap: 8px; }
  .kind { font-size: 12px; }
  .last { font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .count { font-size: 13px; min-width: 84px; text-align: right; }
  .gear { width: 34px; padding: 6px 0; }
  .lamp { flex: none; display: inline-block; width: 9px; height: 9px; border-radius: 50%; background: var(--border); transition: background 0.1s, box-shadow 0.1s; }
  .lamp.on { background: var(--ok, #3ecf6e); box-shadow: 0 0 6px var(--ok, #3ecf6e); }
</style>
