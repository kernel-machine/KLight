<script lang="ts">
  // The Learn button: a menu of the global targets that can be learned from a
  // controller or bound to a key, and the way to the widgets (mapped from the
  // Virtual Console).
  let {
    targets,
    keyTargets,
    busy,
    onlearn,
    onlearnkey,
    onconsole,
  }: {
    targets: Array<{ key: string; label: string }>;
    /** The global targets a key can drive: the buttons, not the levels. */
    keyTargets: Array<{ key: string; label: string }>;
    /** A learn is already running: one at a time. */
    busy: boolean;
    onlearn: (key: string) => void;
    onlearnkey: (key: string) => void;
    onconsole: () => void;
  } = $props();

  let open = $state(false);
  let root: HTMLElement | undefined = $state();
  const pick = (fn: () => void) => {
    open = false;
    fn();
  };
</script>

<svelte:window
  onpointerdown={(e) => open && root && !root.contains(e.target as Node) && (open = false)}
  onkeydown={(e) => e.key === 'Escape' && (open = false)}
/>

<div class="menu" bind:this={root}>
  <button class="primary" aria-haspopup="menu" aria-expanded={open} disabled={busy} onclick={() => (open = !open)}>Learn ▾</button>
  {#if open}
    <div class="popup" role="menu">
      <div class="muted head">Map a global control</div>
      {#each targets as t (t.key)}
        <button role="menuitem" onclick={() => pick(() => onlearn(t.key))}>{t.label}</button>
      {/each}
      <hr />
      <div class="muted head">Bind a key (Show mode)</div>
      {#each keyTargets as t (t.key)}
        <button role="menuitem" onclick={() => pick(() => onlearnkey(t.key))}>Key: {t.label.toLowerCase()}</button>
      {/each}
      <hr />
      <button role="menuitem" title="Widgets are mapped from the Virtual Console" onclick={() => pick(onconsole)}>Map widgets in the Virtual Console →</button>
    </div>
  {/if}
</div>

<style>
  .menu { position: relative; }
  .popup { position: absolute; right: 0; top: calc(100% + 4px); z-index: 20; width: 270px; background: var(--panel-2); border: 1px solid var(--border); border-radius: 8px; padding: 6px; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.5); display: flex; flex-direction: column; }
  .popup button { background: none; border: none; text-align: left; padding: 8px; border-radius: 4px; }
  .popup button:hover { background: var(--panel); }
  .head { font-size: 12px; padding: 6px 8px; }
  hr { border: none; border-top: 1px solid var(--border); margin: 6px 0; width: 100%; }
</style>
