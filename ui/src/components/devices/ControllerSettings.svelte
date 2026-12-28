<script lang="ts">
  // The settings of one configured controller, in a dialog: the feedback
  // profile and the LED looks (or, for OS2L, how to reach KLight).
  import Dialog from '../Dialog.svelte';
  import ProfileWizard from './ProfileWizard.svelte';
  import { app, notify } from '../../lib/app.svelte';
  import { askConfirm } from '../../lib/dialogs.svelte';
  import { isLocalClient } from '../../lib/localClient';
  import { deleteUserProfile, profileToml } from '../../lib/profilesApi';
  import type { ControllerRow } from '../../lib/inputs';
  import type { InputDeviceConfig, InputProfileInfo, LedBehavior } from '../../lib/protocol';

  let {
    row,
    devices,
    profiles,
    last,
    subtitle,
    save,
    reloadProfiles,
    onclose,
  }: {
    row: ControllerRow;
    devices: InputDeviceConfig[];
    profiles: InputProfileInfo[];
    last: { text: string; mapped: boolean } | null;
    subtitle: string;
    save: (devices: InputDeviceConfig[]) => void;
    /** Reads the list of profiles again (after one was made, changed or deleted). */
    reloadProfiles: () => Promise<void> | void;
    onclose: () => void;
  } = $props();

  const cfg = $derived(row.config);
  const prof = $derived(cfg ? profiles.find((p) => p.id === cfg.device.profile) : undefined);
  const os2l = $derived((cfg?.device.kind.type ?? row.kind) === 'os2l');

  /** Menu value of an LED behaviour: '' = profile default, 'off', or 'c<channel>'. */
  const lookKey = (b: LedBehavior | null | undefined) => (!b ? '' : b.type === 'off' ? 'off' : `c${b.channel}`);
  const lookFromKey = (key: string): LedBehavior | null =>
    key === '' ? null : key === 'off' ? { type: 'off' } : { type: 'channel', channel: Number(key.slice(1)) };
  const patch = (change: Partial<InputDeviceConfig>) => {
    if (cfg) save(devices.map((x, j) => (j === cfg.index ? { ...x, ...change } : x)));
  };
  // ---- The profiles of the user
  let wizardOpen = $state(false);
  let exported = $state<string | null>(null);
  // Saving and deleting a profile is for a full-permission client on this computer only.
  const canEdit = $derived(app.s.permission === 'full' && isLocalClient());
  const canMake = $derived(!os2l && canEdit && !!row.detected?.connected);
  async function made(info: InputProfileInfo) {
    await reloadProfiles();
    patch({ profile: info.id, feedback_active: null, feedback_inactive: null });
  }
  async function exportProfile() {
    if (!cfg?.device.profile) return;
    try {
      exported = await profileToml(cfg.device.profile);
    } catch (e) {
      notify(`Could not export the profile: ${e instanceof Error ? e.message : e}`, 'warning');
    }
  }
  async function deleteProfile() {
    const p = prof;
    if (!p || !(await askConfirm(`Delete your profile "${p.name}"? Controllers that use it lose their LED feedback.`, { title: 'Delete profile', okLabel: 'Delete' }))) return;
    try {
      await deleteUserProfile(p.id);
      await reloadProfiles();
    } catch (e) {
      notify(`Could not delete the profile: ${e instanceof Error ? e.message : e}`, 'warning');
    }
  }
  function remove() {
    if (!cfg) return;
    save(devices.filter((_, j) => j !== cfg.index));
    onclose();
  }
</script>

