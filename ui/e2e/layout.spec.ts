// Scrolling and sizing of screens: a spec file of its own, because these tests fill the show
// (24 scenes, a widget) and need the first screen of an empty one.
import { expect, test } from '@playwright/test';

test('FX function list scrolls without scrolling the page', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'FX', exact: true }).click();

  for (let i = 0; i < 24; i++) {
    await page.getByRole('button', { name: 'New scene', exact: true }).click();
    await expect(page.locator('.fx .fn')).toHaveCount(i + 1);
  }

  // Return with no function selected, so the editor itself does not need to scroll.
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await page.getByRole('button', { name: 'FX', exact: true }).click();

  const sidebar = page.locator('.fx .list');
  await expect.poll(() =>
    sidebar.evaluate((el) => el.scrollHeight > el.clientHeight),
  ).toBe(true);
  await expect.poll(() =>
    page.locator('main').evaluate((el) => el.scrollHeight <= el.clientHeight),
  ).toBe(true);

  await sidebar.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await expect.poll(() =>
    sidebar.evaluate((el) => el.scrollTop > 0),
  ).toBe(true);
  await expect(page.locator('main')).toHaveJSProperty('scrollTop', 0);
});

test('Virtual Console widget inspector stays inside the frame and scrolls alone', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 600 });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Virtual Console', exact: true }).click();
  // A new engine starts in Design mode (the button names the current mode): the widget toolbar is there.
  await expect(page.getByRole('button', { name: 'Design mode' })).toBeVisible();
  await page.getByRole('button', { name: 'Button', exact: true }).click();

  const props = page.locator('.props');
  await expect(props).toBeVisible();
  await expect.poll(() => props.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true);
  await expect.poll(() =>
    page.locator('main').evaluate((el) => el.scrollHeight <= el.clientHeight),
  ).toBe(true);

  await props.evaluate((el) => { el.scrollTop = el.scrollHeight; });
  await expect.poll(() => props.evaluate((el) => el.scrollTop > 0)).toBe(true);
  await expect(page.locator('main')).toHaveJSProperty('scrollTop', 0);
});

test('group matrix tiles stay inside their cells and show the whole name and head', async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 900 });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();

  // Many heads in one row: the columns shrink to their minimum and the names do not fit on one line.
  await page.getByLabel('Manufacturer').selectOption('Generic');
  await page.getByLabel('Model').selectOption('Generic/RGBW Dimmer Par');
  await page.getByLabel('Count').fill('8');
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  await expect(page.getByLabel('Address')).toHaveValue('49');
  await page.getByLabel('Manufacturer').selectOption('Test');
  await page.getByLabel('Model').selectOption('Test/Pixel Bar 4');
  await page.getByLabel('Count').fill('1');
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  for (let n = 1; n <= 8; n++) await page.getByLabel(`Select RGBW Dimmer Par ${n}`, { exact: true }).check();
  await page.getByLabel('Select Pixel Bar 4', { exact: true }).check();
  await page.getByRole('button', { name: 'Create group' }).click();
  const dialog = page.getByRole('dialog').last();
  await dialog.getByRole('textbox').fill('Wide');
  await dialog.locator('footer button.primary').click();

  const matrix = page.getByRole('grid', { name: 'Group matrix' });
  await expect(matrix.locator('.tile')).toHaveCount(12);
  // Which head of a multi-head fixture a tile is, is written on the tile.
  await expect(page.getByLabel('Head Pixel Bar 4 #3')).toContainText('Head 3/4');

  const problems = await matrix.evaluate((grid) =>
    [...grid.querySelectorAll('.cell')].flatMap((cell) => {
      const tile = cell.querySelector('.tile');
      if (!tile) return [];
      const id = tile.getAttribute('aria-label');
      const c = cell.getBoundingClientRect();
      const t = tile.getBoundingClientRect();
      const out: string[] = [];
      if (t.left < c.left - 0.5 || t.right > c.right + 0.5) out.push(`${id}: outside its cell`);
      for (const el of tile.querySelectorAll<HTMLElement>('.name, .head')) {
        if (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1) {
          out.push(`${id}: "${el.textContent}" is cut`);
        }
      }
      return out;
    }),
  );
  expect(problems).toEqual([]);
  await matrix.locator('..').screenshot({ path: process.env.SHOT ?? 'test-results/group-matrix.png' });
});

test('group grid: Arrange places heads in patch order and a too-small grid is refused', async ({ page }) => {
  // The group "Wide" of the test above: 8 RGBW pars then the 4 heads of a pixel bar, in a 4×3 grid.
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await page.getByRole('treeitem', { name: 'Group Wide' }).click();
  const first = page.getByLabel('Head RGBW Dimmer Par 1');
  const last = page.getByLabel('Head Pixel Bar 4 #4');
  await expect(first).toContainText('1');

  // Out of order by hand.
  await first.dragTo(last);
  await expect(first).toContainText('12');
  await expect(last).toContainText('1');

  // 2×3 cells for 12 heads: refused with the reason, the grid stays as it was.
  const width = page.getByLabel('Grid width');
  await width.fill('2');
  await width.press('Tab');
  await expect(page.getByRole('alert')).toContainText('2×3');
  await expect(width).toHaveValue('4');
  await expect(page.getByRole('grid', { name: 'Group matrix' }).locator('.cell')).toHaveCount(12);

  // A bigger grid is taken, then Arrange restores the patch order row by row.
  await width.fill('6');
  await width.press('Tab');
  await expect(page.getByRole('alert')).toHaveCount(0);
  // Wait for the engine to send the 6×3 grid back: Arrange works on the group the UI holds,
  // and clicked before that it would arrange (and save) the old 4×3 grid.
  await expect(page.getByRole('grid', { name: 'Group matrix' }).locator('.cell')).toHaveCount(18);
  await page.getByRole('button', { name: 'Arrange', exact: true }).click();
  await expect(first).toContainText('1');
  await expect(page.getByLabel('Head RGBW Dimmer Par 7')).toContainText('7');
  await expect(page.getByLabel('Head Pixel Bar 4 #1')).toContainText('9');
  await expect(last).toContainText('12');
  // Saved by the engine: the same after a reload.
  await page.reload();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await page.getByRole('treeitem', { name: 'Group Wide' }).click();
  await expect(page.getByLabel('Grid width')).toHaveValue('6');
  await expect(page.getByLabel('Grid height')).toHaveValue('3');
  await expect(page.getByLabel('Head Pixel Bar 4 #4')).toContainText('12');
});

