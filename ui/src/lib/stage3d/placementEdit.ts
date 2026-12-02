// The 3D editor: from where the fixtures were when a drag started and what
// the gizmo did, to the placements to send. Pure, so it is tested without
// WebGL. The angles are never worked out here: a turn is composed as a
// matrix and the core gives back the angles (`poseAngles`, closest to the
// previous ones).
//
// Deltas are in stage axes (x right, y towards the audience, z up).

import { poseAngles, poseMatrix } from '../core';
import type { StagePlacement } from '../protocol';

export type Matrix9 = readonly number[]; // 3×3 by rows

const round = (v: number, step: number) => (step > 0 ? Math.round(v / step) * step : v);
const round2 = (v: number) => Math.round(v * 100) / 100;

/** `a · b` for 3×3 matrices by rows. */
export function mul9(a: Matrix9, b: Matrix9): number[] {
  const out: number[] = [];
  for (let r = 0; r < 3; r++) {
    for (let c = 0; c < 3; c++) {
      let sum = 0;
      for (let k = 0; k < 3; k++) sum += (a[r * 3 + k] ?? 0) * (b[k * 3 + c] ?? 0);
      out.push(sum);
    }
  }
  return out;
}

/**
 * The placements moved by `delta` (metres, stage axes). `snap` is a grid step
 * in metres for the position (0: none); the height is never below the floor.
 * The delta is snapped as a whole (per axis that moved), so the group keeps its shape.
 */
export function translateEdit(start: readonly StagePlacement[], delta: readonly [number, number, number], snap = 0): StagePlacement[] {
  const [dx, dy, dz] = delta;
  const ref = start[0];
  // Snap the delta so that the first fixture lands on the grid.
  // An axis that did not move is left alone, so a drag along x never nudges y or z.
  const along = (from: number, d: number) => (ref && snap > 0 && Math.abs(d) > 1e-6 ? round(from + d, snap) - from : d);
  const sx = along(ref?.x_m ?? 0, dx);
  const sy = along(ref?.y_m ?? 0, dy);
  const sz = along(ref?.height_m ?? 0, dz);
  return start.map((p) => ({ ...p, x_m: round2(p.x_m + sx), y_m: round2(p.y_m + sy), height_m: Math.max(0, round2(p.height_m + sz)) }));
}

/**
 * Every fixture turned in place by the rotation `delta` (a 3×3 by rows in stage
 * axes). `snapDeg` rounds the resulting yaw, pitch and roll (0: none).
 */
export function rotateEdit(start: readonly StagePlacement[], delta: Matrix9, snapDeg = 0): StagePlacement[] {
  return start.map((p) => {
    const current = poseMatrix(p.rotation_deg, p.pitch_deg, p.roll_deg);
    const next = mul9(delta, current);
    const [yaw, pitch, roll] = poseAngles(next, [p.rotation_deg, p.pitch_deg, p.roll_deg]);
    const a = (v: number | undefined) => round2(round(v ?? 0, snapDeg));
    return { ...p, rotation_deg: a(yaw), pitch_deg: a(pitch), roll_deg: a(roll) };
  });
}

/** What changed, so that nothing is sent when the gizmo came back where it started. */
export function changed(before: readonly StagePlacement[], after: readonly StagePlacement[]): boolean {
  return after.some((p, i) => {
    const b = before[i];
    return !b || b.x_m !== p.x_m || b.y_m !== p.y_m || b.height_m !== p.height_m || b.rotation_deg !== p.rotation_deg || b.pitch_deg !== p.pitch_deg || b.roll_deg !== p.roll_deg;
  });
}
