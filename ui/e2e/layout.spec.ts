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
