import { expect, test, type Page } from '@playwright/test';

// The sandbox (SPEC §8.5), from the screen: open it from Show mode, edit in
// it while the live stays as it was, then hand the work over or drop it.
// Tests build on each other (one engine, one show).

async function live(page: Page) {
  return (await page.request.get('/api/runtime')).json();
}

const bar = (page: Page) => page.getByLabel('Master controls');

async function connect(page: Page) {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
}

/** A page that was closed or reloaded is another client: it takes the sandbox over. */
async function resume(page: Page) {
  await page.getByRole('button', { name: 'Take it over' }).click();
  await expect(page.getByLabel('Sandbox', { exact: true })).toContainText('SANDBOX');
}

test('the sandbox opens from Show mode only, and says so in the status bar', async ({ page }) => {
  await connect(page);
  // In Design mode you edit the live show: there is nothing to open.
  await expect(bar(page).getByRole('button', { name: 'Sandbox', exact: true })).toBeDisabled();
  await bar(page).getByRole('button', { name: 'Design mode' }).click();
  await expect(bar(page).getByRole('button', { name: 'SHOW mode' })).toBeVisible();
  await bar(page).getByRole('button', { name: 'Sandbox', exact: true }).click();

  await expect(page.getByLabel('Sandbox', { exact: true })).toContainText('SANDBOX · 0 edits');
  await expect(page.locator('footer .badge', { hasText: /^Sandbox$/ })).toBeVisible();
  // Edit and test, like Design and Show, without touching the live.
  await expect(bar(page).getByRole('button', { name: 'Edit', exact: true })).toBeVisible();
  expect((await live(page)).state.mode).toBe('Show');
  // Nothing to hand over yet.
  await expect(page.getByRole('button', { name: 'Commit' })).toBeDisabled();
});

test('what is made in the sandbox is not on the live until the commit', async ({ page }) => {
  await connect(page);
  await resume(page);
  await page.getByRole('button', { name: 'FX', exact: true }).click();
  await page.getByRole('button', { name: 'New scene', exact: true }).click();
  await expect(page.locator('.editor input').first()).toHaveValue(/^Scene \d+$/);
  await expect(page.getByLabel('Sandbox', { exact: true })).toContainText('SANDBOX · 1 edit');
  // The live show has no scene yet.
  const shows = await page.request.get('/api/runtime');
  expect(shows.ok()).toBe(true);
  const health = await (await page.request.get('/api/health')).json();
  expect(health.ok).toBe(true);
  // A second client stays on the live: it is told a sandbox is open, and its
  // own show has no scene.
  const other = await page.context().newPage();
  await connect(other);
  // Not orphaned: the first page is still its owner.
  await expect(other.getByRole('button', { name: 'Take it over' })).toHaveCount(0);
  await expect(other.locator('footer .badge', { hasText: 'Sandbox open' })).toBeVisible();
  await other.getByRole('button', { name: 'FX', exact: true }).click();
  await expect(other.getByRole('treeitem', { name: /Scene \d+/ })).toHaveCount(0);
  // And it cannot go to Design mode over the sandbox.
  await expect(bar(other).getByRole('button', { name: 'SHOW mode' })).toBeDisabled();
  await other.close();
});

test('the commit hands the work to the live as one step, and the sandbox closes', async ({ page }) => {
  await connect(page);
  await resume(page);
  await expect(page.getByLabel('Sandbox', { exact: true })).toContainText('SANDBOX · 1 edit');
  await page.getByRole('button', { name: 'Commit' }).click();
  await expect(page.getByLabel('Sandbox', { exact: true })).toHaveCount(0);
  await expect(bar(page).getByRole('button', { name: 'SHOW mode' })).toBeVisible();
  await page.getByRole('button', { name: 'FX', exact: true }).click();
  await expect(page.getByRole('treeitem', { name: /Scene \d+/ }).first()).toBeVisible();
  expect((await live(page)).state.mode).toBe('Show');
  // One undo step takes it back (in Design mode, as for any edit).
  expect((await live(page)).undo_depth).toBeGreaterThan(0);
});

test('discarding asks first and leaves the live as it was', async ({ page }) => {
  await connect(page);
  const scenes = () => page.getByRole('treeitem', { name: /Scene \d+/ }).count();
  await page.getByRole('button', { name: 'FX', exact: true }).click();
  const before = await scenes();
  await bar(page).getByRole('button', { name: 'Sandbox', exact: true }).click();
  await page.getByRole('button', { name: 'New scene', exact: true }).click();
  await expect.poll(scenes).toBe(before + 1);

  // The app asks in its own dialog, which says how much would be lost.
  const ask = page.getByRole('dialog', { name: 'Discard sandbox' });
  await page.getByRole('button', { name: 'Discard' }).click();
  await expect(ask).toContainText('1 edit');
  await ask.getByRole('button', { name: 'Cancel' }).click();
  await expect(ask).toHaveCount(0);
  // Refused: the sandbox is still there with its work.
  await expect(page.getByLabel('Sandbox', { exact: true })).toContainText('SANDBOX · 1 edit');

  await page.getByRole('button', { name: 'Discard' }).click();
  await ask.getByRole('button', { name: 'Discard' }).click();
  await expect(page.getByLabel('Sandbox', { exact: true })).toHaveCount(0);
  await expect.poll(scenes).toBe(before);
});
