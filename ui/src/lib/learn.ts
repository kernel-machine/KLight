import { app, client, notify, run } from './app.svelte';
import { askConfirm } from './dialogs.svelte';
import { LearnCancelled } from './client';
import { inputMessageRefusal, keyboardDevice } from './core';
import { keyMessage } from './keyboard';
import { withLearned } from './inputs';
import { describeInputMessage, describeInputTarget, mappingConflicts } from './show';
import type { InputMessage, InputTarget } from './protocol';

/**
 * Learns one control for `target`; asks before adding a second use of a
 * control. With `replace` (a mapping id) that mapping takes the new control
 * instead of a new one being added. Returns true if the control was mapped.
 */
export async function learnMapping(target: InputTarget, opts: { signal: AbortSignal; replace?: number }): Promise<boolean> {
  notify('Move or press a control on the controller…', 'info');
  try {
    return await commitLearned(await client.learn({ signal: opts.signal }), target, opts.replace);
  } catch (e) {
    if (!(e instanceof LearnCancelled)) throw e;
    if (e.reason !== 'cancelled') notify(`MIDI learn stopped: ${e.message}`, 'warning');
    return false;
  } finally {
    // In the sandbox the control is held back from the live until now.
    client.learnEnd();
  }
}

/** Learns a key of this keyboard for `target`, like `learnMapping` does a controller. */
export async function learnKey(target: InputTarget, opts: { signal: AbortSignal; replace?: number }): Promise<boolean> {
  notify('Press a key (Esc to cancel)…', 'info');
  const message = await nextKey(opts.signal);
  if (!message) return false;
  const why = inputMessageRefusal(message);
  if (why) {
    notify(why, 'warning');
    return false;
  }
  return commitLearned({ device: keyboardDevice(), message }, target, opts.replace);
}

/** The next key pressed with its modifiers; null if cancelled by `signal` or Esc. */
function nextKey(signal: AbortSignal): Promise<InputMessage | null> {
  return new Promise((resolve) => {
    const done = (m: InputMessage | null) => {
      window.removeEventListener('keydown', onkey, true);
      signal.removeEventListener('abort', onabort);
      resolve(m);
    };
    const onabort = () => done(null);
    const onkey = (e: KeyboardEvent) => {
      // A modifier alone is not a key: wait for the key it goes with.
      const m = keyMessage(e);
      if (e.code === 'Escape') done(null);
      else if (m) done(m);
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener('keydown', onkey, true);
    signal.addEventListener('abort', onabort, { once: true });
  });
}

async function commitLearned(l: { device: string; message: InputMessage }, target: InputTarget, replace?: number): Promise<boolean> {
  // Read the latest show: mappings may have changed while waiting.
  const show = app.s.show;
  if (!show) return false;
  const others = replace === undefined ? show.input_mappings : show.input_mappings.filter((m) => m.id !== replace);
  const { same, others: clashes } = mappingConflicts(others, l.device, l.message, target, show.virtual_console);
  const what = describeInputTarget(show, target);
  if (same) {
    notify(`${describeInputMessage(l.message)} is already mapped to ${what}`, 'warning');
    return false;
  }
  if (clashes.length) {
    const used = clashes.map((m) => describeInputTarget(show, m.target)).join(', ');
    const led = l.device === keyboardDevice() ? '' : ', and its LED shows the first mapping only';
    const ok = await askConfirm(`${describeInputMessage(l.message)} on ${l.device} is already mapped to ${used}.\n\nMap it to ${what} too? The control will drive both${led}.`, { title: 'Control already mapped', okLabel: 'Map both' });
    if (!ok) return false;
  }
  if (!(await run({ type: 'set_input_mappings', mappings: withLearned(show.input_mappings, l, target, replace) }))) return false;
  notify(`Mapped ${describeInputMessage(l.message)} on ${l.device}`, 'info');
  return true;
}
