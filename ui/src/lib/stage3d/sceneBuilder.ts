// The 3D view: what is fixed while the show does not change. A pure function
// from the heads of the core to the transforms of the bodies, so it is
// tested without WebGL. The pose itself (position, rotation matrix, size of
// the body) comes from the core; here it is only laid out for three.js.
//
// The stage has x to the right, y towards the audience and z up; three.js
// has y up. `toView` swaps y and z everywhere, for points, directions and
// rotation matrices alike (the swap is its own inverse).

import type { StageHeadInfo } from '../core';

/** Body size when the definition does not give one (metres): width, height along the beam, depth. */
export const DEFAULT_BODY_M: readonly [number, number, number] = [0.3, 0.35, 0.3];
/** Distance between the cells of a fixture with several heads, as in the 2D view. */
export const CELL_SPACING_M = 0.3;

export const toView = (v: readonly [number, number, number]): [number, number, number] => [v[0], v[2], v[1]];

export interface SceneDescription {
  count: number;
  /** One fixture id per head, to find the fixture that was clicked. */
  fixtures: number[];
  /** 16 floats per head, column-major: the body as a unit box scaled to its size. */
  bodyMatrices: Float32Array;
  /** 3 floats per head: where the heads of a fixture are shifted from its mounting point, in view axes. */
  cellOffsets: Float32Array;
  /** 3 floats per head: the mounting point, in view axes. */
  positions: Float32Array;
}

/** `rotation` maps the frame of the head to the stage: conjugated by the swap it maps it to the view. */
function viewColumns(r: number[][]): number[] {
  const at = (i: number, j: number) => r[i]?.[j] ?? 0;
  // Row/column indices go through the swap 0→0, 1→2, 2→1.
  const s = [0, 2, 1];
  const out: number[] = [];
  for (const c of s) for (const row of s) out.push(at(row, c));
  return out; // column-major 3×3 of the view rotation
}

export function buildScene(heads: readonly StageHeadInfo[]): SceneDescription {
  const n = heads.length;
  const bodyMatrices = new Float32Array(n * 16);
  const cellOffsets = new Float32Array(n * 3);
  const positions = new Float32Array(n * 3);
  heads.forEach((h, i) => {
    const rot = viewColumns(h.pose.rotation);
    const [bw, bd, bh] = h.pose.body_m;
    const size = (v: number | undefined, d: number) => (v && v > 0 ? v : d);
    // Body: in the frame of the head x is the width, y the depth and z the beam axis.
    // In view axes that is x, z, y: the box is built with its height on view y.
    const sx = size(bw, DEFAULT_BODY_M[0]);
    const sy = size(bh, DEFAULT_BODY_M[1]);
    const sz = size(bd, DEFAULT_BODY_M[2]);
    const [px, py, pz] = toView([h.pose.position[0] ?? 0, h.pose.position[1] ?? 0, h.pose.position[2] ?? 0]);
    // Cells of a multi-head fixture are spread along the width of the head.
    const shift = (h.head - (h.heads - 1) / 2) * (h.heads > 1 ? CELL_SPACING_M : 0);
    const ox = (rot[0] ?? 0) * shift;
    const oy = (rot[1] ?? 0) * shift;
    const oz = (rot[2] ?? 0) * shift;
    cellOffsets.set([ox, oy, oz], i * 3);
    positions.set([px, py, pz], i * 3);
    // The body hangs from the mounting point along the beam axis (column 1 of the view rotation).
    const half = sy / 2;
    const cx = px + ox + (rot[3] ?? 0) * half;
    const cy = py + oy + (rot[4] ?? 0) * half;
    const cz = pz + oz + (rot[5] ?? 0) * half;
    // Columns: x axis * width, y axis (beam) * height, z axis * depth, translation.
    bodyMatrices.set(
      [
        (rot[0] ?? 0) * sx, (rot[1] ?? 0) * sx, (rot[2] ?? 0) * sx, 0,
        (rot[3] ?? 0) * sy, (rot[4] ?? 0) * sy, (rot[5] ?? 0) * sy, 0,
        (rot[6] ?? 0) * sz, (rot[7] ?? 0) * sz, (rot[8] ?? 0) * sz, 0,
        cx, cy, cz, 1,
      ],
      i * 16,
    );
  });
  return { count: n, fixtures: heads.map((h) => h.fixture), bodyMatrices, cellOffsets, positions };
}
