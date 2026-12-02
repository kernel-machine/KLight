import { describe, expect, it } from 'vitest';
import { layoutLine, poseAngles, poseMatrix, StageDecoder } from './core';
import { beamEnd, fitPlan, hitHead, LOOK_FIELDS, readLook, strobeOn, toCanvas, toPlan } from './stage';
import type { Show } from './protocol';

const ch = (name: string, attribute: string) => ({ name, attribute, byte: 'Coarse', default: 0, capabilities: [] });

// A moving head: dimmer, red, green, blue, pan, tilt (physical 540 / 270).
const def = {
  manufacturer: 'T',
  model: 'Head',
  kind: 'MovingHead' as const,
  channels: [ch('Dim', 'Dimmer'), ch('R', 'Red'), ch('G', 'Green'), ch('B', 'Blue'), ch('Pan', 'Pan'), ch('Tilt', 'Tilt')],
  modes: [{ name: 'm', channels: [0, 1, 2, 3, 4, 5], heads: [], physical: null }],
  physical: { pan_max_deg: 540, tilt_max_deg: 270, zoom_min_deg: 0, zoom_max_deg: 0 },
};

function show(placed: boolean): Show {
  return {
    schema_version: 5,
    name: 't',
    universes: [{ id: 1, name: 'U', output: null }],
    definitions: [def as never],
    fixtures: [
      {
        id: 1,
        name: 'head',
        definition: 'T/Head',
        mode: 'm',
        universe: 1,
        address: 1,
        orientation: { invert_pan: false, invert_tilt: false, swap_pan_tilt: false, upside_down: false },
        calibration: null,
        position_limits: null,
        areas: [],
      },
    ],
    groups: [],
    areas: [],
    palettes: [],
    functions: [],
    function_folders: [],
    virtual_console: { widgets: [] },
    input_devices: [],
    input_mappings: [],
    stage: {
      width_m: 12,
      depth_m: 8,
      fixtures: placed ? [{ fixture: 1, x_m: 3, y_m: 2, height_m: 5, rotation_deg: 0, mount: 'Hung', pitch_deg: 0, roll_deg: 0 }] : [],
    },
    settings: { tick_hz: 44, design_pin: null, output_refresh_ms: 1000 },
  };
}

describe('the flat buffer of the core', () => {
  it('has the fields the reader expects, in the same order', () => {
    expect(StageDecoder.lookFields()).toEqual([...LOOK_FIELDS]);
  });

  it('lists only the placed heads, and the universes to watch', () => {
    const none = new StageDecoder(show(false));
    expect(none.heads()).toEqual([]);
    expect(none.universes()).toEqual([]);
    const one = new StageDecoder(show(true));
    expect(one.heads()).toMatchObject([{ fixture: 1, name: 'head', kind: 'MovingHead', head: 0, heads: 1, universe: 1, x_m: 3, y_m: 2, mount: 'Hung' }]);
    expect(one.universes()).toEqual([1]);
    // What the plan draws for its body comes from the core pose.
    const [h] = one.heads();
    expect(h.forward_on_plan[0]).toBeCloseTo(0);
    expect(h.forward_on_plan[1]).toBeCloseTo(1);
    expect(h.cell_offset_m).toEqual([0, 0]);
  });

  it('reads the color, the position and the beam of a head from its DMX', () => {
    const d = new StageDecoder(show(true));
    const frame = new Uint8Array(512);
    frame.set([255, 255, 0, 0, 128, 128]); // full red, pan and tilt at the center
    d.setFrame(1, frame);
    d.decode();
    const look = readLook(d.looks(), 0);
    expect(look).not.toBeNull();
    expect(look!.intensity).toBeCloseTo(1, 2);
    expect(look!.hasColor).toBe(true);
    expect(look!.r).toBeCloseTo(1, 2);
    expect(look!.g).toBeCloseTo(0, 2);
    expect(Math.abs(look!.pan!)).toBeLessThan(2); // 8-bit: 128/255 is about 1 degree
    expect(look!.shutterOpen).toBe(true);
    expect(look!.beam).not.toBeNull();
    expect(look!.beam!.half).toBeGreaterThan(0);
    // Hung, at the center of tilt: the pool is on the floor under the head.
    const pool = look!.beam!.pool!;
    expect(Math.hypot(pool.dx, pool.dy)).toBeLessThan(0.2);
    expect(pool.across).toBeGreaterThan(0.5);
  });

  it('is dark when the dimmer is at zero, and has no beam', () => {
    const d = new StageDecoder(show(true));
    d.setFrame(1, new Uint8Array(512));
    d.decode();
    const look = readLook(d.looks(), 0)!;
    expect(look.intensity).toBe(0);
    expect(look.beam).toBeNull();
  });

  it('answers null outside the buffer', () => {
    expect(readLook(new Float32Array(0), 0)).toBeNull();
    expect(readLook(new Float32Array(LOOK_FIELDS.length), 1)).toBeNull();
    expect(readLook(new Float32Array(LOOK_FIELDS.length), -1)).toBeNull();
  });
});

