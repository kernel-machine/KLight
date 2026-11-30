<script lang="ts">
  // Dialog: how many copies of the selected widgets, in which direction and at
  // what gap, and whether each copy takes the next function, channel or group
  // member. The caller sends the command; the core makes and checks the copies.
  import { app } from '../lib/app.svelte';
  import type { DuplicateStep } from '../lib/protocol';

  let {
    steps,
    oncreate,
    onclose,
  }: {
    /** What the selection can step on (the core still validates). */
    steps: { function: boolean; channel: boolean; member: boolean };
    oncreate: (copies: { count: number; direction: 'right' | 'down'; gap: number; step: DuplicateStep }) => void;
    onclose: () => void;
  } = $props();

  const groups = $derived(app.s.show?.groups ?? []);

  let count = $state(2);
  let direction = $state<'right' | 'down'>('right');
  let gap = $state(10);
  let kind = $state<'none' | 'next_function' | 'next_channel' | 'next_member'>('none');
  let group = $state<number | null>(null);

  const valid = $derived(Number.isInteger(count) && count >= 1 && count <= 64 && Number.isInteger(gap) && gap >= 0 && (kind !== 'next_member' || (group ?? groups[0]?.id) !== undefined));

  function create() {
    const step: DuplicateStep =
      kind === 'next_member' ? { type: 'next_member', group: group ?? groups[0]?.id ?? 0 } : { type: kind };
    oncreate({ count, direction, gap, step });
  }
</script>

<div class="backdrop" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog panel" role="dialog" aria-modal="true" aria-label="Duplicate row">
    <h2>Duplicate row</h2>
    <label>Copies <input type="number" aria-label="Copies" min="1" max="64" style="width:70px" bind:value={count} /></label>
    <label>Direction
      <select aria-label="Direction" bind:value={direction}><option value="right">Right</option><option value="down">Down</option></select>
    </label>
    <label>Gap (px) <input type="number" aria-label="Gap" min="0" max="500" step="10" style="width:70px" bind:value={gap} /></label>
    <label>Each copy takes
      <select aria-label="Each copy takes" bind:value={kind}>
        <option value="none">The same binding</option>
        {#if steps.function}<option value="next_function">The next function</option>{/if}
        {#if steps.channel}<option value="next_channel">The next channel</option>{/if}
        {#if steps.member}<option value="next_member">The same channel of the next group member</option>{/if}
      </select>
    </label>
    {#if kind === 'next_member'}
      <label>Group
        <select aria-label="Group" value={group ?? groups[0]?.id} onchange={(e) => (group = Number(e.currentTarget.value))}>
          {#each groups as g (g.id)}<option value={g.id}>{g.name}</option>{/each}
        </select>
      </label>
    {/if}
    <div class="row buttons">
      <button class="primary" disabled={!valid} onclick={create}>Duplicate</button>
      <button onclick={onclose}>Cancel</button>
    </div>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: flex; align-items: center; justify-content: center; z-index: 40; }
  .dialog { width: min(360px, 94vw); display: flex; flex-direction: column; gap: 10px; }
  label { display: flex; flex-direction: column; gap: 4px; }
  .buttons { justify-content: flex-end; gap: 8px; }
</style>
