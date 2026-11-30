import { app, client, notify, run } from './app.svelte';
import { LearnCancelled } from './client';
import { withLearned } from './inputs';
import { describeInputMessage, describeInputTarget, mappingConflicts } from './show';
import type { InputTarget } from './protocol';

/**
 * Learns one control for `target`; asks before adding a second use of a
 * control. With `replace` (a mapping id) that mapping takes the new control
 * instead of a new one being added. Returns true if the control was mapped.
 */
export async function learnMapping(target: InputTarget, opts: { signal: AbortSignal; replace?: number }): Promise<boolean> {
  notify('Move or press a control on the controller…', 'info');
  try {
    const l = await client.learn({ signal: opts.signal });
    // Read the latest show: mappings may have changed while waiting.
    const show = app.s.show;
    if (!show) return false;
    const others = opts.replace === undefined ? show.input_mappings : show.input_mappings.filter((m) => m.id !== opts.replace);
    const { same, others: clashes } = mappingConflicts(others, l.device, l.message, target, show.virtual_console);
    const what = describeInputTarget(show, target);
    if (same) {
      notify(`${describeInputMessage(l.message)} is already mapped to ${what}`, 'warning');
      return false;
    }
    if (clashes.length) {
      const used = clashes.map((m) => describeInputTarget(show, m.target)).join(', ');
      const ok = window.confirm(
        `${describeInputMessage(l.message)} on ${l.device} is already mapped to ${used}.\n\nMap it to ${what} too? The control will drive both, and its LED shows the first mapping only.`,
      );
      if (!ok) return false;
    }
    if (!(await run({ type: 'set_input_mappings', mappings: withLearned(show.input_mappings, l, target, opts.replace) }))) return false;
    notify(`Mapped ${describeInputMessage(l.message)} on ${l.device}`, 'info');
    return true;
  } catch (e) {
    if (!(e instanceof LearnCancelled)) throw e;
    if (e.reason !== 'cancelled') notify(`MIDI learn stopped: ${e.message}`, 'warning');
    return false;
  }
}
