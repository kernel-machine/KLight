import type { RunMode } from './protocol';

/** How long a single shot rests at its end in a preview, in cycles. */
export const SINGLE_SHOT_REST = 0.5;

/**
 * Cycle position shown by a preview `ms` into its animation. Loop and
 * ping-pong run on; a single shot plays its cycle, rests at the end (the
 * engine holds it there) and starts again, so the preview can be watched.
 */
export function previewTurns(ms: number, periodMs: number, runMode: RunMode): number {
  if (!(periodMs > 0)) return 0;
  const turns = ms / periodMs;
  return runMode === 'SingleShot' ? turns % (1 + SINGLE_SHOT_REST) : turns;
}
