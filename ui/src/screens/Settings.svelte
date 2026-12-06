<script lang="ts">
  // Settings of the application itself (SPEC §12.1): global, kept between
  // runs, and the same whichever show is open.
  import { notify } from '../lib/app.svelte';
  import { inDesktop, pickFolderPath } from '../lib/desktop';
  import { isLocalClient } from '../lib/localClient';
  import { folderSummary, loadSettings, saveFixtureFolder } from '../lib/settingsApi';
  import type { SettingsView } from '../lib/protocol';

  let view = $state<SettingsView>();
  let loadError = $state('');
  /** Set while the engine reads a folder: the popup that says so. */
  let reading = $state<string | null>(null);
  /** What the last folder change gave, shown under the setting. */
  let message = $state('');
  let typed = $state('');
  const localClient = isLocalClient();
  const native = inDesktop();

  $effect(() => {
    loadSettings().then(
      (v) => {
        view = v;
        typed = v.settings.fixture_folder ?? '';
      },
      (e) => (loadError = e instanceof Error ? e.message : String(e)),
    );
  });

  const folder = $derived(view?.settings.fixture_folder ?? null);

  async function apply(next: string | null) {
    reading = next ?? 'none';
    message = '';
    try {
      // Never faster than the eye: a quick folder would flash the popup.
      const [v] = await Promise.all([saveFixtureFolder(next), new Promise((r) => setTimeout(r, 600))]);
      view = v;
      typed = v.settings.fixture_folder ?? '';
      message = v.settings.fixture_folder ? folderSummary(v.folder) : 'No folder: only the built-in fixtures.';
      notify(message);
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e), 'error');
    } finally {
      reading = null;
    }
  }

  async function choose() {
    const picked = await pickFolderPath(folder ?? undefined, 'Folder with your fixture definitions (.qxf)');
    if (picked) await apply(picked);
  }
</script>

<div class="settings">
  <h2>Settings</h2>

  {#if loadError}
    <div class="muted">Cannot read the settings: {loadError}</div>
  {:else if view}
    <section class="panel">
      <div class="label">Fixture folder</div>
      <div class="row">
        <input
          class="path"
          type="text"
          readonly={native}
          placeholder="None"
          bind:value={typed}
          disabled={!localClient || reading !== null}
          title={folder ?? ''}
          onkeydown={(e) => e.key === 'Enter' && !native && apply(typed.trim() || null)}
        />
        {#if native}
          <button disabled={!localClient || reading !== null} onclick={choose}>Choose…</button>
        {:else}
          <button disabled={!localClient || reading !== null || typed.trim() === (folder ?? '')} onclick={() => apply(typed.trim() || null)}>Set</button>
        {/if}
        <button disabled={!folder || !localClient || reading !== null} title="Read the folder again (after adding files)" onclick={() => apply(folder)}>Reload</button>
        <button disabled={!folder || !localClient || reading !== null} onclick={() => apply(null)}>Clear</button>
      </div>
      {#if folder && view.folder_error}
        <div class="result error">Not in use: {view.folder_error}</div>
      {:else if folder}
        <div class="muted result">{message || folderSummary(view.folder)}</div>
      {/if}
    </section>
    <div class="muted version">KLight {view.version}</div>
  {/if}

  {#if reading !== null}
    <div class="popup" role="status" aria-live="polite"><span class="spin" aria-hidden="true"></span>Reading fixtures…</div>
  {/if}
</div>

<style>
  .settings { max-width: 760px; margin: 0 auto; }
  h2 { margin: 4px 0 4px; }
  .panel { background: var(--panel); border: 1px solid var(--border); border-radius: var(--radius); padding: 16px; margin-top: 16px; }
  .muted { color: var(--muted); }
  .label { margin-bottom: 8px; }
  .row { display: flex; gap: 8px; align-items: center; }
  .path { flex: 1; min-width: 0; padding: 6px 8px; font-family: ui-monospace, monospace; }
  .version { margin-top: 24px; font-size: 12px; }
  .result { margin-top: 8px; font-size: 13px; }
  .error { color: var(--danger); }
  .popup { position: fixed; left: 50%; bottom: 64px; transform: translateX(-50%); display: flex; align-items: center; gap: 10px; background: var(--panel); border: 1px solid var(--border); border-left: 4px solid var(--accent); border-radius: var(--radius); padding: 10px 16px; box-shadow: 0 4px 16px #0006; z-index: 60; }
  .spin { width: 14px; height: 14px; border: 2px solid var(--border); border-top-color: var(--accent); border-radius: 50%; animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
</style>
