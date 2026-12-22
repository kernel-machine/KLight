import { BoxGeometry, InstancedMesh, Matrix4, MeshBasicMaterial, Raycaster, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { StageDecoder } from '../core';
import { updateBeams, updateParts, BEAM_INSIDE_GAIN, BEAM_LENGTH_M } from './frameUpdater';
import { changed, mul9, rotateEdit, translateEdit } from './placementEdit';
import { forgetCamera, rememberCamera, rememberedCamera } from './cameraMemory';
import { LENS_M, PIVOT_M } from './parts';
import { LOOK_FIELDS } from '../stage';
import { fixturePicker, PICK_RADIUS_PX, pickNear } from './pick';
import { pointCommands } from './pointing';
import { buildScene } from './sceneBuilder';
import { show } from './testShow';

const near = (a: number, b: number, eps = 1e-3) => Math.abs(a - b) < eps;

function lit(placement: Partial<import('../protocol').StagePlacement> = {}, bytes: number[] = [255, 255, 0, 0, 128, 128]) {
  const d = new StageDecoder(show(true, placement));
  d.setFrame(1, Uint8Array.from(bytes));
  d.decode();
  const scene = buildScene(d.heads());
  return { d, scene, looks: d.looks() };
}

describe('sceneBuilder', () => {
  it('lays a head out in view axes (y up) from the pose of the core', () => {
    const { scene } = lit();
    expect(scene.count).toBe(1);
    expect(scene.moving).toEqual([true]);
    expect(Array.from(scene.positions)).toEqual([3, 5, 2]);
    // A moving head: a flat base block at the mounting point; a hung one hangs below it.
    const m = scene.bodyMatrices;
    expect(near(m[13] ?? 0, 5 - 0.04)).toBe(true);
    expect(near(m[12] ?? 0, 3) && near(m[14] ?? 0, 2)).toBe(true);
    expect(near(Math.abs(m[0] ?? 0), 0.34)).toBe(true);
  });

  it('a fixture that cannot move keeps its whole body, hanging from the mounting point', () => {
    const d = new StageDecoder(show(true, {}, { pan: 0, tilt: 0 }));
    const scene = buildScene(d.heads());
    expect(scene.moving).toEqual([false]);
    expect(near(scene.bodyMatrices[13] ?? 0, 5 - 0.175)).toBe(true);
  });

  it('a hung head has a clamp above its mounting point, a standing one has none', () => {
    const hung = lit().scene;
    // The clamp is at the mounting point and its stem goes up (the model's -y is the truss side).
    expect(near(hung.clampMatrices[13] ?? 0, 5)).toBe(true);
    expect((hung.clampMatrices[5] ?? 0) < 0 || (hung.clampMatrices[4] ?? 0) < 0 || (hung.clampMatrices[6] ?? 0) < 0).toBe(true);
    // Its model axis +y (the beam side) points down in the view; the clamp lies on the opposite side.
    expect(near(hung.clampMatrices[5] ?? 0, -1)).toBe(true);
    const standing = lit({ mount: 'Standing' }).scene;
    expect(Array.from(standing.clampMatrices).every((v) => v === 0)).toBe(true);
    // A standing head's model axis +y points up.
    expect((standing.bodyMatrices[13] ?? 0) > 5).toBe(true);
  });

  it('a head hung on its side has a body that stretches along the floor', () => {
    const { scene } = lit({ pitch_deg: 90 });
    expect(near(scene.bodyMatrices[13] ?? 0, 5)).toBe(true);
  });

  it('is empty for no heads', () => {
    expect(buildScene([]).count).toBe(0);
  });
});

describe('moving parts', () => {
  const parts = (placement: Partial<import('../protocol').StagePlacement>, bytes: number[]) => {
    const { scene, looks } = lit(placement, bytes);
    const yokes = new Float32Array(16);
    const heads = new Float32Array(16);
    updateParts(looks, scene, yokes, heads);
    return { scene, yokes, heads };
  };
  // Pan and tilt channels: 128 is the center (0°) of a 540° / 270° range.
  const axisOf = (m: Float32Array) => [m[4] ?? 0, m[5] ?? 0, m[6] ?? 0];

  it('a hung head at the center points its head down, from below its base', () => {
    const { heads, yokes } = parts({}, [255, 255, 0, 0, 128, 128]);
    expect(near(axisOf(heads)[1] ?? 0, -1)).toBe(true);
    expect(near(axisOf(yokes)[1] ?? 0, -1)).toBe(true);
    // The tilt axis is below the mounting point, along the pan axis.
    expect((heads[13] ?? 5) < 5).toBe(true);
    expect(near(yokes[13] ?? 0, 5)).toBe(true);
  });

  it('a standing head points up, so hung and standing differ', () => {
    const { heads } = parts({ mount: 'Standing' }, [255, 255, 0, 0, 128, 128]);
    expect(near(axisOf(heads)[1] ?? 0, 1)).toBe(true);
    expect((heads[13] ?? 5) > 5).toBe(true);
  });

  it('the head follows the tilt and the yoke does not', () => {
    // Tilt +45°: DMX 128 + 45/270*255 ≈ 170.
    const { heads, yokes } = parts({}, [255, 255, 0, 0, 128, 170]);
    expect((axisOf(heads)[1] ?? 0) > -0.9).toBe(true);
    expect(near(Math.hypot(...axisOf(heads)), 1)).toBe(true);
    expect(near(axisOf(yokes)[1] ?? 0, -1)).toBe(true);
  });

  it('a fixture that cannot move has no yoke or head, nor has one being dragged', () => {
    const d = new StageDecoder(show(true, {}, { pan: 0, tilt: 0 }));
    d.setFrame(1, Uint8Array.from([255, 255, 0, 0, 0, 0]));
    d.decode();
    const y = new Float32Array(16).fill(1);
    const h = new Float32Array(16).fill(1);
    updateParts(d.looks(), buildScene(d.heads()), y, h);
    expect(Array.from(y).every((v) => v === 0) && Array.from(h).every((v) => v === 0)).toBe(true);
    const { scene, looks } = lit();
    updateParts(looks, scene, y, h, new Set([1]));
    expect(Array.from(h).every((v) => v === 0)).toBe(true);
  });
});

describe('frameUpdater', () => {
  it('draws a beam down to the floor for a hung head at the center', () => {
    const { scene, looks } = lit();
    const m = new Float32Array(16);
    const c = new Float32Array(3);
    updateBeams(looks, scene, m, c, 0);
    // The beam points down: the cone axis (second column) is the length, pointing up (apex to base is -direction).
    const len = Math.hypot(m[4] ?? 0, m[5] ?? 0, m[6] ?? 0);
    // It starts at the lens of the head, below the mounting point (5 m up), and ends on the floor.
    const lens = 5 - (0.24 + 0.1875);
    expect(near(len, lens, 0.02)).toBe(true);
    expect(near(m[5] ?? 0, lens, 0.02)).toBe(true);
    expect(near(m[12] ?? 0, 3, 0.02) && near(m[13] ?? 0, lens, 0.02) && near(m[14] ?? 0, 2, 0.02)).toBe(true);
    expect((c[0] ?? 0) > 0).toBe(true);
    expect(near(c[2] ?? 0, 0)).toBe(true);
  });

  it('the cone axes are perpendicular and the base radius follows the half angle', () => {
    const { scene, looks } = lit({ pitch_deg: 30, rotation_deg: 40 });
    const m = new Float32Array(16);
    updateBeams(looks, scene, m, new Float32Array(3), 0);
    const col = (i: number) => [m[i * 4] ?? 0, m[i * 4 + 1] ?? 0, m[i * 4 + 2] ?? 0];
    const dot = (a: number[], b: number[]) => a.reduce((s, v, i) => s + v * (b[i] ?? 0), 0);
    expect(near(dot(col(0), col(1)), 0)).toBe(true);
    expect(near(dot(col(1), col(2)), 0)).toBe(true);
    const length = Math.hypot(...col(1));
    const radius = Math.hypot(...col(0));
    const half = Math.atan(radius / length);
    expect(half > 0.05 && half < 1.4).toBe(true);
    expect(length <= BEAM_LENGTH_M + 1e-3).toBe(true);
  });

  it('collapses a dark head and a hidden one, without allocating the arrays', () => {
    const dark = lit({}, [0, 255, 0, 0, 128, 128]);
    const m = new Float32Array(16).fill(1);
    const c = new Float32Array(3).fill(1);
    updateBeams(dark.looks, dark.scene, m, c, 0);
    expect(Array.from(m).every((v) => v === 0)).toBe(true);
    expect(Array.from(c)).toEqual([0, 0, 0]);
    const on = lit();
    updateBeams(on.looks, on.scene, m, c, 0, new Set([1]));
    expect(Array.from(m).every((v) => v === 0)).toBe(true);
  });

  it('a beam the camera is inside is drawn faint, so it does not cover the other lights', () => {
    // The head is at (3, 5, 2) in view axes and points straight down.
    const { scene, looks } = lit();
    const m = new Float32Array(16);
    const shine = (camera?: { x: number; y: number; z: number }) => {
      const c = new Float32Array(3);
      updateBeams(looks, scene, m, c, 0, undefined, camera);
      return c[0] ?? 0;
    };
    const full = shine();
    expect(full > 0).toBe(true);
    // Away from the cone, and behind its apex: as bright as ever.
    expect(shine({ x: 3, y: 1.6, z: 8 })).toBe(full);
    expect(shine({ x: 3, y: 9, z: 2 })).toBe(full);
    // On its axis, inside: faint.
    expect(shine({ x: 3, y: 1.6, z: 2 })).toBeLessThanOrEqual(full * BEAM_INSIDE_GAIN + 1e-6);
    // Crossing the wall it fades, with no jump: from outside to inside it only goes down.
    let before = full;
    for (let z = 4; z >= 2; z -= 0.05) {
      const now = shine({ x: 3, y: 1.6, z });
      expect(now).toBeLessThanOrEqual(before + 1e-6);
      expect(before - now).toBeLessThan(full * 0.2);
      before = now;
    }
  });

  it('leaving a beam that does not reach the floor by its open end gives no jump', () => {
    // Turned level, the beam lights no floor: it is drawn BEAM_LENGTH_M long.
    const { scene, looks } = lit({ pitch_deg: 90 });
    const m = new Float32Array(16);
    const c = new Float32Array(3);
    updateBeams(looks, scene, m, c, 0);
    const full = c[0] ?? 0;
    const length = Math.hypot(m[4] ?? 0, m[5] ?? 0, m[6] ?? 0);
    expect(near(length, BEAM_LENGTH_M)).toBe(true);
    // Along its axis (the cone's y axis is -direction), from inside out past the end.
    const at = (along: number) => ({
      x: (m[12] ?? 0) - ((m[4] ?? 0) / length) * along,
      y: (m[13] ?? 0) - ((m[5] ?? 0) / length) * along,
      z: (m[14] ?? 0) - ((m[6] ?? 0) / length) * along,
    });
    const shine = (along: number) => {
      updateBeams(looks, scene, m, c, 0, undefined, at(along));
      return c[0] ?? 0;
    };
    expect(shine(length - 1)).toBeLessThanOrEqual(full * BEAM_INSIDE_GAIN + 1e-6);
    let before = shine(length - 1);
    for (let along = length - 1; along <= length + 12; along += 0.1) {
      const now = shine(along);
      expect(now).toBeGreaterThanOrEqual(before - 1e-6);
      expect(now - before).toBeLessThan(full * 0.2);
      before = now;
    }
    // Far past the end it is as bright as ever.
    expect(shine(length + 12)).toBe(full);
  });

  it('reads the fields of the core by name (the order is shared with the wasm module)', () => {
    const { looks } = lit();
    expect(looks.length).toBe(StageDecoder.lookFields().length);
  });
});

describe('placementEdit', () => {
  const start = show(true).stage.fixtures;

  it('moves by a delta in stage axes, snapped, and never under the floor', () => {
    const [p] = translateEdit(start, [0.27, 0.6, 1], 0.5);
    expect(p).toMatchObject({ x_m: 3.5, y_m: 2.5, height_m: 6 });
    const [low] = translateEdit(start, [0, 0, -20], 0);
    expect(low?.height_m).toBe(0);
  });

  it('moves along one axis only: the others are not snapped', () => {
    const off = [{ ...start[0]!, x_m: 3.27, y_m: 2.3, height_m: 5.2 }];
    const [p] = translateEdit(off, [1, 0, 0], 0.5);
    expect(p).toMatchObject({ x_m: 4.5, y_m: 2.3, height_m: 5.2 });
  });

  it('keeps the shape of a group when it is snapped', () => {
    const two = [...start, { ...start[0]!, fixture: 2, x_m: 4.2 }];
    const [a, b] = translateEdit(two, [0.3, 0, 0], 0.5);
    expect(near((b?.x_m ?? 0) - (a?.x_m ?? 0), 1.2)).toBe(true);
  });

  it('turns a fixture in place through the matrices of the core', () => {
    // A quarter turn about the vertical (stage z), counter clockwise: yaw +90.
    const quarter = [0, -1, 0, 1, 0, 0, 0, 0, 1];
    const [p] = rotateEdit(start, quarter, 0);
    expect(near(p?.rotation_deg ?? 0, 90, 0.01)).toBe(true);
    expect(p?.pitch_deg).toBeCloseTo(0, 1);
    expect([p?.x_m, p?.y_m, p?.height_m]).toEqual([3, 2, 5]);
    // Then a quarter turn about the right-hand axis x: pitch +90 (from the new yaw it is a mix).
    const about_x = [1, 0, 0, 0, 0, -1, 0, 1, 0];
    const [q] = rotateEdit([{ ...start[0]!, rotation_deg: 0 }], about_x, 15);
    expect(q?.pitch_deg).toBeCloseTo(90, 0);
  });

  it('two turns and their inverse come back to the same angles', () => {
    const a = [0, -1, 0, 1, 0, 0, 0, 0, 1];
    const inv = [0, 1, 0, -1, 0, 0, 0, 0, 1];
    const [p] = rotateEdit(start, mul9(inv, a), 0);
    expect(p?.rotation_deg).toBeCloseTo(0, 1);
  });

  it('says whether anything changed', () => {
    expect(changed(start, start.map((p) => ({ ...p })))).toBe(false);
    expect(changed(start, translateEdit(start, [1, 0, 0]))).toBe(true);
  });
});

describe('the frame budget', () => {
  it('writing the beams of 200 fixtures costs well under the 4 ms of the budget', () => {
    const { d, looks } = lit();
    const one = d.heads()[0]!;
    const heads = Array.from({ length: 200 }, (_, i) => ({ ...one, fixture: i + 1 }));
    const scene = buildScene(heads);
    const per = looks.length;
    const many = new Float32Array(per * 200);
    for (let i = 0; i < 200; i++) many.set(looks, i * per);
    const m = new Float32Array(200 * 16);
    const c = new Float32Array(200 * 3);
    updateBeams(many, scene, m, c, 0); // warm up
    const runs = 200;
    const t0 = performance.now();
    for (let i = 0; i < runs; i++) updateBeams(many, scene, m, c, i);
    const ms = (performance.now() - t0) / runs;
    expect(ms).toBeLessThan(4);
  });
});

describe('pointing', () => {
  it('aims a hung head at a point on the floor, with angles from the core', () => {
    const { d } = lit();
    // The head is at (3, 2), 5 m up, and turns about its tilt axis just below: a point
    // 5 m towards the audience is a little more than 45° of tilt, measured from that axis.
    const m = d.heads()[0]!.model;
    const tilt = (Math.atan2(5, 5 - m.pivot_m * m.scale) * 180) / Math.PI;
    const a = d.aim(0, [3, 7, 0]);
    expect(a && near(a[0], 0) && near(a[1], tilt)).toBe(true);
    expect(tilt).toBeGreaterThan(46);
    // Straight below is the center.
    const below = d.aim(0, [3, 2, 0]);
    expect(below && near(below[1], 0)).toBe(true);
  });

  it('builds one programmer_set per selected head that can reach the point', () => {
    const { d } = lit();
    const heads = d.heads();
    const p = pointCommands(heads, new Set([1]), d, [3, 7, 0]);
    expect(p.unreachable).toBe(0);
    expect(p.commands).toHaveLength(1);
    const c = p.commands[0];
    expect(c?.type === 'programmer_set' && c.target).toEqual({ type: 'fixture', id: 1 });
    expect(c?.type === 'programmer_set' && c.value.type === 'position' && c.value.tilt > 45 && c.value.tilt < 48).toBe(true);
    // Nothing selected: nothing sent.
    expect(pointCommands(heads, new Set(), d, [3, 7, 0]).commands).toHaveLength(0);
  });

  it('counts a head that cannot reach the point', () => {
    const { d } = lit();
    // Straight up from a hung head: past its tilt range.
    const p = pointCommands(d.heads(), new Set([1]), d, [3, 2, 20]);
    expect(p.commands).toHaveLength(0);
    expect(p.unreachable).toBe(1);
  });
});

describe('cameraMemory', () => {
  it('gives back the last camera, and ignores a bad one', () => {
    forgetCamera();
    expect(rememberedCamera()).toBeNull();
    rememberCamera([1, 2, 3], [4, 5, 6]);
    expect(rememberedCamera()).toEqual({ position: [1, 2, 3], target: [4, 5, 6] });
    rememberCamera([Number.NaN, 0, 0], [0, 0, 0]);
    rememberCamera([1, 2], [0, 0, 0]);
    expect(rememberedCamera()).toEqual({ position: [1, 2, 3], target: [4, 5, 6] });
    forgetCamera();
  });
});

describe('where the beam leaves', () => {
  it('a moving head: from its lens, not from the mounting point', () => {
    const { d, scene, looks } = lit({}, [255, 255, 0, 0, 128, 128]);
    const info = d.heads()[0]!;
    // The models are drawn for the same numbers the core uses to put the lens.
    expect(near(info.model.pivot_m, PIVOT_M, 1e-6)).toBe(true);
    expect(near(info.model.lens_m, LENS_M, 1e-6)).toBe(true);
    const f = (k: string) => looks[LOOK_FIELDS.indexOf(k as never)] ?? NaN;
    // Hung, tilt about 0 (the DMX center is a degree off): straight down from the mounting point at (3, 2, 5 m).
    expect(near(f('origin_x'), 3, 0.02) && near(f('origin_y'), 2, 0.02)).toBe(true);
    expect(near(f('origin_z'), 5 - (info.model.pivot_m + info.model.lens_m) * info.model.scale, 0.02)).toBe(true);
    // The head model sits at the tilt axis, the lens end of it where the beam starts.
    const yokes = new Float32Array(16);
    const heads = new Float32Array(16);
    updateParts(looks, scene, yokes, heads);
    expect(near(heads[13] ?? 0, 5 - info.model.pivot_m * info.model.scale, 0.02)).toBe(true);
  });

  it('a fixture that cannot move keeps the beam at its mounting point', () => {
    const d = new StageDecoder(show(true, {}, { pan: 0, tilt: 0 }));
    d.setFrame(1, Uint8Array.from([255, 255, 0, 0, 0, 0]));
    d.decode();
    expect(near(d.looks()[LOOK_FIELDS.indexOf('origin_z')] ?? 0, 5)).toBe(true);
  });
});

describe('pickNear', () => {
  // A thin bar, 4 px high, and a second fixture 8 px below it.
  const cast = (at: number) => (_dx: number, dy: number) => (Math.abs(at + dy) <= 2 ? 1 : at + dy >= 10 ? 2 : undefined);

  it('takes what is exactly under the click before anything near it', () => {
    expect(pickNear(cast(0))).toBe(1);
    expect(pickNear(cast(10))).toBe(2);
  });

  it('takes the closest body when the click just misses', () => {
    expect(pickNear(cast(-6))).toBe(1);
    expect(pickNear(cast(4))).toBe(1);
    expect(pickNear(cast(8))).toBe(2);
  });

  it('takes nothing far from every body, or with no tolerance', () => {
    expect(pickNear(cast(-PICK_RADIUS_PX - 3))).toBeUndefined();
    expect(pickNear(cast(-6), false)).toBeUndefined();
  });

  it('between two bodies takes the closest one, whichever side it is on', () => {
    // A ends 2 px left of the click, B starts 4 px right of it; and mirrored.
    expect(pickNear((dx) => (dx <= -2 ? 1 : dx >= 4 ? 2 : undefined))).toBe(1);
    expect(pickNear((dx) => (dx <= -4 ? 1 : dx >= 2 ? 2 : undefined))).toBe(2);
  });

  it('finds a body of 4x4 px in any direction within the tolerance', () => {
    for (let deg = 0; deg < 360; deg += 7.5) {
      const x = Math.cos((deg * Math.PI) / 180) * 11;
      const y = Math.sin((deg * Math.PI) / 180) * 11;
      expect(pickNear((dx, dy) => (Math.abs(dx - x) <= 2 && Math.abs(dy - y) <= 2 ? 1 : undefined))).toBe(1);
    }
  });
});

describe('fixturePicker', () => {
  const mesh = (...at: (number | null)[]) => {
    const m = new InstancedMesh(new BoxGeometry(1, 1, 1), new MeshBasicMaterial(), at.length);
    at.forEach((x, i) => m.setMatrixAt(i, x === null ? new Matrix4().makeScale(0, 0, 0) : new Matrix4().makeTranslation(x, 0, 0)));
    return m;
  };
  const lookAt = (x: number) => new Raycaster(new Vector3(x, 0, 10), new Vector3(0, 0, -1));

  it('finds a head where the DMX moved it after an earlier click', () => {
    const heads = mesh(0);
    const parts = { fixed: [], turning: [heads] };
    const scene = { fixtures: [7], moving: [true] };
    expect(fixturePicker(lookAt(0), parts, scene)()).toBe(7);
    heads.setMatrixAt(0, new Matrix4().makeTranslation(5, 0, 0));
    expect(fixturePicker(lookAt(5), parts, scene)()).toBe(7);
    expect(fixturePicker(lookAt(0), parts, scene)()).toBeUndefined();
  });

  it('a clamp picks its fixture; a collapsed one, or the yoke of a fixture that does not move, picks nothing', () => {
    const scene = { fixtures: [7, 8], moving: [false, false] };
    const parts = { fixed: [mesh(20, 30), mesh(3, null)], turning: [mesh(6, 6)] };
    expect(fixturePicker(lookAt(3), parts, scene)()).toBe(7);
    expect(fixturePicker(lookAt(0), parts, scene)()).toBeUndefined();
    expect(fixturePicker(lookAt(6), parts, scene)()).toBeUndefined();
  });
});
