// The 3D view: what changes with every DMX frame. It writes the instance
// matrices and colors of the beams from the flat buffer of the core
// (`StageDecoder.looks()`), with no allocation: scalars and the arrays given.
// The beam itself (origin, direction, half angle, colour, intensity) is the
// core's; only the length drawn and the strobe shape are choices of the view.

import { LOOK_FIELDS, strobeOn } from '../stage';
import type { SceneDescription } from './sceneBuilder';

const N = LOOK_FIELDS.length;
const F = Object.fromEntries(LOOK_FIELDS.map((k, i) => [k, i])) as Record<(typeof LOOK_FIELDS)[number], number>;
const FLAG_HAS_SPACE_BEAM = 16;

/** A beam that lights no floor is drawn this long, and none is drawn longer (metres). */
export const BEAM_LENGTH_M = 14;
/** How bright a beam is drawn at full intensity (additive blending). */
export const BEAM_GAIN = 0.5;
const MIN_LENGTH_M = 0.2;

/**
 * Writes the beam of every head. `matrices` has 16 floats and `colors` 3 per
 * head. A head with no beam (dark, closed, fixed) is collapsed to nothing.
 * Heads in `hidden` (a drag in progress) are collapsed too.
 */
export function updateBeams(
  looks: Float32Array,
  scene: SceneDescription,
  matrices: Float32Array,
  colors: Float32Array,
  nowMs: number,
  hidden?: ReadonlySet<number>,
): void {
  for (let i = 0; i < scene.count; i++) {
    const o = i * N;
    const m = i * 16;
    const c = i * 3;
    const flags = looks[o + F.flags] ?? 0;
    const intensity = looks[o + F.intensity] ?? 0;
    const fixture = scene.fixtures[i] ?? -1;
    const shown = (flags & FLAG_HAS_SPACE_BEAM) !== 0 && intensity > 0 && !(hidden?.has(fixture));
    if (!shown || o + N > looks.length) {
      matrices.fill(0, m, m + 16);
      colors[c] = 0;
      colors[c + 1] = 0;
      colors[c + 2] = 0;
      continue;
    }
    const dx = looks[o + F.dir_x] ?? 0;
    const dyStage = looks[o + F.dir_y] ?? 0;
    const dzStage = looks[o + F.dir_z] ?? 0;
    // View axes: y and z swapped.
    const dirX = dx;
    const dirY = dzStage;
    const dirZ = dyStage;
    const ox = (looks[o + F.origin_x] ?? 0) + (scene.cellOffsets[c] ?? 0);
    const oy = (looks[o + F.origin_z] ?? 0) + (scene.cellOffsets[c + 1] ?? 0);
    const oz = (looks[o + F.origin_y] ?? 0) + (scene.cellOffsets[c + 2] ?? 0);
    // Length: down to the floor when the beam reaches it, otherwise the default.
    let length = BEAM_LENGTH_M;
    if (dirY < -1e-3) length = Math.min(length, Math.max(0, oy) / -dirY);
    length = Math.max(MIN_LENGTH_M, length);
    const half = ((looks[o + F.cone_half] ?? 12.5) * Math.PI) / 180;
    const radius = length * Math.tan(half);
    // The cone points along -y in its own frame: its y axis is -direction.
    const yx = -dirX;
    const yy = -dirY;
    const yz = -dirZ;
    // A helper not parallel to the axis, then x = helper × y (normalised) and z = x × y.
    const useZ = Math.abs(yx) > 0.9;
    const hx = useZ ? 0 : 1;
    const hz = useZ ? 1 : 0;
    let xx = -hz * yy; // (h × y).x = hy*yz - hz*yy with hy = 0
    let xy = hz * yx - hx * yz;
    let xz = hx * yy;
    const xl = Math.hypot(xx, xy, xz) || 1;
    xx /= xl;
    xy /= xl;
    xz /= xl;
    const zx = xy * yz - xz * yy;
    const zy = xz * yx - xx * yz;
    const zz = xx * yy - xy * yx;
    matrices[m] = xx * radius;
    matrices[m + 1] = xy * radius;
    matrices[m + 2] = xz * radius;
    matrices[m + 3] = 0;
    matrices[m + 4] = yx * length;
    matrices[m + 5] = yy * length;
    matrices[m + 6] = yz * length;
    matrices[m + 7] = 0;
    matrices[m + 8] = zx * radius;
    matrices[m + 9] = zy * radius;
    matrices[m + 10] = zz * radius;
    matrices[m + 11] = 0;
    matrices[m + 12] = ox;
    matrices[m + 13] = oy;
    matrices[m + 14] = oz;
    matrices[m + 15] = 1;
    const lit = strobeOn(looks[o + F.strobe_hz] ?? 0, nowMs) ? BEAM_GAIN * Math.min(1, intensity) : 0;
    colors[c] = (looks[o + F.r] ?? 1) * lit;
    colors[c + 1] = (looks[o + F.g] ?? 1) * lit;
    colors[c + 2] = (looks[o + F.b] ?? 1) * lit;
  }
}
