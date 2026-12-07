// Shots of docs/reference/screens/stage.md and of the home page: the 2D plan
// and the 3D view, with a look playing so the beams show.
import { expect, test, type Page } from '@playwright/test';
import { annotate, shoot } from './annotate';

/** A big monitor window: its size is a preference the user can drag. */
const BIG = { w: 1380, h: 820, right: 8, bottom: 40 };

async function play(page: Page, ...functions: string[]) {
  await page.getByRole('button', { name: 'FX', exact: true }).click();
  for (const f of functions) {
    await page.getByRole('treeitem', { name: new RegExp(`^${f}`) }).getByRole('button', { name: 'Start' }).click();
  }
}

test('stage', async ({ page }) => {
  await page.addInitScript((size) => localStorage.setItem('klight.monitor.size', JSON.stringify(size)), BIG);
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await play(page, 'Warm front', 'Spots open', 'Spots circle', 'Bar chase');

  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  const monitor = page.locator('.panel', { has: page.getByText('DMX monitor', { exact: true }) }).last();

  // The plan from above, with a head selected to show its fields.
  await page.getByText('2D view', { exact: true }).click();
  const plan = page.getByLabel('Stage plan seen from above');
  await expect(plan).toBeVisible();
  // The plan is drawn on a canvas: find its rectangle from the pixels, then
  // click where Spot 2 hangs (x 5 m, y 1.5 m on the 12 × 8 m plan).
  const rect = await plan.evaluate((c: HTMLCanvasElement) => {
    const ctx = c.getContext('2d');
    if (!ctx) return null;
    const { width: w, height: h } = c;
    const px = (x: number, y: number) => Array.from(ctx.getImageData(x, y, 1, 1).data).join();
    const bg = px(1, 1);
    let left = 0, right = w - 1, top = 0;
    while (left < w && px(left, h >> 1) === bg) left++;
    while (right > 0 && px(right, h >> 1) === bg) right--;
    while (top < h && px(w >> 1, top) === bg) top++;
    const k = c.getBoundingClientRect().width / w;
    return { x: left * k, y: top * k, w: (right - left) * k };
  });
  if (!rect) throw new Error('no 2D plan');
  const at = await plan.boundingBox();
  if (!at) throw new Error('no 2D plan');
  const m = rect.w / 12;
  await page.mouse.click(at.x + rect.x + 5 * m, at.y + rect.y + 1.5 * m);
  await expect(page.getByLabel('Height in metres')).toBeVisible();
  const tools = page.getByLabel('Stage layout tools');
  await annotate(page, [
    { target: page.getByLabel('Height in metres'), badge: 1, at: 'top' },
    { target: page.getByLabel('Rotation in degrees'), badge: 2, at: 'top' },
    { target: page.getByLabel('Mount'), badge: 3, at: 'top' },
  ]);
  await shoot(page, 'stage-2d', monitor, 8);
  await page.keyboard.press('Escape');
  await tools.scrollIntoViewIfNeeded();

  // The 3D view, from the front of house.
  await page.getByText('3D view', { exact: true }).click();
  const on = page.getByRole('button', { name: 'Turn it on' });
  if (await on.count()) await on.click();
  await page.getByLabel('3D view quality').selectOption('high');
  await page.getByRole('button', { name: 'FOH', exact: true }).click();
  const canvas = monitor.locator('canvas');
  await expect(canvas).toBeVisible();
  // Let the movement and the chase reach a nice moment, the same each run.
  await page.waitForTimeout(1500);
  await shoot(page, 'stage-3d', canvas, 0);
  await annotate(page, [
    { target: page.getByLabel('3D view quality'), badge: 1, at: 'bottom' },
    { target: page.getByRole('button', { name: 'FOH', exact: true }), badge: 2, at: 'bottom' },
    { target: page.getByRole('button', { name: 'Point', exact: true }), badge: 3, at: 'bottom' },
    { target: page.getByRole('button', { name: 'Move', exact: true }), badge: 4, at: 'bottom' },
  ]);
  await shoot(page, 'stage-3d-tools', monitor, 8);

  // Turned to three quarters: drag the camera.
  const box = await canvas.boundingBox();
  if (!box) throw new Error('no 3D canvas');
  const cx = box.x + box.width / 2;
  const cy = box.y + box.height / 2;
  await page.mouse.move(cx, cy);
  await page.mouse.down();
  await page.mouse.move(cx - 110, cy + 12, { steps: 12 });
  await page.mouse.up();
  // A step back, to see the whole rig.
  await page.mouse.wheel(0, 500);
  await page.waitForTimeout(500);
  await shoot(page, 'stage-3d-angle', canvas, 0);

  // The big window covers the bar on the right: close it first.
  await monitor.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: 'Stop all' }).click();
});
