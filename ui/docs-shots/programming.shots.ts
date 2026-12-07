// Shots of docs/how-to/programming/*.md and docs/reference/screens/fx.md.
import { expect, test, type Page } from '@playwright/test';
import { annotate, shoot } from './annotate';

const open = (page: Page, name: string) => page.getByRole('treeitem', { name: new RegExp(`^${name}`) }).click();

test('programming', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'FX', exact: true }).click();
  const editor = page.locator('.editor').first();

  // The FX screen: the functions on the left, the editor on the right.
  await open(page, 'Warm front');
  const tree = page.locator('.panel', { has: page.getByRole('heading', { name: 'Functions' }) }).first();
  await annotate(page, [
    { target: tree.getByRole('button', { name: 'New scene', exact: true }), badge: 1 },
    { target: page.getByRole('treeitem', { name: /^Warm front/ }), badge: 2 },
    { target: page.getByLabel('Scene name'), badge: 3 },
  ]);
  await shoot(page, 'fx-screen');

  // The scene editor: lights, then what to set, then the values and times.
  await annotate(page, [
    // The editor numbers these two itself.
    { target: page.getByRole('region', { name: 'Choose lights' }), ring: true },
    { target: page.getByRole('region', { name: 'Set a value' }), ring: true },
    { target: page.getByRole('tab', { name: 'Values' }), badge: 3 },
    { target: page.getByText('Timing', { exact: true }), badge: 4 },
    { target: page.getByRole('group', { name: 'Test' }), badge: 5 },
  ]);
  await shoot(page, 'scene-editor', [page.getByLabel('Scene name'), page.getByRole('button', { name: 'More actions' }), page.getByText('Timing', { exact: true })]);

  // The chaser editor.
  await open(page, 'Front colors');
  await annotate(page, [
    { target: page.getByRole('region', { name: 'Chaser settings' }), badge: 1, ring: true },
    { target: page.getByRole('region', { name: 'Timeline' }), badge: 2, ring: true },
    { target: page.getByRole('list', { name: 'Chaser steps' }), badge: 3, ring: true },
    { target: page.getByRole('button', { name: 'Add steps…' }), badge: 4 },
  ]);
  await shoot(page, 'chaser-editor', [page.getByLabel('Chaser name'), page.getByRole('button', { name: 'Add steps…' }), page.getByRole('button', { name: 'More actions' })]);

  // The movement editor.
  await open(page, 'Spots circle');
  await annotate(page, [
    { target: page.locator('svg[aria-label="Movement preview"]'), badge: 1, ring: true },
    { target: page.getByLabel('Movement group'), badge: 2 },
    { target: page.getByLabel('Shape', { exact: true }), badge: 3 },
    { target: page.getByRole('group', { name: 'Phase presets' }), badge: 4 },
  ]);
  await shoot(page, 'movement-editor', editor);

  // The matrix editor.
  await open(page, 'Bar chase');
  await annotate(page, [
    { target: page.getByLabel('Matrix group'), badge: 1 },
    { target: page.getByRole('group', { name: 'Controls' }), badge: 2 },
    { target: page.getByRole('group', { name: 'Algorithm' }), badge: 3, ring: true },
  ]);
  await shoot(page, 'matrix-editor', editor);

  // A palette is stored from the Simple Desk.
  await page.getByRole('button', { name: 'Simple Desk' }).click();
  await page.getByRole('button', { name: 'Front pars', exact: true }).click();
  await page.getByTitle('#ff00ff', { exact: true }).click();
  const kind = page.locator('select').filter({ has: page.locator('option', { hasText: 'Beam' }) });
  await kind.selectOption('Color');
  await annotate(page, [
    { target: page.getByRole('button', { name: 'Front pars', exact: true }), badge: 1, at: 'top' },
    { target: page.getByTitle('#ff00ff', { exact: true }), badge: 2, at: 'top' },
    { target: kind, badge: 3, at: 'top' },
    { target: page.getByRole('button', { name: 'New palette' }), badge: 4, at: 'top' },
  ]);
  await shoot(page, 'palette-new');
  await page.getByRole('button', { name: 'Selection & intentions' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();
});
