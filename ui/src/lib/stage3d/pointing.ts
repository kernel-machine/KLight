// "Point here" in the 3D view: from the heads selected and a point on the
// stage to the commands that aim them. The angles come from the core
// (`StageDecoder.aim`); this only chooses the heads and builds the commands.
import type { StageHeadInfo } from '../core';
import type { Command } from '../protocol';

/** What the decoder offers: the angles that aim head `index` at `target`. */
export interface Aimer {
  aim(index: number, target: readonly [number, number, number]): [number, number] | null;
}

export interface Pointing {
  commands: Command[];
  /** Heads that cannot point there: out of the range of pan or tilt, or fixed. */
  unreachable: number;
}

/**
 * One `programmer_set` per selected head that can be aimed at `target` (stage
 * axes, metres). A head that cannot reach it (a fixed one never can) is counted.
 */
export function pointCommands(heads: readonly StageHeadInfo[], selected: ReadonlySet<number>, aimer: Aimer, target: readonly [number, number, number]): Pointing {
  const out: Pointing = { commands: [], unreachable: 0 };
  heads.forEach((h, i) => {
    if (!selected.has(h.fixture)) return;
    const angles = aimer.aim(i, target);
    if (!angles) {
      out.unreachable++;
      return;
    }
    const [pan, tilt] = angles;
    out.commands.push({
      type: 'programmer_set',
      target: h.heads > 1 ? { type: 'head', id: h.fixture, head: h.head } : { type: 'fixture', id: h.fixture },
      value: { type: 'position', pan, tilt },
    });
  });
  return out;
}