<Dialog title={row.name} {subtitle} width={520} {onclose}>
  {#if cfg && os2l}
    <div class="note">Mapped buttons light up in the DJ software, except those of flash widgets. If it does not find KLight by itself, give it this computer's address and the port <b>{cfg.device.kind.type === 'os2l' ? cfg.device.kind.port : ''}</b> (VirtualDJ: setting os2lDirectIp).</div>
  {:else if cfg}
    <label class="field">LED feedback profile
      <select aria-label="Controller profile" value={cfg.device.profile ?? ''} onchange={(e) => patch({ profile: e.currentTarget.value || null, feedback_active: null, feedback_inactive: null })}>
        <option value="">— no LED feedback —</option>
        {#each profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        {#if cfg.device.profile && !prof}<option value={cfg.device.profile}>{cfg.device.profile} (not found)</option>{/if}
      </select>
    </label>
    {#if prof}
      <div class="note muted" aria-label="Profile source">
        {prof.origin === 'user' ? 'Your profile' : prof.origin === 'qlcplus' ? 'From the QLC+ profiles' : 'Included with KLight'}{prof.source ? ` · ${prof.source}` : ''} · {prof.tested_on_hardware ? 'tested on the controller' : 'not tested on the controller'}
      </div>
      <div class="row">
        <button onclick={exportProfile}>Export…</button>
        {#if prof.origin === 'user' && canEdit}<button class="danger-outline" onclick={deleteProfile}>Delete this profile</button>{/if}
      </div>
    {/if}
    {#if canMake}
      <div class="row">
        <button onclick={() => (wizardOpen = true)} title="Teach KLight the LEDs of this controller">Create a profile for this controller…</button>
        <span class="muted small">Use it when your controller is not in the list, or its colors are wrong.</span>
      </div>
    {/if}
    {#if exported !== null}
      <label class="field">Profile file (TOML)
        <textarea readonly rows="8" onfocus={(e) => e.currentTarget.select()}>{exported}</textarea>
      </label>
      <div class="row">
        <button onclick={() => navigator.clipboard?.writeText(exported ?? '').then(() => notify('Copied', 'info'))}>Copy</button>
        <button onclick={() => (exported = null)}>Close</button>
        <span class="muted small">To share it, send the file to the KLight project (docs/controller-profiles.md).</span>
      </div>
    {/if}
    {#if prof && prof.behaviors.length}
      <div class="looks">
        <label class="field">When on (function running)
          <select value={lookKey(cfg.device.feedback_active)} onchange={(e) => patch({ feedback_active: lookFromKey(e.currentTarget.value) })}>
            <option value="">Default{prof.behaviors.find((b) => b.channel === prof.default_active) ? ` (${prof.behaviors.find((b) => b.channel === prof.default_active)?.label})` : ''}</option>
            {#each prof.behaviors as b (b.channel)}<option value={`c${b.channel}`}>{b.label}</option>{/each}
          </select>
        </label>
        <label class="field">When off
          <select value={lookKey(cfg.device.feedback_inactive)} onchange={(e) => patch({ feedback_inactive: lookFromKey(e.currentTarget.value) })}>
            <option value="">Off</option>
            {#each prof.behaviors as b (b.channel)}<option value={`c${b.channel}`}>{b.label}</option>{/each}
          </select>
        </label>
      </div>
    {/if}
  {/if}
  {#if last}
    <div class="note muted" aria-label="Last message">Last message: <span class="text">{last.text}</span> — {last.mapped ? 'mapped' : 'not mapped'}</div>
  {/if}

  {#snippet footer()}
    <button class="danger-outline" title="Remove this controller's settings (its mappings stay)" onclick={remove}>Remove settings</button>
    <span class="grow muted">Its mappings are kept.</span>
    <button class="primary" onclick={onclose}>Done</button>
  {/snippet}
</Dialog>

{#if wizardOpen}
  <ProfileWizard device={row.name} {profiles} saved={made} onclose={() => (wizardOpen = false)} />
{/if}

<style>
  .field { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 13px; }
  .field select { color: var(--text); }
  .looks { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
  .note { background: var(--panel-2); border-radius: var(--radius); padding: 8px 10px; font-size: 13px; }
  .note .text { color: var(--text); }
  .grow { flex: 1; font-size: 12px; }
  .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .small { font-size: 12px; }
  textarea { font-family: monospace; font-size: 12px; color: var(--text); }
  .danger-outline { background: none; border-color: var(--danger); color: var(--danger-text); }
</style>
