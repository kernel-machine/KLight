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

test('fixtures: the bulb lights a fixture on stage and gives it back', async ({ page, baseURL }) => {
  await page.setViewportSize({ width: 1400, height: 1000 });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();

  // The DMX the engine sends, as a monitor sees it.
  const ws = new WebSocket(`${baseURL!.replace(/^http/, 'ws')}/ws`);
  let frame: number[] = [];
  ws.onmessage = (ev) => {
    const m = JSON.parse(String(ev.data));
    if (m.type === 'dmx' && m.universe === 1) frame = m.data;
  };
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  ws.send(JSON.stringify({ type: 'hello', name: 'e2e', token: null }));
  ws.send(JSON.stringify({ type: 'subscribe_dmx', universes: [1], max_rate_hz: null, live: true }));
  // The first par is at address 100 after the earlier test (channels 100–105).
  const lit = () => frame.slice(99, 105).some((v) => v > 0);

  const bulb = page.getByRole('button', { name: 'Highlight RGBW Dimmer Par 1' });
  await expect(bulb).toBeEnabled();
  await expect.poll(lit).toBe(false);
  await bulb.click();
  await expect(bulb).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(lit).toBe(true);
  await bulb.click();
  await expect(bulb).toHaveAttribute('aria-pressed', 'false');
  await expect.poll(lit).toBe(false);

  // Leaving the screen gives the lights back too.
  await bulb.click();
  await expect.poll(lit).toBe(true);
  await page.getByRole('button', { name: 'Virtual Console', exact: true }).click();
  await expect.poll(lit).toBe(false);
  ws.close();
});
