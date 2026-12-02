// A show with one moving head, for the tests of the 3D view.
import type { Show, StagePlacement } from '../protocol';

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

/** `range` gives the pan and tilt travel of the definition (a head that cannot move has 0 and 0). */
export function show(placed: boolean, placement: Partial<StagePlacement> = {}, range?: { pan: number; tilt: number }): Show {
  return {
    schema_version: 5,
    name: 't',
    universes: [{ id: 1, name: 'U', output: null }],
    definitions: [range ? ({ ...def, physical: { ...def.physical, pan_max_deg: range.pan, tilt_max_deg: range.tilt } } as never) : (def as never)],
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
      fixtures: placed ? [{ fixture: 1, x_m: 3, y_m: 2, height_m: 5, rotation_deg: 0, mount: 'Hung', pitch_deg: 0, roll_deg: 0, ...placement }] : [],
    },
    settings: { tick_hz: 44, design_pin: null, output_refresh_ms: 1000 },
  };
}

