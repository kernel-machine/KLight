<script lang="ts">
  // Timing card shared by the movement and matrix editors.
  import TimeSelect from './TimeSelect.svelte';
  import { movementBeatChoices } from '../lib/show';
  import type { Direction, RunMode, TimeValue } from '../lib/protocol';

  type Timing = { period?: TimeValue; step?: TimeValue; run_mode: RunMode; direction: Direction; fade_in: TimeValue; fade_out: TimeValue };

  // A movement effect is timed per cycle; a matrix effect per step (`steps` of
  // them make the cycle, which depends on its algorithm and grid).
  let { value, onchange, steps }: { value: Timing; onchange: (patch: Partial<Timing>) => void; steps?: number } = $props();

  const RUN_MODES: Array<[RunMode, string]> = [['Loop', 'Loop'], ['SingleShot', 'Single shot'], ['PingPong', 'Ping-pong']];
  const DIRECTIONS: Direction[] = ['Forward', 'Backward'];
</script>

<section class="fx-card">
  <h3>Timing</h3>
  <div class="fx-timing">
    {#if value.step && steps !== undefined}
      <TimeSelect label="Step" value={value.step} onchange={(step) => onchange({ step })} />
      <p class="muted small">{steps} {steps === 1 ? 'step' : 'steps'} per cycle on this grid.</p>
    {:else if value.period}
      <TimeSelect label="Cycle" list={movementBeatChoices()} value={value.period} onchange={(period) => onchange({ period })} />
    {/if}
    <label class="row">Mode
      <select value={value.run_mode} aria-label="Run mode" onchange={(e) => onchange({ run_mode: e.currentTarget.value as RunMode })}>
        {#each RUN_MODES as [v, label] (v)}<option value={v}>{label}</option>{/each}
      </select>
    </label>
    <div class="fx-seg" role="group" aria-label="Direction">
      {#each DIRECTIONS as d (d)}
        <button class:active={value.direction === d} aria-pressed={value.direction === d} onclick={() => onchange({ direction: d })}>{d}</button>
      {/each}
    </div>
    <TimeSelect label="Fade in" zero value={value.fade_in} onchange={(fade_in) => onchange({ fade_in })} />
    <TimeSelect label="Fade out" zero value={value.fade_out} onchange={(fade_out) => onchange({ fade_out })} />
  </div>
</section>
