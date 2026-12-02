import { describe, expect, it } from 'vitest';
import { editCommand, moveCommand, newPlacement, placeGroupCommand, placeRowCommand, snapDelta, unplaceCommand, unplacedFixtures } from './stageLayout';
import type { FixtureGroup, Show } from './protocol';

const fixture = (id: number) => ({ id, name: `f${id}` });
const show = {
  fixtures: [fixture(1), fixture(2), fixture(3)],
  stage: { width_m: 12, depth_m: 8, fixtures: [newPlacement(1, 2, 2), { ...newPlacement(2, 4, 2), height_m: 7, rotation_deg: 90, mount: 'Standing' as const }] },
} as unknown as Show;

describe('stage layout commands', () => {
  it('a drag of several fixtures is one command with all of them', () => {
    const c = moveCommand(show, new Set([1, 2]), 1.234, -0.5);
    expect(c?.placements.map((p) => [p.fixture, p.x_m, p.y_m])).toEqual([[1, 3.23, 1.5], [2, 5.23, 1.5]]);
    expect(moveCommand(show, new Set([1]), 0, 0)).toBeNull();
    expect(moveCommand(show, new Set([3]), 1, 1)).toBeNull();
  });

  it('snaps the grabbed fixture to the grid and moves the others by the same step', () => {
    expect(snapDelta({ x: 2, y: 2 }, 0.4, 0.6, 0.5)).toEqual([0.5, 0.5]);
    const [dx, dy] = snapDelta({ x: 2, y: 2 }, 0.4, 0.6, 0);
    expect(dx).toBeCloseTo(0.4);
    expect(dy).toBeCloseTo(0.6);
  });

  it('edits height, rotation and mount without moving', () => {
    const c = editCommand(show, new Set([1]), { rotation_deg: 45 });
    expect(c?.placements).toEqual([{ ...newPlacement(1, 2, 2), rotation_deg: 45 }]);
  });

  it('edits pitch and roll of the whole selection in one command', () => {
    const c = editCommand(show, new Set([1, 2]), { pitch_deg: 90, roll_deg: -15 });
    expect(c?.placements.map((p) => [p.pitch_deg, p.roll_deg])).toEqual([[90, -15], [90, -15]]);
  });

  it('lists what is not on the plan', () => {
    expect(unplacedFixtures(show)).toEqual([{ id: 3, name: 'f3' }]);
  });

  it('places a group from its grid, once per fixture, keeping what was set', () => {
    const group = { id: 1, name: 'g', grid_width: 2, grid_height: 2, members: [{ fixture: 2, head: 0, grid: null }, { fixture: 3, head: 0, grid: null }, { fixture: 3, head: 1, grid: null }] } as unknown as FixtureGroup;
    const layout = { width: 2, height: 2, positions: [{ x: 0, y: 0 }, { x: 1, y: 0 }, { x: 0, y: 1 }] };
    const c = placeGroupCommand(show, group, layout, { x: 1, y: 1 }, 2);
    expect(c?.placements).toEqual([
      { fixture: 2, x_m: 1, y_m: 1, height_m: 7, rotation_deg: 90, mount: 'Standing', pitch_deg: 0, roll_deg: 0 },
      newPlacement(3, 3, 1),
    ]);
  });

  it('puts many fixtures in rows that fit the width', () => {
    const c = placeRowCommand([1, 2, 3, 4], { w: 4, d: 8 }, 1.5);
    expect(c?.placements.map((p) => [p.x_m, p.y_m])).toEqual([[0.5, 1], [2, 1], [3.5, 1], [2, 2.5]]);
    expect(c?.placements).toHaveLength(4);
    expect(c?.placements.every((p) => p.x_m >= 0 && p.x_m <= 4)).toBe(true);
    expect(placeRowCommand([], { w: 4, d: 8 })).toBeNull();
  });

  it('unplaces by id', () => {
    expect(unplaceCommand(new Set([2]))).toEqual({ type: 'unplace_fixtures', fixtures: [2] });
    expect(unplaceCommand(new Set())).toBeNull();
  });
});
