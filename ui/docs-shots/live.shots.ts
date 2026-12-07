// Shots of docs/how-to/live/*.md and the reference of their screens.
import { expect, test } from '@playwright/test';
import { annotate, shoot } from './annotate';

test('live', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  const mode = page.getByRole('complementary', { name: 'Master controls' }).locator('button.mode');

  // The console in Design mode: the toolbar adds widgets.
  await page.getByRole('button', { name: 'Virtual Console', exact: true }).click();
  await expect(mode).toHaveText('Design mode');
  const looks = page.getByText('Looks (solo)', { exact: true });
  const effects = page.getByText('Effects', { exact: true });
  await annotate(page, [
    { target: page.getByRole('button', { name: 'Button', exact: true }), badge: 1, at: 'bottom' },
    { target: page.getByRole('button', { name: 'Frame from functions…' }), badge: 2, at: 'bottom' },
    { target: page.getByRole('button', { name: 'Fader bank…' }), badge: 3, at: 'bottom' },
    { target: page.getByLabel('Map'), badge: 4, at: 'bottom' },
    { target: mode, badge: 5, ring: true },
  ]);
  await shoot(page, 'vc-design');

  // A widget selected: its properties.
  await page.getByRole('button', { name: 'Warm front', exact: true }).click();
  await page.waitForTimeout(300);
  await shoot(page, 'vc-properties');
  await page.keyboard.press('Escape');

  // Show mode: the widgets play.
  await mode.click();
  await expect(mode).toHaveText('SHOW mode');
  await page.getByRole('button', { name: 'Warm front', exact: true }).click();
  await annotate(page, [
    { target: looks, badge: 1 },
    { target: effects, badge: 2 },
  ]);
  await shoot(page, 'vc-show', [looks, effects, page.getByRole('button', { name: 'Bar chase', exact: true })]);

  // The sandbox, opened from Show mode.
  const sandbox = page.getByRole('button', { name: 'Sandbox', exact: true });
  await annotate(page, [{ target: sandbox, arrow: 'Sandbox', from: 'left' }]);
  await shoot(page, 'sandbox-enter', [mode, page.getByRole('complementary', { name: 'Master controls' }).getByRole('button', { name: 'Stop all' })]);
  await sandbox.click();
  const bar = page.getByRole('group', { name: 'Sandbox' });
  await expect(bar).toBeVisible();
  await annotate(page, [
    { target: bar.locator('.tag'), badge: 1 },
    { target: bar.getByRole('button', { name: 'Commit' }), badge: 2 },
    { target: bar.getByRole('button', { name: 'Discard' }), badge: 3 },
    { target: bar.getByRole('button', { name: /^Follow live/ }), badge: 4 },
  ]);
  await shoot(page, 'sandbox-bar', [mode, bar]);
  await bar.getByRole('button', { name: 'Discard' }).click();
  await page.getByRole('dialog').locator('footer button.primary').click();
  await expect(bar).toHaveCount(0);
  await page.getByRole('complementary', { name: 'Master controls' }).getByRole('button', { name: 'Stop all' }).click();
  await mode.click();
  await expect(mode).toHaveText('Design mode');

  // The Simple Desk.
  await page.getByRole('button', { name: 'Simple Desk' }).click();
  await page.getByRole('button', { name: 'Spots', exact: true }).click();
  const panel = (name: string) => page.locator('.panel', { has: page.getByRole('heading', { name, exact: true }) }).first();
  await annotate(page, [
    { target: panel('Selection'), badge: 1, ring: true },
    { target: panel('Intentions'), badge: 2, ring: true },
    { target: panel('Programmer'), badge: 3, ring: true },
    { target: page.getByRole('button', { name: 'DMX channels' }), badge: 4, at: 'top' },
  ]);
  await shoot(page, 'simple-desk');
  await page.getByRole('button', { name: 'Clear selection' }).click();
});

test('devices and show', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();

  await page.getByRole('button', { name: 'Devices', exact: true }).click();
  await annotate(page, [
    { target: page.getByText(/^Tempo source/).first(), badge: 1 },
    { target: page.getByRole('button', { name: '+ Add input' }), badge: 2, at: 'bottom' },
    { target: page.getByRole('button', { name: 'Learn ▾' }), badge: 3, at: 'bottom' },
    { target: page.getByText('Controllers', { exact: true }), badge: 4 },
    { target: page.getByText('Mappings', { exact: true }), badge: 5 },
    { target: page.getByText('Outputs', { exact: true }), badge: 6 },
  ]);
  await shoot(page, 'devices');

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await shoot(page, 'settings', [page.getByRole('heading', { name: 'Settings' }), page.getByText(/^KLight \d/)]);

  await page.getByRole('button', { name: 'Show…' }).click();
  await shoot(page, 'show-management', page.getByRole('dialog'));
  await page.getByRole('dialog').getByRole('button', { name: 'Close' }).click();

  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  const monitor = page.locator('.panel', { has: page.getByText('DMX monitor', { exact: true }) }).last();
  await shoot(page, 'dmx-monitor', monitor, 8);
});
