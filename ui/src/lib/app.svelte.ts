// Reactive bridge between the engine client and Svelte components.

import { EngineClient, defaultUrl, describeError, CommandFailed, type ClientState, type SocketLike } from './client';
import type { ApiError, Command } from './protocol';
import { setBeatAnchor } from './beat';
import { sandboxView, type SandboxView } from './sandbox';
import { withNotice, type Notice, type NoticeKind } from './notices';

const params = new URLSearchParams(typeof location !== 'undefined' ? location.search : '');

export const client = new EngineClient(
  params.get('engine') ?? defaultUrl(typeof location !== 'undefined' ? location : undefined),
  (url) => new WebSocket(url) as unknown as SocketLike,
  params.get('token'),
);

export type TabId = 'fixtures' | 'fx' | 'vc' | 'desk' | 'devices' | 'settings';

class AppState {
  /** Immutable snapshot of what the engine published: replaced, never mutated,
   *  so objects that did not change keep their identity across messages. */
  s = $state.raw<ClientState>(client.state);
  notices = $state<Notice[]>([]);
  /** Current screen (a local preference). */
  tab = $state<TabId>(pref<TabId>('tab', 'vc'));
  /** Virtual Console Map mode (Design mode only): clicking a widget learns a control for it. Not saved. */
  mapMode = $state(false);
  /** The widget a pending MIDI learn is for, if any. */
  learningWidget = $state<number | null>(null);

  /** The sandbox, as this client sees it (SPEC §8.5). */
  get sandbox(): SandboxView {
    return sandboxView(this.s.status, this.s.clientId);
  }
}

export const app = new AppState();

/** Switches screen. */
export function goto(tab: TabId) {
  app.tab = tab;
}
let lastStatus: unknown = null;
client.subscribe((s) => {
  app.s = s;
  // A new status carries the beat position: re-anchor the beat lamps.
  if (s.status && s.status !== lastStatus) {
    lastStatus = s.status;
    const tempo = s.runtime?.state.tempo;
    setBeatAnchor(tempo ? { beat: s.status.beat, at: performance.now(), bpm: tempo.bpm, beatsPerBar: tempo.beats_per_bar } : null);
  }
});

// Errors no request is waiting for (a refused sandbox request, a malformed message).
client.onProblem = (e) => notify(describeError(e), 'error');

let noticeId = 0;
const noticeTimers = new Map<number, ReturnType<typeof setTimeout>>();
export function notify(text: string, kind: NoticeKind = 'info') {
  const added = withNotice(app.notices, text, kind, noticeId + 1);
  if (added.id > noticeId) noticeId = added.id;
  app.notices = added.notices;
  const id = added.id;
  clearTimeout(noticeTimers.get(id));
  noticeTimers.set(
    id,
    setTimeout(() => {
      noticeTimers.delete(id);
      app.notices = app.notices.filter((n) => n.id !== id);
    }, kind === 'error' ? 8000 : 4000),
  );
}

/**
 * Sends a command and reports errors/warnings to the operator. `expected`:
 * a refusal that is no news to the operator, not reported.
 */
export async function run(command: Command, expected?: (e: ApiError) => boolean): Promise<boolean> {
  try {
    const warnings = await client.command(command);
    for (const w of warnings.slice(0, 3)) notify(w, 'warning');
    return true;
  } catch (e) {
    if (e instanceof CommandFailed && expected?.(e.error)) return false;
    notify(e instanceof CommandFailed ? e.message : String(e), 'error');
    return false;
  }
}

// ---- Local-only preferences (never influence the output) ----
export function pref<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(`klight.${key}`);
    return v === null ? fallback : (JSON.parse(v) as T);
  } catch {
    return fallback;
  }
}

export function setPref(key: string, value: unknown) {
  try {
    localStorage.setItem(`klight.${key}`, JSON.stringify(value));
  } catch {
    /* private mode */
  }
}
