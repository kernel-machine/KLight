// Builds the demo show of the documentation (docs/demo/show.klight.json)
// from an empty show, through the UI: `npm run docs:demo`. The shots then
// start from a copy of it, so they all show the same lights and cues.
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type Locator, type Page } from '@playwright/test';

const DEMO = resolve('../docs/demo/show.klight.json');
/** The front pars lean towards the stage. */
const PAR_PITCH = -30;

/** Answers the question the app asks in its own dialog (text, then the main button). */
async function answer(page: Page, text: string) {
  const dialog = page.getByRole('dialog').last();
  await dialog.getByRole('textbox').fill(text);
  await dialog.locator('footer button.primary').click();
}

async function programmerSize(page: Page): Promise<number> {
  return (await (await page.request.get('/api/runtime')).json()).state.programmer.length;
}

async function screen(page: Page, name: string) {
  await page.getByRole('button', { name, exact: true }).click();
}

/** Patches `count` fixtures of a model, named `name 1`, `name 2`… */
async function patch(page: Page, manufacturer: string, model: string, count: number, name: string) {
  await screen(page, 'Fixtures');
  await page.getByLabel('Manufacturer').selectOption(manufacturer);
  await page.getByLabel('Model').selectOption({ label: model });
  await page.getByLabel('Count').fill(String(count));
  await page.getByPlaceholder('Name (default: model)').fill(name);
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  await expect(page.getByLabel(`Select ${count > 1 ? `${name} ${count}` : name}`, { exact: true })).toBeVisible();
}

/** Makes a group of the fixtures, in this order. */
async function group(page: Page, name: string, fixtures: string[]) {
  await screen(page, 'Fixtures');
  for (const f of fixtures) await page.getByLabel(`Select ${f}`, { exact: true }).check();
  await page.getByRole('button', { name: 'Create group' }).click();
  await answer(page, name);
  await expect(page.getByRole('treeitem', { name: `Group ${name}` })).toBeVisible();
}

