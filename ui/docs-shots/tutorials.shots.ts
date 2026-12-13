// Shots of docs/tutorials/*.md. Each tutorial is played here step by step,
// from an empty show, so a step that stops working fails this suite.
// The three build on each other, as the reader does.
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import { annotate, shoot } from './annotate';

test.describe.configure({ mode: 'serial' });

const go = (page: Page, name: string) => page.getByRole('button', { name, exact: true }).click();

/** Answers the question the app asks in its own dialog (text, then the main button). */
async function answer(page: Page, text: string) {
  const dialog = page.getByRole('dialog').last();
  await dialog.getByRole('textbox').fill(text);
  await dialog.locator('footer button.primary').click();
}

async function programmerSize(page: Page): Promise<number> {
  return (await (await page.request.get('/api/runtime')).json()).state.programmer.length;
}

test('your first show', async ({ page }) => {
  // A new, empty show: what KLight opens the first time.
  const made = await page.request.post('/api/show/new', {
    data: { name: 'My first show', path: resolve('../target/docs-shots/my-first-show.klight') },
  });
  expect(made.ok(), await made.text()).toBe(true);
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await expect(page.getByText('Show: My first show')).toBeVisible();

  // 1. Patch four RGB pars.
  await go(page, 'Fixtures');
  await page.getByPlaceholder('Search manufacturer or model…').fill('RGB Par');
  await page.getByLabel('Manufacturer').selectOption('Generic');
  await page.getByLabel('Model').selectOption({ label: 'RGB Par' });
  await page.getByLabel('Count').fill('4');
  await page.getByPlaceholder('Name (default: model)').fill('Wash');
  const add = page.locator('.panel', { has: page.getByRole('heading', { name: 'Add fixtures' }) }).first();
  await annotate(page, [
    { target: page.getByPlaceholder('Search manufacturer or model…'), badge: 1 },
    { target: page.getByLabel('Model'), badge: 2 },
    { target: page.getByLabel('Address'), badge: 3, at: 'top' },
    { target: page.getByLabel('Count'), badge: 4, at: 'top' },
    { target: page.getByPlaceholder('Name (default: model)'), badge: 5 },
    { target: page.getByRole('button', { name: 'Patch', exact: true }), badge: 6 },
  ]);
  await shoot(page, 'tutorial-patch', add);
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  await expect(page.getByLabel('Select Wash 4', { exact: true })).toBeVisible();

  // 2. Group them.
  for (const n of [1, 2, 3, 4]) await page.getByLabel(`Select Wash ${n}`, { exact: true }).check();
  await page.getByRole('button', { name: 'Create group' }).click();
  await page.getByRole('dialog').getByRole('textbox').fill('Wash');
  await shoot(page, 'tutorial-group', page.getByRole('dialog'));
  await page.getByRole('dialog').locator('footer button.primary').click();
  const tree = page.locator('.panel', { has: page.getByRole('heading', { name: 'Universes' }) }).first();
  await expect(page.getByRole('treeitem', { name: 'Group Wash' })).toBeVisible();
  await annotate(page, [{ target: page.getByRole('treeitem', { name: 'Group Wash' }), ring: true }]);
  await shoot(page, 'tutorial-grouped', tree);

  // 3. A scene: the lights, then what they do.
  await go(page, 'FX');
  await annotate(page, [{ target: page.getByRole('button', { name: 'New scene', exact: true }), ring: true, arrow: 'New scene', from: 'below' }]);
  await shoot(page, 'tutorial-new-scene', page.locator('.panel.list'));
  await page.getByRole('button', { name: 'New scene', exact: true }).click();
  const name = page.getByLabel('Scene name');
  await name.fill('Warm');
  await name.press('Enter');
  await page.getByRole('button', { name: 'Add lights…' }).click();
  const picker = page.getByRole('dialog', { name: 'Add lights' });
  await picker.getByLabel('Select group Wash', { exact: true }).check();
  await annotate(page, [
    { target: picker.getByLabel('Select group Wash', { exact: true }), ring: true },
    { target: picker.getByRole('button', { name: /^Add \d+ lights?$/ }), arrow: 'Add', from: 'left' },
  ]);
  await shoot(page, 'tutorial-add-lights', picker);
  await picker.getByRole('button', { name: /^Add \d+ lights?$/ }).click();
  await expect(picker).toHaveCount(0);
  await page.getByRole('group', { name: 'Apply to' }).getByRole('button', { name: 'All lights', exact: true }).click();

  const attribute = (n: string) => page.getByRole('radiogroup', { name: 'Scene attribute' }).getByRole('radio', { name: n, exact: true });
  await attribute('Intensity').click();
  await page.getByRole('group', { name: 'Quick levels' }).getByRole('button', { name: '100%', exact: true }).click();
  await attribute('Color').click();
  await page.getByLabel('Color', { exact: true }).fill('#ff8000');
  await expect(page.locator('td', { hasText: 'Color #ff8000' })).toBeVisible();
  const editor = [page.getByLabel('Scene name'), page.getByRole('button', { name: 'More actions' }), page.getByText('Timing', { exact: true })];
  await annotate(page, [
    { target: attribute('Color'), ring: true },
    { target: page.getByLabel('Color', { exact: true }), badge: 1 },
    { target: page.getByRole('tab', { name: 'Values' }), badge: 2 },
  ]);
  await shoot(page, 'tutorial-scene', editor);

  // 4. Try it, and see what goes out.
  await page.getByRole('group', { name: 'Test' }).getByRole('button', { name: 'Start' }).click();
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  const monitor = page.locator('.panel', { has: page.getByText('DMX monitor', { exact: true }) }).last();
  await page.getByLabel('Patched only').check();
  await expect(monitor).toContainText('255');
  await shoot(page, 'tutorial-monitor', monitor, 8);
  await monitor.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: 'Stop all' }).click();

  // 5. Saved by itself.
  await annotate(page, [{ target: page.getByText('All changes saved'), ring: true, arrow: 'Saved by itself', from: 'above' }]);
  await shoot(page, 'tutorial-saved', page.locator('footer'), 8);
});

