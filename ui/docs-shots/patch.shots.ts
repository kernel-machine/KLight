// Shots of docs/how-to/patch/*.md and docs/reference/screens/fixtures.md.
import { expect, test } from '@playwright/test';
import { annotate, shoot } from './annotate';

test('patch', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();

  // The whole screen, as a map of its parts.
  const tree = page.locator('.panel', { has: page.getByRole('heading', { name: 'Universes' }) }).first();
  const add = page.locator('.panel', { has: page.getByRole('heading', { name: 'Add fixtures' }) }).first();
  await annotate(page, [
    { target: tree, badge: 1, ring: true },
    { target: add, badge: 2, ring: true },
  ]);
  await shoot(page, 'fixtures-screen');

  // Adding fixtures: pick, then where, then Patch.
  await page.getByLabel('Manufacturer').selectOption('Generic');
  await page.getByLabel('Model').selectOption({ label: 'RGB Par' });
  await page.getByLabel('Count').fill('2');
  await annotate(page, [
    { target: page.getByPlaceholder('Search manufacturer or model…'), badge: 1 },
    { target: page.getByLabel('Manufacturer'), badge: 2 },
    { target: page.getByLabel('Model'), badge: 3 },
    { target: add.locator('label', { hasText: /^Mode(?!l)/ }).locator('select'), badge: 4 },
    { target: add.getByLabel('Universe'), badge: 5 },
    { target: page.getByLabel('Address'), badge: 6 },
    { target: page.getByLabel('Count'), badge: 7 },
    { target: page.getByPlaceholder('Name (default: model)'), badge: 8 },
    { target: page.getByRole('button', { name: 'Patch', exact: true }), badge: 9 },
  ]);
  await shoot(page, 'add-fixtures', add);

  // A group: tick the fixtures, Create group.
  for (const n of [1, 2]) await page.getByLabel(`Select Front ${n}`, { exact: true }).check();
  await annotate(page, [
    { target: page.getByLabel('Select Front 1', { exact: true }), ring: true },
    { target: page.getByLabel('Select Front 2', { exact: true }), ring: true },
    { target: page.getByRole('button', { name: 'Create group' }), arrow: 'Create group', from: 'above' },
  ]);
  await shoot(page, 'create-group', tree);
  for (const n of [1, 2]) await page.getByLabel(`Select Front ${n}`, { exact: true }).uncheck();

  // The editor of a group: name, grid, order.
  await page.getByRole('treeitem', { name: 'Group Spots' }).click();
  const group = page.locator('.panel', { has: page.getByRole('heading', { name: 'Group: Spots' }) }).first();
  await annotate(page, [
    { target: page.getByLabel('Group name'), badge: 1 },
    { target: page.getByLabel('Grid width'), badge: 2 },
    { target: group.getByRole('button', { name: 'Arrange' }), badge: 3 },
    { target: page.getByLabel('Head Spot 1'), badge: 4 },
  ]);
  await shoot(page, 'group-editor', group);

  // The settings of one moving head.
  await page.locator('.tree li', { hasText: 'Spot 1' }).first().locator('button.fx').click();
  const fixture = page.locator('.panel', { has: page.getByRole('heading', { name: 'Orientation' }) }).first();
  await annotate(page, [
    { target: page.getByRole('heading', { name: 'Orientation' }), badge: 1 },
    { target: page.getByRole('heading', { name: 'Position limits' }), badge: 2 },
    { target: page.getByRole('heading', { name: 'Areas' }), badge: 3 },
  ]);
  await shoot(page, 'fixture-settings', [fixture.getByRole('heading', { name: /^Spot 1/ }), fixture.getByRole('button', { name: 'Add area' })]);

  // The patch as a grid of addresses.
  await page.getByText('Addresses', { exact: true }).click();
  await annotate(page, [{ target: page.getByText('Drag a fixture to another address', { exact: false }), ring: true }]);
  await shoot(page, 'patch-grid');
});
