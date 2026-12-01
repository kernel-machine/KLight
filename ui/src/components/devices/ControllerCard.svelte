<script lang="ts">
  import { newDevice, type ControllerRow } from '../../lib/inputs';
  import type { InputDeviceConfig, InputProfileInfo, LedBehavior } from '../../lib/protocol';

  let {
    row,
    devices,
    profiles,
    lit,
    last,
    save,
  }: {
    row: ControllerRow;
    devices: InputDeviceConfig[];
    profiles: InputProfileInfo[];
    lit: boolean;
    /** Last message heard, described, and whether a mapping uses it. */
    last: { text: string; mapped: boolean } | null;
    save: (devices: InputDeviceConfig[]) => void;
  } = $props();

  const cfg = $derived(row.config);
  const prof = $derived(cfg ? profiles.find((p) => p.id === cfg.device.profile) : undefined);
  const state = $derived(!row.detected?.connected ? 'not connected' : row.config ? 'connected' : 'not configured');
  const badge = $derived(state === 'connected' ? 'ok' : state === 'not connected' ? 'danger' : 'muted');
  const NAMES: Record<string, string> = { midi: 'MIDI', osc: 'OSC', os2l: 'OS2L' };
  const port = $derived(cfg && cfg.device.kind.type !== 'midi' ? ` :${cfg.device.kind.port}` : '');
  const kindLabel = $derived(`${NAMES[cfg?.device.kind.type ?? row.kind] ?? 'MIDI'}${port}`);
  const os2l = $derived((cfg?.device.kind.type ?? row.kind) === 'os2l');

  /** Menu value of an LED behaviour: '' = profile default, 'off', or 'c<channel>'. */
  const lookKey = (b: LedBehavior | null | undefined) => (!b ? '' : b.type === 'off' ? 'off' : `c${b.channel}`);
  const lookFromKey = (key: string): LedBehavior | null =>
    key === '' ? null : key === 'off' ? { type: 'off' } : { type: 'channel', channel: Number(key.slice(1)) };
  const patch = (change: Partial<InputDeviceConfig>) => {
    if (cfg) save(devices.map((x, j) => (j === cfg.index ? { ...x, ...change } : x)));
  };
  const setUp = () => save([...devices, newDevice(row.name, row.kind)]);
</script>

<div class="card">
  <div class="row">
    <i class="lamp" class:on={lit} aria-label="Activity"></i>
    <b class="grow">{row.name}</b>
    <span class="muted">{kindLabel}</span>
    <span class="badge {badge}">{state}</span>
    <span class="muted" title="Mappings that use this controller">{row.mappings} {row.mappings === 1 ? 'mapping' : 'mappings'}</span>
    {#if cfg}
      <button title="Remove this controller's settings (its mappings stay)" onclick={() => save(devices.filter((_, j) => j !== cfg.index))}>×</button>
    {/if}
  </div>
  {#if last}
    <div class="muted" aria-label="Last message">Last: {last.text} — {last.mapped ? 'mapped' : 'not mapped'}</div>
  {/if}
  {#if cfg && os2l}
    <div class="muted">Mapped buttons light up in the DJ software, except those of flash widgets. If it does not find kLight by itself, give it this computer's address and the port above (VirtualDJ: setting os2lDirectIp).</div>
  {:else if cfg}
    <div class="row">
      <select aria-label="Controller profile" value={cfg.device.profile ?? ''} onchange={(e) => patch({ profile: e.currentTarget.value || null, feedback_active: null, feedback_inactive: null })}>
        <option value="">— no LED feedback —</option>
        {#each profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        {#if cfg.device.profile && !prof}<option value={cfg.device.profile}>{cfg.device.profile} (not found)</option>{/if}
      </select>
    </div>
    {#if prof && prof.behaviors.length}
      <div class="row look">
        <label>When on (function running)
          <select value={lookKey(cfg.device.feedback_active)} onchange={(e) => patch({ feedback_active: lookFromKey(e.currentTarget.value) })}>
            <option value="">Default{prof.behaviors.find((b) => b.channel === prof.default_active) ? ` (${prof.behaviors.find((b) => b.channel === prof.default_active)?.label})` : ''}</option>
            {#each prof.behaviors as b (b.channel)}<option value={`c${b.channel}`}>{b.label}</option>{/each}
          </select>
        </label>
        <label>When off
          <select value={lookKey(cfg.device.feedback_inactive)} onchange={(e) => patch({ feedback_inactive: lookFromKey(e.currentTarget.value) })}>
            <option value="">Off</option>
            {#each prof.behaviors as b (b.channel)}<option value={`c${b.channel}`}>{b.label}</option>{/each}
          </select>
        </label>
      </div>
    {/if}
  {:else}
    <div class="row">
      <button onclick={setUp}>Set up</button>
      <span class="muted">{os2l ? 'kLight listens for the DJ software only once it is set up.' : 'Mappings work without it; LED feedback needs it.'}</span>
    </div>
  {/if}
</div>

<style>
  .card { border: 1px solid var(--border); border-radius: 6px; padding: 6px 8px; margin-bottom: 6px; }
  .lamp { display: inline-block; width: 9px; height: 9px; border-radius: 50%; background: var(--border); transition: background 0.1s, box-shadow 0.1s; }
  .lamp.on { background: var(--ok, #3ecf6e); box-shadow: 0 0 6px var(--ok, #3ecf6e); }
</style>
