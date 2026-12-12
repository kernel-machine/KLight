// The highlight: a light at full, in white where it mixes colors, to find it
// on stage. Sent as a preview (stores nothing), so it needs Design mode.
import { valueSupport } from './core';
import type { SceneValue, Show, Target } from './protocol';

/** The scene values that light these fixtures at full. */
export function highlightValues(show: Show, ids: number[]): SceneValue[] {
  return ids.flatMap((id): SceneValue[] => {
    const target: Target = { type: 'fixture', id };
    const color = valueSupport(show, [id]).color;
    return [
      { target, value: { type: 'explicit', value: { type: 'intensity', level: 1 } } },
      ...(color ? [{ target, value: { type: 'explicit', value: { type: 'color', color: { r: 1, g: 1, b: 1 } } } } as SceneValue] : []),
    ];
  });
}
