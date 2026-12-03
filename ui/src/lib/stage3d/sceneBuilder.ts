// The 3D view: what is fixed while the show does not change. A pure function
// from the heads of the core to the transforms of the bodies, so it is
// tested without WebGL. The pose itself (position, rotation matrix, size of
// the body) comes from the core; here it is only laid out for three.js.
//
// The stage has x to the right, y towards the audience and z up; three.js
// has y up. `toView` swaps y and z everywhere, for points, directions and
// rotation matrices alike (the swap is its own inverse).

import type { StageHeadInfo } from '../core';
import { BASE_M } from './parts';

/** Body size when the definition does not give one (metres): width, height along the beam, depth. */
export const DEFAULT_BODY_M: readonly [number, number, number] = [0.3, 0.35, 0.3];
export const toView = (v: readonly [number, number, number]): [number, number, number] => [v[0], v[2], v[1]];

export interface SceneDescription {
  count: number;
  /** One fixture id per head, to find the fixture that was clicked. */
  fixtures: number[];
  /** 16 floats per head, column-major: the body (a moving head: its base block) as a unit box scaled to its size. */
  bodyMatrices: Float32Array;
  /** 16 floats per head: the clamp of a hung fixture, collapsed for any other. */
  clampMatrices: Float32Array;
  /** 3 floats per head: the mounting point, in view axes. */
  positions: Float32Array;
  /** 3 floats per head: where the models are anchored, in view axes: the mounting point plus the cell of a multi-head fixture. */
  anchors: Float32Array;
  /** Per head: has a yoke and a head that turn (the core says so). */
  moving: boolean[];
  /** Per head: the scale of the models of a moving head, and where its tilt axis is from the mounting point (metres), from the core. */
  scales: Float32Array;
  pivots: Float32Array;
}

/** `rotation` maps the frame of the head to the stage: conjugated by the swap it maps it to the view. */
export function viewColumns(r: number[][]): number[] {
  const at = (i: number, j: number) => r[i]?.[j] ?? 0;
  // Row/column indices go through the swap 0→0, 1→2, 2→1.
  const s = [0, 2, 1];
  const out: number[] = [];
  for (const c of s) for (const row of s) out.push(at(row, c));
  return out; // column-major 3×3 of the view rotation
}

/** Same for a rotation given as 9 floats by rows (the look buffer). */
export function viewColumnsFlat(m: ArrayLike<number>, at: number): number[] {
  const s = [0, 2, 1];
  const out: number[] = [];
  for (const c of s) for (const row of s) out.push(m[at + row * 3 + c] ?? 0);
  return out;
}

const ZERO16 = new Array<number>(16).fill(0);

export function buildScene(heads: readonly StageHeadInfo[]): SceneDescription {
  const n = heads.length;
  const bodyMatrices = new Float32Array(n * 16);
  const clampMatrices = new Float32Array(n * 16);
  const positions = new Float32Array(n * 3);
  const anchors = new Float32Array(n * 3);
  const scales = new Float32Array(n).fill(1);
  const pivots = new Float32Array(n);
  heads.forEach((h, i) => {
    const rot = viewColumns(h.pose.rotation);
    const [bw, bd, bh] = h.pose.body_m;
    const size = (v: number | undefined, d: number) => (v && v > 0 ? v : d);
    const [px, py, pz] = toView([h.pose.position[0] ?? 0, h.pose.position[1] ?? 0, h.pose.position[2] ?? 0]);
    // Cells of a multi-head fixture: the core says where each one sits.
    const [ox, oy, oz] = toView([h.cell_offset_space_m[0] ?? 0, h.cell_offset_space_m[1] ?? 0, h.cell_offset_space_m[2] ?? 0]);
    positions.set([px, py, pz], i * 3);
    anchors.set([px + ox, py + oy, pz + oz], i * 3);
    const axis = [rot[3] ?? 0, rot[4] ?? 0, rot[5] ?? 0];
    // Columns: x axis * width, y axis (beam) * height, z axis * depth, translation.
    const place = (w: number, hgt: number, d: number, centre: number): number[] => [
      (rot[0] ?? 0) * w, (rot[1] ?? 0) * w, (rot[2] ?? 0) * w, 0,
      (axis[0] ?? 0) * hgt, (axis[1] ?? 0) * hgt, (axis[2] ?? 0) * hgt, 0,
      (rot[6] ?? 0) * d, (rot[7] ?? 0) * d, (rot[8] ?? 0) * d, 0,
      px + ox + (axis[0] ?? 0) * centre, py + oy + (axis[1] ?? 0) * centre, pz + oz + (axis[2] ?? 0) * centre, 1,
    ];
    if (h.moving) {
      // A moving head: a flat base block at the mounting point; the yoke and the head turn with the DMX.
      const sc = h.model.scale;
      scales[i] = sc;
      pivots[i] = h.model.pivot_m * sc;
      bodyMatrices.set(place(BASE_M[0] * sc, BASE_M[1] * sc, BASE_M[2] * sc, (BASE_M[1] * sc) / 2), i * 16);
    } else {
      // Any other fixture: its body hangs from the mounting point along the beam axis.
      const sy = size(bh, DEFAULT_BODY_M[1]);
      bodyMatrices.set(place(size(bw, DEFAULT_BODY_M[0]), sy, size(bd, DEFAULT_BODY_M[2]), sy / 2), i * 16);
    }
    // A clamp on the truss side of a hung fixture: what tells a hung head from a standing one.
    const sc = scales[i] ?? 1;
    clampMatrices.set(
      h.mount === 'Hung' ? place(sc, sc, sc, 0) : ZERO16,
      i * 16,
    );
  });
  return { count: n, fixtures: heads.map((h) => h.fixture), bodyMatrices, clampMatrices, positions, anchors, moving: heads.map((h) => h.moving), scales, pivots };
}

