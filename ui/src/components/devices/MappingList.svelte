<script lang="ts">
  import { app, pref, run, setPref } from '../../lib/app.svelte';
  import { groupMappings, matchesQuery, sharedWith, type ControllerRow } from '../../lib/inputs';
  import { describeInputMessage, describeInputTarget } from '../../lib/show';
  import type { InputMapping } from '../../lib/protocol';

  let { rows, learningFor, relearn, cancelLearn }: { rows: ControllerRow[]; learningFor: string | null; relearn: (m: InputMapping) => void; cancelLearn: () => void } = $props();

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
  const remove = (id: number) => run({ type: 'set_input_mappings', mappings: show.input_mappings.filter((x) => x.id !== id) });
</script>

<div class="row">
  <h3 class="grow">Mappings</h3>
  <input type="search" placeholder="Filter mappings…" aria-label="Filter mappings" bind:value={query} />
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
          <tr>
            <td>
              {describeInputMessage(m.message)}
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
              <button title="Remove mapping" aria-label="Remove mapping" onclick={() => remove(m.id)}>×</button>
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
  details { margin-bottom: 4px; }
  summary { cursor: pointer; padding: 3px 0; }
</style>
