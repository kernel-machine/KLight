// The patch grid: the 512 addresses of a universe, where fixtures are dragged
// to other addresses. A spec file of its own, so the addresses start empty.
import { expect, test, type Page } from '@playwright/test';

async function patch(page: Page, manufacturer: string, model: string, count: number) {
  await page.getByLabel('Manufacturer').selectOption(manufacturer);
  await page.getByLabel('Model').selectOption(model);
  await page.getByLabel('Count').fill(String(count));
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
}

test('patch grid: a drop moves a fixture, swaps two, and is refused over two', async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 1000 });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  // Three 6-channel pars at 1, 7 and 13, a 3-channel par at 19, a pixel bar at 22.
  await patch(page, 'Generic', 'Generic/RGBW Dimmer Par', 3);
  await expect(page.getByLabel('Address')).toHaveValue('19');
  await patch(page, 'Generic', 'Generic/RGB Par', 1);
  await expect(page.getByLabel('Address')).toHaveValue('22');
  await patch(page, 'Test', 'Test/Pixel Bar 4', 1);

  await page.getByRole('tab', { name: 'Addresses' }).click();
  const grid = page.getByRole('grid', { name: 'Patch grid' });
  const cell = (address: number) => grid.locator(`[data-address="${address}"]`);
  await expect(grid.locator('.cell')).toHaveCount(512);
  await expect(cell(1)).toHaveAccessibleName('RGBW Dimmer Par 1 channel 1');
  await expect(cell(19)).toHaveAccessibleName('RGB Par channel 1');

  // Onto free channels: it moves. Grabbed by its third channel, it keeps that offset.
  await cell(3).dragTo(cell(102));
  await expect(cell(100)).toHaveAccessibleName('RGBW Dimmer Par 1 channel 1');
  await expect(cell(1)).toHaveAccessibleName('Address 1');

  // Onto another fixture of the same size: they swap.
  await cell(13).dragTo(cell(7));
  await expect(cell(7)).toHaveAccessibleName('RGBW Dimmer Par 3 channel 1');
  await expect(cell(13)).toHaveAccessibleName('RGBW Dimmer Par 2 channel 1');

  // A 3-channel par onto a 6-channel one next to it: they stay side by side, swapped.
  await cell(19).dragTo(cell(13));
  await expect(cell(13)).toHaveAccessibleName('RGB Par channel 1');
  await expect(cell(16)).toHaveAccessibleName('RGBW Dimmer Par 2 channel 1');

  // Over two fixtures: refused, with the reason, and nothing moves.
  await cell(100).dragTo(cell(10));
  await expect(page.getByRole('alert')).toContainText('would overlap');
  await expect(cell(100)).toHaveAccessibleName('RGBW Dimmer Par 1 channel 1');

  // Click a fixture, then a cell: the preview shows where everything lands.
  await cell(100).click();
  await cell(7).hover();
  await expect(grid.locator('.cell.land')).toHaveCount(12);
  await expect(page.getByRole('status')).toContainText('Swap');
  if (process.env.SHOT) await page.locator('main').screenshot({ path: `${process.env.SHOT}-preview.png` });
  // Over two fixtures the preview says why, in red.
  await cell(10).hover();
  await expect(page.getByRole('alert')).toContainText('would overlap');
  await expect(grid.locator('.cell.blocked')).toHaveCount(6);
  if (process.env.SHOT) await page.locator('main').screenshot({ path: `${process.env.SHOT}-refused.png` });
  await page.keyboard.press('Escape');
  await expect(grid.locator('.cell.land')).toHaveCount(0);

  // One undo step per drop.
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(cell(13)).toHaveAccessibleName('RGBW Dimmer Par 2 channel 1');
  await expect(cell(19)).toHaveAccessibleName('RGB Par channel 1');
  if (process.env.SHOT) await page.locator('main').screenshot({ path: `${process.env.SHOT}-grid.png` });
});