test('a theatre show', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Show: My first show')).toBeVisible();

  /** Sets the wash in the Simple Desk. */
  const look = async (color: string, level: number) => {
    await go(page, 'Simple Desk');
    await page.getByRole('button', { name: 'Selection & intentions' }).click();
    await page.getByRole('button', { name: 'Clear', exact: true }).click();
    await expect.poll(() => programmerSize(page)).toBe(0);
    await page.getByRole('button', { name: 'Clear selection' }).click();
    await page.getByRole('button', { name: 'Wash', exact: true }).click();
    await page.getByTitle(color, { exact: true }).click();
    const intensity = page.getByRole('slider').first();
    // The slider sets the lights as it moves: wait for the color and the level.
    await intensity.fill(String(level));
    await expect.poll(() => programmerSize(page)).toBe(2);
  };

  // 1. The cue list.
  await go(page, 'FX');
  await page.getByRole('button', { name: 'New cue list', exact: true }).click();
  const listName = page.getByLabel('Cue list name');
  await listName.fill('Romeo and Juliet');
  await listName.press('Enter');

  // 2. The first look, in the Simple Desk.
  await look('#0000ff', 0.3);
  await annotate(page, [
    { target: page.getByRole('button', { name: 'Wash', exact: true }), badge: 1, at: 'top' },
    { target: page.getByTitle('#0000ff', { exact: true }), badge: 2, at: 'top' },
    { target: page.getByRole('slider').first(), badge: 3 },
  ]);
  await shoot(page, 'tutorial-desk');

  // 3. Record it, then the next looks.
  const cues = page.getByRole('region', { name: 'Cues' });
  const cue = (n: number) => cues.getByRole('listitem', { name: `Cue ${n}`, exact: true });
  const record = async (n: number, cueName: string) => {
    await go(page, 'FX');
    await page.getByRole('treeitem', { name: /^Romeo and Juliet/ }).click();
    await page.getByRole('button', { name: /^Record cue/ }).click();
    await expect(cue(n)).toBeVisible();
    const field = cue(n).getByLabel('Name');
    await field.fill(cueName);
    await field.press('Enter');
    await expect(field).toHaveValue(cueName);
  };
  await go(page, 'FX');
  await page.getByRole('treeitem', { name: /^Romeo and Juliet/ }).click();
  await annotate(page, [{ target: page.getByRole('button', { name: /^Record cue/ }), ring: true, arrow: 'Record cue', from: 'left' }]);
  await shoot(page, 'tutorial-record', [page.getByLabel('Cue list name'), cues]);
  await record(1, 'Night in Verona');
  await look('#ff8000', 0.9);
  await record(2, 'The ball');
  await look('#ff00ff', 0.6);
  await record(3, 'The balcony');

  // 4. A slow fade into the balcony scene.
  const fadeIn = cue(3).getByLabel(/^Fade in/).first();
  await fadeIn.fill('8');
  await fadeIn.press('Enter');
  await annotate(page, [{ target: fadeIn, ring: true }]);
  await shoot(page, 'tutorial-fade', cues);

  // 5. Run it.
  await go(page, 'Simple Desk');
  await page.getByRole('button', { name: 'Selection & intentions' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await go(page, 'FX');
  await page.getByRole('treeitem', { name: /^Romeo and Juliet/ }).click();
  const transport = page.getByRole('group', { name: 'Transport' });
  await transport.getByRole('button', { name: 'GO' }).click();
  await expect(page.locator('[data-current]')).toContainText('Night in Verona');
  const status = page.getByRole('region', { name: 'Status' });
  await expect(status.locator('.bar i')).toHaveAttribute('style', /width:\s*100%/, { timeout: 5000 });
  await annotate(page, [
    { target: transport.getByRole('button', { name: 'GO' }), badge: 1, ring: true },
    { target: status.locator('.now'), badge: 2, ring: true },
    { target: status.locator('.next'), badge: 3, ring: true },
  ]);
  await shoot(page, 'tutorial-go', [page.getByLabel('Cue list name'), transport, cues]);
  await page.getByRole('button', { name: 'Stop all' }).click();
});

test('playing live', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Show: My first show')).toBeVisible();
  const mode = page.getByRole('complementary', { name: 'Master controls' }).locator('button.mode');

  // A second look to play with: a scene from the Simple Desk.
  await go(page, 'Simple Desk');
  await page.getByRole('button', { name: 'Selection & intentions' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await page.getByRole('button', { name: 'Clear selection' }).click();
  await page.getByRole('button', { name: 'Wash', exact: true }).click();
  await page.getByTitle('#0000ff', { exact: true }).click();
  await page.getByRole('button', { name: 'Full' }).click();
  await expect.poll(() => programmerSize(page)).toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Save as scene' }).click();
  await answer(page, 'Night');
  await page.getByRole('button', { name: 'Clear', exact: true }).click();

  // 1. A frame of buttons, one per look.
  await go(page, 'Virtual Console');
  await expect(mode).toHaveText('Design mode');
  await page.getByRole('button', { name: 'Frame from functions…' }).click();
  const dialog = page.getByRole('dialog');
  for (const f of ['Warm', 'Night', 'Romeo and Juliet']) await dialog.getByLabel(`Select ${f}`).check();
  await dialog.getByLabel('Solo frame (one at a time)').check();
  await dialog.getByLabel('Frame name').fill('Looks');
  await shoot(page, 'tutorial-frame', dialog);
  await dialog.getByRole('button', { name: 'Create 3 buttons' }).click();
  await expect(dialog).toHaveCount(0);
  await page.keyboard.press('Escape');

  // 2. Show mode, and play.
  await annotate(page, [{ target: mode, ring: true, arrow: 'Switch to Show mode', from: 'left' }]);
  await shoot(page, 'tutorial-console');
  await mode.click();
  await expect(mode).toHaveText('SHOW mode');
  await page.getByRole('button', { name: 'Warm', exact: true }).click();
  await shoot(page, 'tutorial-show', page.getByText('Looks (solo)', { exact: true }).locator('..'));

  // 3. The controls that are always there.
  const bar = page.getByRole('complementary', { name: 'Master controls' });
  await annotate(page, [
    { target: bar.getByRole('button', { name: /^Blackout|^BLACKOUT/ }), badge: 1 },
    { target: bar.locator('button.tap'), badge: 2 },
    { target: bar.getByRole('button', { name: 'Stop all' }), badge: 3 },
    { target: page.getByText('GM', { exact: true }), badge: 4 },
  ]);
  await shoot(page, 'tutorial-masters', bar, 40);
  await page.getByRole('button', { name: 'Stop all' }).click();
  await mode.click();
});
