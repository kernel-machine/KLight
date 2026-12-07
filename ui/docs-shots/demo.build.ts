// Builds the demo show of the documentation (docs/demo/show.klight.json)
// from an empty show, through the UI: `npm run docs:demo`. The shots then
// start from a copy of it, so they all show the same lights and cues.
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';

const DEMO = resolve('../docs/demo/show.klight.json');

/** Answers the question the app asks in its own dialog (text, then the main button). */
async function answer(page: Page, text: string) {
  const dialog = page.getByRole('dialog').last();
  await dialog.getByRole('textbox').fill(text);
  await dialog.locator('footer button.primary').click();
}

async function programmerSize(page: Page): Promise<number> {
  return (await (await page.request.get('/api/runtime')).json()).state.programmer.length;
}

/** Sets the group in the Simple Desk to a color and a level. */
async function look(page: Page, group: string, color: string, level: number) {
  await page.getByRole('button', { name: 'Simple Desk' }).click();
  await page.getByRole('button', { name: 'Selection & intentions' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  await expect.poll(() => programmerSize(page)).toBe(0);
  await page.getByRole('button', { name: group, exact: true }).click();
  await page.getByTitle(color, { exact: true }).click();
  const intensity = page.getByRole('slider').first();
  await intensity.fill(String(level));
  await intensity.dispatchEvent('change');
  await expect.poll(() => programmerSize(page)).toBeGreaterThan(0);
}

test('the demo show', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();

  // Four RGB pars on the front truss, in one group.
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await page.getByLabel('Manufacturer').selectOption('Generic');
  await page.getByLabel('Model').selectOption({ label: 'RGB Par' });
  await page.getByLabel('Count').fill('4');
  await page.getByPlaceholder('Name (default: model)').fill('Front');
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  for (const n of [1, 2, 3, 4]) await page.getByLabel(`Select Front ${n}`).check();
  await page.getByRole('button', { name: 'Create group' }).click();
  await answer(page, 'Front pars');
  await expect(page.getByRole('treeitem', { name: 'Group Front pars' })).toBeVisible();

  // A cue list of three looks, recorded from the Simple Desk.
  await page.getByRole('button', { name: 'FX', exact: true }).click();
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
    await page.getByRole('button', { name: 'FX', exact: true }).click();
    await page.getByRole('treeitem', { name: /^Act 1/ }).click();
    await page.getByRole('button', { name: /^Record cue/ }).click();
    await expect(cues).toHaveCount(i + 1);
    const field = cues.nth(i).getByLabel('Name');
    await field.fill(name);
    await field.press('Enter');
    await expect(field).toHaveValue(name);
  }

  // Nothing left in the programmer, and the show saved where the docs keep it.
  await page.getByRole('button', { name: 'Simple Desk' }).click();
  await page.getByRole('button', { name: 'Selection & intentions' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
  const saved = await page.request.post('/api/show/save-as', { data: { path: DEMO, overwrite: true } });
  expect(saved.ok(), await saved.text()).toBe(true);
  const show = JSON.parse(readFileSync(DEMO, 'utf8'));
  show.name = 'Demo';
  writeFileSync(DEMO, `${JSON.stringify(show, null, 2)}\n`);
});