test('group grid: a side outside 1–64 is refused, not wrapped around', async ({ page }) => {
  // The group "Wide" of the tests above, now 6×3. The core takes the sides as u16:
  // 65540 would arrive as 4 and silently change the grid.
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await page.getByRole('treeitem', { name: 'Group Wide' }).click();
  const width = page.getByLabel('Grid width');
  const cells = page.getByRole('grid', { name: 'Group matrix' }).locator('.cell');
  for (const value of ['65540', '0', '']) {
    await width.fill(value);
    await width.press('Tab');
    await expect(page.getByRole('alert')).toContainText('1 to 64');
    await expect(width).toHaveValue('6');
    await expect(cells).toHaveCount(18);
  }
});

test('group editor: opening another group forgets the error and the picked head', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  for (const n of [1, 2]) await page.getByLabel(`Select RGBW Dimmer Par ${n}`, { exact: true }).check();
  await page.getByRole('button', { name: 'Create group' }).click();
  const dialog = page.getByRole('dialog').last();
  await dialog.getByRole('textbox').fill('Two');
  await dialog.locator('footer button.primary').click();
  await expect(page.getByRole('heading', { name: 'Group: Two' })).toBeVisible();

  await page.getByRole('treeitem', { name: 'Group Wide' }).click();
  await expect(page.getByRole('heading', { name: 'Group: Wide' })).toBeVisible();
  const width = page.getByLabel('Grid width');
  await width.fill('2');
  await width.press('Tab');
  await expect(page.getByRole('alert')).toBeVisible();
  await page.getByLabel('Head RGBW Dimmer Par 1').click();
  await expect(page.locator('.tile.picked')).toHaveCount(1);

  await page.getByRole('treeitem', { name: 'Group Two' }).click();
  await expect(page.getByRole('heading', { name: 'Group: Two' })).toBeVisible();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(page.locator('.tile.picked')).toHaveCount(0);
});

test('fixtures: the ticked ones are removed together after a confirmation', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  const remove = page.getByRole('button', { name: 'Remove selected' });
  await expect(remove).toBeDisabled();
  // Three new fixtures, in no group, so their rows exist once whatever the earlier tests left.
  await page.getByLabel('Manufacturer').selectOption('Generic');
  await page.getByLabel('Model').selectOption('Generic/RGBW Dimmer Par');
  await page.getByLabel('Count').fill('3');
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  const rows = page.locator('li:not(.ingroup):not(.ghead)');
  const mine = rows.filter({ has: page.getByLabel(/^Select RGBW Dimmer Par/) });
  await expect(mine.nth(2)).toBeVisible();
  const total = await mine.count();
  for (let i = total - 3; i < total; i++) await mine.nth(i).getByRole('checkbox').check();
  await expect(page.getByText('3 selected')).toBeVisible();
  await remove.click();
  const dialog = page.getByRole('dialog').last();
  await expect(dialog).toContainText('Remove 3 fixtures?');
  await dialog.locator('footer button.primary').click();
  await expect(mine).toHaveCount(total - 3);
  await expect(page.getByText('0 selected')).toBeVisible();
  // One undo step brings all three back.
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(mine).toHaveCount(total);
});

test('the screens stay on one line on a tablet, and Undo keeps its name', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  const nav = page.getByRole('navigation', { name: 'Screens' });
  const first = (await nav.getByRole('button', { name: 'Fixtures', exact: true }).boundingBox())!;
  const last = (await nav.getByRole('button', { name: 'Settings', exact: true }).boundingBox())!;
  expect(last.y).toBe(first.y);
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeVisible();
});

test('the keyboard focus shows on the screen already chosen', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  const nav = page.getByRole('navigation', { name: 'Screens' });
  await nav.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await expect(nav.locator('[aria-current=page]')).toHaveText('Fixtures');
  await page.keyboard.press('Tab');
  await page.keyboard.press('Shift+Tab');
  await expect(nav.locator('[aria-current=page]')).toHaveCSS('outline-style', 'solid');
});

test('the mode badge keeps its width when the show starts', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  const badge = page.locator('footer .badge.mode');
  const mode = page.getByLabel('Master controls').locator('button.mode');
  await expect(badge).toHaveText('Design');
  const before = (await badge.boundingBox())!.width;
  await mode.click();
  await expect(badge).toHaveText('Show');
  expect((await badge.boundingBox())!.width).toBe(before);
  await mode.click();
  await expect(badge).toHaveText('Design');
});
