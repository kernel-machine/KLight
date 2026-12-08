// Shots of the carousel on the home page: whole windows, no annotations,
// each showing one of the best features of KLight at work.
import { expect, test, type Page } from '@playwright/test';
import { shoot } from './annotate';

/** A big monitor window: its size is a preference the user can drag. */
const BIG = { w: 1380, h: 820, right: 8, bottom: 40 };

const fx = (page: Page) => page.getByRole('button', { name: 'FX', exact: true }).click();
const fn = (page: Page, name: string) => page.getByRole('treeitem', { name: new RegExp(`^${name}`) });

test('home', async ({ page }) => {
  await page.addInitScript((size) => localStorage.setItem('klight.monitor.size', JSON.stringify(size)), BIG);
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  const mode = page.getByRole('complementary', { name: 'Master controls' }).locator('button.mode');
  // Other suites may leave values in the programmer: start clean.
  await page.getByRole('button', { name: 'Simple Desk' }).click();
  await page.getByRole('button', { name: 'Clear', exact: true }).click();

  // Pixel effects: the matrix editor, its preview running.
  await fx(page);
  await fn(page, 'Bar chase').click();
  await fn(page, 'Bar chase').getByRole('button', { name: 'Start' }).click();
  await page.waitForTimeout(700);
  await shoot(page, 'home-matrix');
  await page.getByRole('complementary', { name: 'Master controls' }).getByRole('button', { name: 'Stop all' }).click();

  // The cue list of a theatre show, running.
  await fn(page, 'Act 1').click();
  const transport = page.getByRole('group', { name: 'Transport' });
  const status = page.getByRole('region', { name: 'Status' });
  await transport.getByRole('button', { name: 'GO' }).click();
  await expect(status.locator('.bar i')).toHaveAttribute('style', /width:\s*100%/, { timeout: 5000 });
  await shoot(page, 'home-cues');
  await page.getByRole('complementary', { name: 'Master controls' }).getByRole('button', { name: 'Stop all' }).click();

  // The Simple Desk: what you want, not which channel.
  await page.getByRole('button', { name: 'Simple Desk' }).click();
  await page.getByRole('button', { name: 'Spots', exact: true }).click();
  await shoot(page, 'home-desk');
  await page.getByRole('button', { name: 'Clear selection' }).click();

  // The virtual console in Show mode, a look and two effects playing.
  await page.getByRole('button', { name: 'Virtual Console', exact: true }).click();
  await expect(mode).toHaveText('Design mode');
  await mode.click();
  await expect(mode).toHaveText('SHOW mode');
  for (const name of ['Warm front', 'Spots circle', 'Bar chase']) {
    await page.getByRole('button', { name, exact: true }).click();
  }
  // The cue list at its first cue.
  await page.getByRole('button', { name: /^Next of / }).click();
  await expect(page.getByText('Cue 1', { exact: true })).toBeVisible();
  // Every widget lit by now.
  await page.waitForTimeout(500);
  await shoot(page, 'home-console');

  // The sandbox: edit blind while the audience keeps seeing the show.
  await page.getByRole('button', { name: 'Sandbox', exact: true }).click();
  const bar = page.getByRole('group', { name: 'Sandbox' });
  await expect(bar).toBeVisible();
  await page.keyboard.press('Escape');
  await shoot(page, 'home-sandbox');
  await bar.getByRole('button', { name: 'Discard' }).click();
  await page.getByRole('dialog').locator('footer button.primary').click();
  await expect(bar).toHaveCount(0);

  // The 3D view, a full look playing.
  await page.getByRole('complementary', { name: 'Master controls' }).getByRole('button', { name: 'Stop all' }).click();
  await mode.click();
  await expect(mode).toHaveText('Design mode');
  await fx(page);
  for (const name of ['Warm front', 'Spots open', 'Spots circle', 'Bar chase']) {
    await fn(page, name).getByRole('button', { name: 'Start' }).click();
  }
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  const monitor = page.locator('.panel', { has: page.getByText('DMX monitor', { exact: true }) }).last();
  await page.getByText('3D view', { exact: true }).click();
  const on = page.getByRole('button', { name: 'Turn it on' });
  if (await on.count()) await on.click();
  await page.getByLabel('3D view quality').selectOption('high');
  await page.getByRole('button', { name: 'FOH', exact: true }).click();
  await expect(monitor.locator('canvas')).toBeVisible();
  await page.waitForTimeout(1500);
  await shoot(page, 'home-3d');

  await monitor.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('complementary', { name: 'Master controls' }).getByRole('button', { name: 'Stop all' }).click();
});
