<script lang="ts">
  // The settings of one configured controller, in a dialog: the feedback
  // profile and the LED looks (or, for OS2L, how to reach kLight).
  import Dialog from '../Dialog.svelte';
  import type { ControllerRow } from '../../lib/inputs';
  import type { InputDeviceConfig, InputProfileInfo, LedBehavior } from '../../lib/protocol';

  let {
    row,
    devices,
    profiles,
    last,
    subtitle,
    save,
    onclose,
  }: {
    row: ControllerRow;
    devices: InputDeviceConfig[];
    profiles: InputProfileInfo[];
    last: { text: string; mapped: boolean } | null;
    subtitle: string;
    save: (devices: InputDeviceConfig[]) => void;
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
  function remove() {
    if (!cfg) return;
    save(devices.filter((_, j) => j !== cfg.index));
    onclose();
  }
</script>

<Dialog title={row.name} {subtitle} width={520} {onclose}>
  {#if cfg && os2l}
    <div class="note">Mapped buttons light up in the DJ software, except those of flash widgets. If it does not find kLight by itself, give it this computer's address and the port <b>{cfg.device.kind.type === 'os2l' ? cfg.device.kind.port : ''}</b> (VirtualDJ: setting os2lDirectIp).</div>
  {:else if cfg}
    <label class="field">LED feedback profile
      <select aria-label="Controller profile" value={cfg.device.profile ?? ''} onchange={(e) => patch({ profile: e.currentTarget.value || null, feedback_active: null, feedback_inactive: null })}>
        <option value="">— no LED feedback —</option>
        {#each profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        {#if cfg.device.profile && !prof}<option value={cfg.device.profile}>{cfg.device.profile} (not found)</option>{/if}
      </select>
    </label>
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

<style>
  .field { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 13px; }
  .field select { color: var(--text); }
  .looks { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
  .note { background: var(--panel-2); border-radius: var(--radius); padding: 8px 10px; font-size: 13px; }
  .note .text { color: var(--text); }
  .grow { flex: 1; font-size: 12px; }
  .danger-outline { background: none; border-color: var(--danger); color: var(--danger); }
</style>
