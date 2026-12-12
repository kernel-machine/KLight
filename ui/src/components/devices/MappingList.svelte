<script lang="ts">
  import Icon from '../Icon.svelte';
  import { tick } from 'svelte';
  import { app, pref, run, setPref } from '../../lib/app.svelte';
  import { groupMappings, matchesQuery, sharedWith, type ControllerRow } from '../../lib/inputs';
  import { describeInputMessage, describeInputTarget } from '../../lib/show';
  import type { InputMapping, InputMessage } from '../../lib/protocol';

  let { rows, moved, learningFor, relearn, cancelLearn }: { rows: ControllerRow[]; moved: { device: string; message: InputMessage } | null; learningFor: string | null; relearn: (m: InputMapping) => void; cancelLearn: () => void } = $props();

  const show = $derived(app.s.show!);
  let query = $state('');
  const searching = $derived(query.trim() !== '');

  const stored = pref<unknown>('devices.openGroups', []);
  let openGroups = $state<string[]>(Array.isArray(stored) ? stored.filter((x): x is string => typeof x === 'string') : []);
  function toggled(device: string, open: boolean) {
    if (searching) return; // forced open while filtering: not the user's choice
    if (open === openGroups.includes(device)) return;
    openGroups = open ? [...openGroups, device] : openGroups.filter((d) => d !== device);
    setPref('devices.openGroups', openGroups);
  }

  const text = (m: InputMapping) => `${describeInputMessage(m.message)} ${describeInputTarget(show, m.target)} ${m.device}`;
  const groups = $derived(
    groupMappings(show.input_mappings, rows.map((r) => r.name)).map((g) => ({
      device: g.device,
      total: g.mappings.length,
      mappings: g.mappings.filter((m) => matchesQuery(text(m), query)),
    })),
  );
  const visible = $derived(searching ? groups.filter((g) => g.mappings.length) : groups);
  // Computed once per change of the show, not per row render.
  const shared = $derived(new Map(show.input_mappings.map((m) => [m.id, sharedWith(show.input_mappings, m, show.virtual_console)])));
  const sharedTitle = (others: ReturnType<typeof sharedWith>) =>
    `Also drives: ${others.map((o) => describeInputTarget(show, o.target)).join(', ')}. Its LED shows the first mapping only.`;
  const isMoved = (m: InputMapping) => moved !== null && m.device === moved.device && JSON.stringify(m.message) === JSON.stringify(moved.message);
  // The control just moved opens its group and scrolls into view (not while
  // filtering: the list is then the search result).
  $effect(() => {
    if (!moved || searching) return;
    const device = moved.device;
    if (!show.input_mappings.some((m) => m.device === device && JSON.stringify(m.message) === JSON.stringify(moved.message))) return;
    if (!openGroups.includes(device)) {
      openGroups = [...openGroups, device];
      setPref('devices.openGroups', openGroups);
    }
    tick().then(() => document.querySelector('tr.moved')?.scrollIntoView({ block: 'nearest' }));
  });
  const remove = (id: number) => run({ type: 'set_input_mappings', mappings: show.input_mappings.filter((x) => x.id !== id) });
</script>

<div class="row head">
  <h3 class="grow">Mappings</h3>
  <input type="search" placeholder="Filter by control, target or device…" aria-label="Filter mappings" bind:value={query} />
</div>
{#each visible as g (g.device)}
  <details open={searching || openGroups.includes(g.device)} ontoggle={(e) => toggled(g.device, e.currentTarget.open)}>
    <summary>
      <b>{g.device}</b> · {g.total} {g.total === 1 ? 'mapping' : 'mappings'}{#if searching} · {g.mappings.length} shown{/if}
    </summary>
    <table>
      <thead><tr><th>Control</th><th>Drives</th><th></th></tr></thead>
      <tbody>
        {#each g.mappings as m (m.id)}
          <tr class:moved={isMoved(m)}>
            <td>
              <code>{describeInputMessage(m.message)}</code>
              {#if (shared.get(m.id)?.length ?? 0) > 0}
                {@const others = shared.get(m.id) ?? []}
                <span class="badge warn" title={sharedTitle(others)}>×{others.length + 1}</span>
              {/if}
            </td>
            <td>{describeInputTarget(show, m.target)}</td>
            <td class="actions">
              {#if learningFor === `mapping:${m.id}`}
                <span class="muted">Waiting…</span> <button onclick={cancelLearn}>Cancel</button>
              {:else}
                <button title="Learn another control for this mapping" disabled={learningFor !== null} onclick={() => relearn(m)}>Re-learn</button>
              {/if}
              <button title="Remove mapping" aria-label="Remove mapping" onclick={() => remove(m.id)}><Icon name="x" /></button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </details>
{:else}
  <p class="muted">{searching ? `No mapping matches “${query.trim()}”.` : 'No mappings yet.'}</p>
{/each}

<style>
  tr.moved { background: color-mix(in srgb, var(--ok, #3ecf6e) 28%, transparent); }
  .head { margin: 16px 0 6px; }
  .head h3 { margin: 0; font-size: 13px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  .head input { width: 260px; max-width: 100%; }
  details { border: 1px solid var(--border); border-radius: 6px; margin-bottom: 8px; overflow: hidden; }
  summary { cursor: pointer; padding: 8px 12px; background: var(--panel-2); }
  table { margin: 0; }
  thead th { font-size: 12px; font-weight: 500; color: var(--muted); }
  code { background: var(--bg); border-radius: 4px; padding: 2px 6px; font-size: 13px; }
</style>
