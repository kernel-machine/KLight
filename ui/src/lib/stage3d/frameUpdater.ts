// The 3D view: what changes with every DMX frame. It writes the instance
// matrices and colors of the beams from the flat buffer of the core
// (`StageDecoder.looks()`), with no allocation: scalars and the arrays given.
// The beam itself (origin, direction, half angle, colour, intensity) is the
// core's; only the length drawn, the strobe shape and the fade of a beam the
// camera is inside are choices of the view.

import { FLAG_HAS_SPACE_BEAM, LOOK_FIELDS, strobeOn } from '../stage';
import { viewColumnsFlat, type SceneDescription } from './sceneBuilder';

const N = LOOK_FIELDS.length;
const F = Object.fromEntries(LOOK_FIELDS.map((k, i) => [k, i])) as Record<(typeof LOOK_FIELDS)[number], number>;

/** A beam that lights no floor is drawn this long, and none is drawn longer (metres). */
export const BEAM_LENGTH_M = 14;
/** How bright a beam is drawn at full intensity (additive blending). */
export const BEAM_GAIN = 0.5;
const MIN_LENGTH_M = 0.2;
/**
 * How bright a beam is drawn, as a part of its usual brightness, when the
 * camera is well inside its cone. Seen from inside, the wall of the cone
 * covers the whole view in its color and hides the other lights.
 */
export const BEAM_INSIDE_GAIN = 0.12;
/**
 * The fade from full to `BEAM_INSIDE_GAIN` as the camera goes into the cone,
 * as distances from its axis over the radius of the cone there: it starts
 * outside the wall and ends inside it, so crossing the wall gives no jump.
 */
const FADE_FROM = 1.3;
const FADE_TO = 0.6;
/**
 * Past the open end of a beam that lights no floor, its base still covers the
 * view from close by: the fade goes on, and ends this many times the radius of
 * the base past it (at least `FADE_PAST_END_MIN_M`).
 */
const FADE_PAST_END = 2;
const FADE_PAST_END_MIN_M = 0.5;

const smoothstep = (t: number) => {
  const u = Math.min(1, Math.max(0, t));
  return u * u * (3 - 2 * u);
};

/**
 * How bright the beam is drawn, `BEAM_INSIDE_GAIN..1`, with the camera at
 * `(cx, cy, cz)`: 1 when the camera is out of the cone (or behind its apex),
 * less as it goes in towards the axis. Past the end it comes back to 1 over
 * a band, so leaving by the open end gives no jump either.
 */
function insideFade(
  cx: number, cy: number, cz: number,
  ox: number, oy: number, oz: number,
  dx: number, dy: number, dz: number,
  length: number, tanHalf: number,
): number {
  const px = cx - ox;
  const py = cy - oy;
  const pz = cz - oz;
  const along = px * dx + py * dy + pz * dz;
  if (along <= 0) return 1;
  // Past the end the cone stops widening: the radius of its base.
  const radius = Math.min(along, length) * tanHalf;
  if (radius <= 0) return 1;
  let ends = 1;
  if (along > length) {
    const band = Math.max(FADE_PAST_END_MIN_M, FADE_PAST_END * radius);
    ends = 1 - smoothstep((along - length) / band);
    if (ends <= 0) return 1;
  }
  const off = Math.hypot(px - dx * along, py - dy * along, pz - dz * along) / radius;
  if (off >= FADE_FROM) return 1;
  const s = smoothstep((FADE_FROM - off) / (FADE_FROM - FADE_TO));
  return 1 - (1 - BEAM_INSIDE_GAIN) * s * ends;
}

/**
 * Writes the beam of every head. `matrices` has 16 floats and `colors` 3 per
 * head. A head with no beam (dark, closed, fixed) is collapsed to nothing.
 * Heads in `hidden` (a drag in progress) are collapsed too. With `camera`
 * (its position, view axes), a beam the camera is inside is drawn faint.
 */
export function updateBeams(
  looks: Float32Array,
  scene: SceneDescription,
  matrices: Float32Array,
  colors: Float32Array,
  nowMs: number,
  hidden?: ReadonlySet<number>,
  camera?: { readonly x: number; readonly y: number; readonly z: number },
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
    // The origin already includes the cell of a multi-head fixture (core).
    const ox = looks[o + F.origin_x] ?? 0;
    const oy = looks[o + F.origin_z] ?? 0;
    const oz = looks[o + F.origin_y] ?? 0;
    // Length: down to the floor when the beam reaches it, otherwise the default.
    let length = BEAM_LENGTH_M;
    if (dirY < -1e-3) length = Math.min(length, Math.max(0, oy) / -dirY);
    length = Math.max(MIN_LENGTH_M, length);
    const half = ((looks[o + F.cone_half] ?? 12.5) * Math.PI) / 180;
    const tanHalf = Math.tan(half);
    const radius = length * tanHalf;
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
    const fade = camera ? insideFade(camera.x, camera.y, camera.z, ox, oy, oz, dirX, dirY, dirZ, length, tanHalf) : 1;
    const lit = strobeOn(looks[o + F.strobe_hz] ?? 0, nowMs) ? BEAM_GAIN * Math.min(1, intensity) * fade : 0;
    colors[c] = (looks[o + F.r] ?? 1) * lit;
    colors[c + 1] = (looks[o + F.g] ?? 1) * lit;
    colors[c + 2] = (looks[o + F.b] ?? 1) * lit;
  }
}

/**
 * Writes the yoke and the head of every moving head from the rotations of the
 * core (`yoke_*`, `head_*`): the yoke turns with pan, the head with tilt on
 * top of it. `yokes` and `heads` have 16 floats per head. A head that cannot
 * move, or is in `hidden` (a drag in progress), is collapsed to nothing.
 */
export function updateParts(
  looks: Float32Array,
  scene: SceneDescription,
  yokes: Float32Array,
  heads: Float32Array,
  hidden?: ReadonlySet<number>,
): void {
  const yokeAt = F.yoke_0;
  const headAt = F.head_0;
  for (let i = 0; i < scene.count; i++) {
    const m = i * 16;
    const o = i * N;
    if (!scene.moving[i] || hidden?.has(scene.fixtures[i] ?? -1) || o + N > looks.length) {
      yokes.fill(0, m, m + 16);
      heads.fill(0, m, m + 16);
      continue;
    }
    const sc = scene.scales[i] ?? 1;
    const pivot = scene.pivots[i] ?? 0;
    const ax = scene.anchors[i * 3] ?? 0;
    const ay = scene.anchors[i * 3 + 1] ?? 0;
    const az = scene.anchors[i * 3 + 2] ?? 0;
    const yoke = viewColumnsFlat(looks, o + yokeAt);
    const head = viewColumnsFlat(looks, o + headAt);
    for (let k = 0; k < 9; k++) {
      yokes[m + Math.floor(k / 3) * 4 + (k % 3)] = (yoke[k] ?? 0) * sc;
      heads[m + Math.floor(k / 3) * 4 + (k % 3)] = (head[k] ?? 0) * sc;
    }
    yokes[m + 15] = heads[m + 15] = 1;
    yokes[m + 12] = ax;
    yokes[m + 13] = ay;
    yokes[m + 14] = az;
    // The head turns about the tilt axis, along the pan axis (the yoke's y) from the mounting point.
    heads[m + 12] = ax + (yoke[3] ?? 0) * pivot;
    heads[m + 13] = ay + (yoke[4] ?? 0) * pivot;
    heads[m + 14] = az + (yoke[5] ?? 0) * pivot;
  }
}