describe('plan and canvas', () => {
  it('fits the plan in the canvas and converts both ways', () => {
    const v = fitPlan(800, 600, 12, 8, 0);
    expect(v.scale).toBeCloseTo(66.67, 1); // limited by the width
    const [px, py] = toCanvas(v, 3, 2);
    const [x, y] = toPlan(v, px, py);
    expect(x).toBeCloseTo(3);
    expect(y).toBeCloseTo(2);
    expect(toCanvas(v, 0, 0)).toEqual([v.ox, v.oy]);
  });

  it('survives a canvas too small and a plan with no size', () => {
    expect(fitPlan(0, 0, 0, 0).scale).toBeGreaterThan(0);
  });

  it('finds the nearest head under the pointer', () => {
    const v = fitPlan(800, 600, 12, 8, 0);
    const heads = [
      { x_m: 1, y_m: 1 },
      { x_m: 1.1, y_m: 1 },
    ];
    const [px, py] = toCanvas(v, 1.12, 1);
    expect(hitHead(v, heads, px, py)).toBe(1);
    expect(hitHead(v, heads, 790, 590)).toBe(-1);
  });

  it('draws the beam clockwise from the audience (down on the plan)', () => {
    const h = { x_m: 5, y_m: 2 };
    const [x0, y0] = beamEnd(h, { origin: [0, 0, 0], direction: [0, 0, -1], dir: 0, reach: 0.5, half: 10, elevation: 0, pool: null }, 8);
    expect([x0, y0].map((n) => Math.round(n * 100) / 100)).toEqual([5, 6]);
    const [x1, y1] = beamEnd(h, { origin: [0, 0, 0], direction: [0, 0, -1], dir: 90, reach: 0.5, half: 10, elevation: 0, pool: null }, 8);
    expect([x1, y1].map((n) => Math.round(n * 100) / 100)).toEqual([1, 2]);
  });
});

describe('strobe', () => {
  it('flashes at the real rate: half of each period on', () => {
    expect(strobeOn(2, 0)).toBe(true);
    expect(strobeOn(2, 249)).toBe(true);
    expect(strobeOn(2, 251)).toBe(false);
    expect(strobeOn(2, 501)).toBe(true);
    expect(strobeOn(10, 99)).toBe(false);
  });
  it('is always on without a rate', () => {
    expect(strobeOn(0, 123)).toBe(true);
    expect(strobeOn(NaN, 123)).toBe(true);
  });
});

describe('the pose functions of the core', () => {
  it('gives back the angles of a matrix, closest to the previous ones', () => {
    const m = poseMatrix(30, 20, -10);
    const a = poseAngles(m, [0, 0, 0]);
    [30, 20, -10].forEach((v, i) => expect(a[i]).toBeCloseTo(v, 2));
  });

  it('spreads points along a line', () => {
    expect(layoutLine(3, [0, 2, 6], [4, 2, 6])).toEqual([[0, 2, 6], [2, 2, 6], [4, 2, 6]]);
  });
});