/** Clears the Simple Desk, then sets a group to a color and a level. */
async function look(page: Page, target: string, color: string | null, level: number) {
  await screen(page, 'Simple Desk');
  await page.getByRole('button', { name: 'Selection & intentions' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await expect.poll(() => programmerSize(page)).toBe(0);
  await page.getByRole('button', { name: 'Clear selection' }).click();
  await page.getByRole('button', { name: target, exact: true }).click();
  if (color) await page.getByTitle(color, { exact: true }).click();
  const intensity = page.getByRole('slider').first();
  await intensity.fill(String(level));
  await intensity.dispatchEvent('change');
  await expect.poll(() => programmerSize(page)).toBeGreaterThan(0);
}

/** Drags an element by an offset, in small steps as a hand would. */
async function drag(page: Page, target: Locator, dx: number, dy: number) {
  const box = await target.boundingBox();
  if (!box) throw new Error(`drag: ${target} is not visible`);
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y + dy, { steps: 10 });
  await page.mouse.up();
}

/** Renames the function open in the FX editor. */
async function rename(page: Page, name: string) {
  const field = page.locator('.editor input').first();
  await field.fill(name);
  await field.press('Enter');
  await expect(page.getByRole('treeitem', { name: new RegExp(`^${name}`) })).toBeVisible();
}

type Widget = { id: number; kind: Record<string, unknown>; props: Record<string, unknown>; function: number | null; children: Widget[] };

/**
 * The console of a real show around the two frames made in the UI: the cue
 * list, a bank of faders, a knob, the clock and the show controls. Written
 * here rather than dragged one by one: the layout needs exact places.
 * Function ids follow the order they are made in: 1 Warm front, 2 Blue
 * front, 3 Spots open, 4 Front colors, 5 Spots circle, 6 Bar chase, 7 Act 1.
 */
function consoleLayout(made: Widget[]): Widget[] {
  let id = Math.max(...made.flatMap((w) => [w.id, ...w.children.map((c) => c.id)]));
  const widget = (kind: Record<string, unknown>, label: string, x: number, y: number, width: number, height: number, fn: number | null = null, more: Record<string, unknown> = {}, children: Widget[] = []): Widget => ({
    id: ++id,
    kind,
    props: { x, y, width, height, label, color: null, page: 0, area: null, glide: { ms: 0 }, focus: null, show_zoom: true, channel: null, release_fade: { ms: 0 }, palette: null, group: null, fade: { ms: 0 }, speed: 1, ...more },
    function: fn,
    children,
  });
  const frame = (label: string, x: number, y: number, width: number, height: number, children: Widget[]) =>
    widget({ type: 'frame', pages: 1, circular: false, page_names: [] }, label, x, y, width, height, null, {}, children);
  const button = (action: string, label: string, x: number, y: number, fn: number | null = null, more: Record<string, unknown> = {}) =>
    widget({ type: 'button', action }, label, x, y, 100, 70, fn, more);
  const fader = (mode: string, label: string, x: number, fn: number | null) =>
    widget({ type: 'slider', mode }, label, x, 24, 70, 240, fn);

  const [looks, effects] = made;
  if (!looks || !effects) throw new Error('the console needs the two frames made in the UI');
  looks.props = { ...looks.props, x: 20, y: 20 };
  effects.props = { ...effects.props, x: 380, y: 20 };
  return [
    looks,
    effects,
    widget({ type: 'label' }, 'Demo · Act 1', 760, 30, 220, 30),
    widget({ type: 'clock' }, 'Clock', 1000, 20, 160, 60),
    frame('Act 1', 20, 150, 340, 194, [
      widget({ type: 'cue_list' }, 'Act 1', 10, 24, 320, 90, 7),
      button('Previous', 'Back', 10, 114, 7),
      button('Next', 'Next cue', 120, 114, 7),
      button('Pause', 'Pause', 230, 114, 7),
    ]),
    frame('Faders', 380, 150, 490, 274, [
      fader('Playback', 'Warm', 10, 1),
      fader('Playback', 'Blue', 90, 2),
      fader('Playback', 'Spots', 170, 3),
      fader('Submaster', 'Colors', 250, 4),
      fader('Speed', 'Circle speed', 330, 5),
      fader('Speed', 'Chase speed', 410, 6),
    ]),
    widget({ type: 'knob' }, 'Circle', 890, 174, 100, 130, 5),
    frame('Control', 20, 364, 340, 104, [
      button('TapTempo', 'Tap', 10, 24),
      button('Blackout', 'Blackout', 120, 24),
      button('StopAll', 'Stop all', 230, 24),
    ]),
    frame('Speed', 890, 324, 230, 104, [
      button('Speed', 'Chase ×2', 10, 24, 6, { speed: 2 }),
      button('Speed', 'Chase ×½', 120, 24, 6, { speed: 0.5 }),
    ]),
  ];
}

test('the demo show', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();

  // The rig: four pars on the front truss, four moving heads, a pixel bar.
  await patch(page, 'Generic', 'RGB Par', 4, 'Front');
  await patch(page, 'Test', 'Spot 540', 4, 'Spot');
  await patch(page, 'Test', 'Pixel Bar 4', 1, 'Bar');
  await group(page, 'Front pars', ['Front 1', 'Front 2', 'Front 3', 'Front 4']);
  await group(page, 'Spots', ['Spot 1', 'Spot 2', 'Spot 3', 'Spot 4']);
  await group(page, 'Pixel bar', ['Bar']);

  // Scenes and a palette, from the Simple Desk.
  for (const [name, target, color, level] of [
    ['Warm front', 'Front pars', '#ff8000', 0.8],
    ['Blue front', 'Front pars', '#0000ff', 0.6],
    ['Spots open', 'Spots', '#ffffff', 1],
  ] as const) {
    await look(page, target, color, level);
    // A moving head's shutter starts closed: open it, or the spots stay dark.
    if (target === 'Spots') await page.getByRole('button', { name: 'Strobe', exact: true }).locator('xpath=following-sibling::button[1]').click();
    await page.getByRole('button', { name: 'Save as scene' }).click();
    await answer(page, name);
  }
  await look(page, 'Front pars', '#ff00ff', 1);
  await page.locator('select').filter({ has: page.locator('option', { hasText: 'Beam' }) }).selectOption('Color');
  await page.getByRole('button', { name: 'New palette' }).click();
  await answer(page, 'Magenta');

  // A chaser of the two front looks.
  await screen(page, 'FX');
  await page.getByRole('button', { name: 'New chaser', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Select Warm front').check();
  await dialog.getByLabel('Select Blue front').check();
  await dialog.getByRole('button', { name: 'Add 2 steps' }).click();
  await expect(dialog).toHaveCount(0);
  await rename(page, 'Front colors');

  // A movement of the spots and a chase on the pixel bar.
  await page.getByRole('button', { name: 'New movement', exact: true }).click();
  await page.getByLabel('Movement group').selectOption({ label: 'Spots' });
  await rename(page, 'Spots circle');
  await page.getByRole('button', { name: 'New matrix effect', exact: true }).click();
  await page.getByLabel('Matrix group').selectOption({ label: 'Pixel bar' });
  await rename(page, 'Bar chase');

  // A cue list of three looks, recorded from the Simple Desk.
  await page.getByRole('button', { name: 'New cue list', exact: true }).click();
  const listName = page.getByLabel('Cue list name');
  await listName.fill('Act 1');
  await listName.press('Enter');
  const looks: Array<[string, string, number]> = [
    ['Preshow', '#0000ff', 0.4],
    ['Opening', '#ff8000', 1],
    ['Duet', '#ff00ff', 0.7],
  ];
  const cues = page.getByRole('list').filter({ has: page.getByLabel('Go to cue 1') }).locator(':scope > li');
  for (const [i, [name, color, level]] of looks.entries()) {
    await look(page, 'Front pars', color, level);
    await screen(page, 'FX');
    await page.getByRole('treeitem', { name: /^Act 1/ }).click();
    await page.getByRole('button', { name: /^Record cue/ }).click();
    await expect(cues).toHaveCount(i + 1);
    const field = cues.nth(i).getByLabel('Name');
    await field.fill(name);
    await field.press('Enter');
    await expect(field).toHaveValue(name);
  }

  // A console: the looks in a solo frame, the effects in a frame.
  await screen(page, 'Virtual Console');
  for (const [name, functions, solo, dx, dy] of [
    ['Looks', ['Warm front', 'Blue front', 'Spots open'], true, 0, 0],
    ['Effects', ['Front colors', 'Spots circle', 'Bar chase'], false, -80, 130],
  ] as const) {
    // Nothing selected, so the frame goes on the console and not inside the last one.
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Frame from functions…' }).click();
    const picker = page.getByRole('dialog');
    for (const f of functions) await picker.getByLabel(`Select ${f}`).check();
    if (solo) await picker.getByLabel('Solo frame (one at a time)').check();
    await picker.getByLabel('Frame name').fill(name);
    await picker.getByRole('button', { name: `Create ${functions.length} buttons` }).click();
    await expect(picker).toHaveCount(0);
    // New frames land on the same place: move this one down by its title.
    if (dx || dy) await drag(page, page.getByText(name, { exact: true }), dx, dy);
  }

  // Nothing left in the programmer, and the show saved where the docs keep it.
  await screen(page, 'Simple Desk');
  await page.getByRole('button', { name: 'Selection & intentions' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await page.getByRole('button', { name: 'Stop all' }).click();
  const saved = await page.request.post('/api/show/save-as', { data: { path: DEMO, overwrite: true } });
  expect(saved.ok(), await saved.text()).toBe(true);
  const show = JSON.parse(readFileSync(DEMO, 'utf8'));
  show.name = 'Demo';
  // The rig on the stage plan (12 × 8 m, y towards the audience): the spots
  // on an upstage truss, the pars on a front truss, the bar hung between
  // them, all pointing down at the stage.
  // Written here rather than dragged: the plan needs exact places.
  const at = (fixture: number, x: number, y: number, height: number, mount: 'Hung' | 'Standing', pitch = 0) =>
    ({ fixture, x_m: x, y_m: y, height_m: height, rotation_deg: 0, mount, pitch_deg: pitch, roll_deg: 0 });
  show.stage.fixtures = [
    ...[1, 2, 3, 4].map((id, i) => at(id, 3 + i * 2, 7, 5, 'Hung', PAR_PITCH)),
    ...[5, 6, 7, 8].map((id, i) => at(id, 3 + i * 2, 1.5, 5, 'Hung')),
    at(9, 6, 4, 5, 'Hung'),
  ];
  show.virtual_console.widgets = consoleLayout(show.virtual_console.widgets);
  writeFileSync(DEMO, `${JSON.stringify(show, null, 2)}\n`);
});
