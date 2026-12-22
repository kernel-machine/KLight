import { expect, test, type Page } from '@playwright/test';

/**
 * Drives the engine over a second connection (the UI under test only watches):
 * places the last "RGB Par" on the stage if `place`, then sets its red channel.
 */
async function drive(page: Page, opts: { place: boolean; red: number }) {
  await page.evaluate(async ({ place, red }) => {
    const ws = new WebSocket(`ws://${location.host}/ws`);
    const show = await new Promise<{ fixtures: Array<{ id: number; name: string; universe: number; address: number }> }>((ok) => {
      ws.onmessage = (ev) => {
        const m = JSON.parse(ev.data as string);
        if (m.type === 'snapshot') ok(m.show);
      };
      ws.onopen = () => ws.send(JSON.stringify({ type: 'hello', name: 'e2e' }));
    });
    const f = show.fixtures.filter((x) => x.name.startsWith('RGB Par')).at(-1);
    if (!f) throw new Error('no RGB Par patched');
    const commands: unknown[] = [];
    if (place) commands.push({ type: 'place_fixtures', placements: [{ fixture: f.id, x_m: 4, y_m: 3, height_m: 5, rotation_deg: 0, mount: 'Hung', pitch_deg: 0, roll_deg: 0 }] });
    commands.push({ type: 'set_channel', universe: f.universe, address: f.address, value: red });
    let id = 1000;
    for (const command of commands) {
      const mine = id++;
      await new Promise<void>((ok) => {
        ws.onmessage = (ev) => {
          const m = JSON.parse(ev.data as string);
          if (m.id === mine) ok();
        };
        ws.send(JSON.stringify({ type: 'command', id: mine, command }));
      });
    }
    ws.close();
  }, opts);
}

test('the stage panel shows a placed par as the DMX makes it look', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();

  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await page.getByLabel('Manufacturer').selectOption('Generic');
  await page.getByLabel('Model').selectOption('Generic/RGB Par');
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  await expect(page.locator('.tree li', { hasText: 'RGB Par' }).last()).toBeVisible();

  // Opened before anything is placed, it says so.
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  await page.getByRole('tab', { name: '2D view' }).click();
  await expect(page.getByText('No fixture is placed on the stage yet.')).toBeVisible();

  await drive(page, { place: true, red: 255 });
  const lights = page.getByRole('list', { name: 'Fixtures on the stage' }).locator('li');
  await expect(lights).toHaveCount(1);
  await expect(lights.first()).toHaveAttribute('data-look', /^#ff0000$/i);

  // Back to black: the head is drawn off.
  await drive(page, { place: false, red: 0 });
  await expect(lights.first()).toHaveAttribute('data-look', 'off');
});

test('fixtures are placed with the tools, placed in one undo step', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();

  await page.getByRole('button', { name: 'Fixtures', exact: true }).click();
  await page.getByLabel('Manufacturer').selectOption('Generic');
  await page.getByLabel('Model').selectOption('Generic/Dimmer');
  await page.getByLabel('Count').fill('2');
  await page.getByRole('button', { name: 'Patch', exact: true }).click();
  await expect(page.locator('.tree li', { hasText: 'Dimmer 2' })).toBeVisible();

  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  await page.getByRole('tab', { name: '2D view' }).click();
  await page.getByRole('button', { name: /^Place all/ }).click();
  const lights = page.getByRole('list', { name: 'Fixtures on the stage' }).locator('li');
  // The RGB Par of the first test is still on the stage.
  await expect(lights).toHaveCount(3);
  await expect(page.getByRole('button', { name: /^Place all/ })).toHaveCount(0);

  // Placing all of them is one step: one undo takes both off again.
  await page.getByRole('button', { name: /Undo/ }).click();
  await expect(lights).toHaveCount(1);
  await expect(page.getByRole('button', { name: /^Place all/ })).toBeVisible();
});

test('the 3D view draws the placed fixtures and can be turned off', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  await page.getByRole('tab', { name: '3D view' }).click();
  // The scene is drawn by three.js on a canvas; the host reports what it drew.
  const canvas = page.getByLabel('Stage seen in 3D');
  await expect(canvas).toBeVisible();
  const host = page.locator('.stage3d .canvas');
  await expect(host).toHaveAttribute('data-heads', /^[1-9]/);
  // A budget with a wide margin: the CI draws with a software rasteriser.
  await expect.poll(async () => Number(await host.getAttribute('data-frame-ms')), { timeout: 10_000 }).toBeLessThan(60);

  // The switch turns the view off and releases the canvas.
  await page.getByLabel('3D view quality').selectOption('off');
  await expect(canvas).toHaveCount(0);
  await expect(page.getByText('The 3D view is off on this device.')).toBeVisible();
  await page.getByLabel('3D view quality').selectOption('high');
  await expect(page.getByLabel('Stage seen in 3D')).toBeVisible();
  expect(errors).toEqual([]);
});

test('a fixture dragged with the 3D gizmo stays where it is dropped', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  const mode = page.getByRole('button', { name: /^(SHOW|Design) mode$/ });
  if (/SHOW/.test((await mode.textContent()) ?? '')) await mode.click();
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  await page.getByRole('tab', { name: '3D view' }).click();
  const host = page.locator('.stage3d .canvas');
  await expect(host).toHaveAttribute('data-heads', /^[1-9]/);
  const at = async (name: string) => ((await host.getAttribute(name)) ?? '').split(',').map(Number) as [number, number];

  // Select the first head by clicking its body: the gizmo appears on it.
  await expect(host).toHaveAttribute('data-first-head', /,/);
  const [hx, hy] = await at('data-first-head');
  await page.mouse.click(hx, hy);
  await expect(host).toHaveAttribute('data-gizmo', /,/);
  await page.waitForTimeout(800);

  // Hover along the x arrow (to the right of the gizmo's center) until the gizmo picks it, then drag and drop.
  const [gx, gy] = await at('data-gizmo');
  const [start] = await at('data-first-head');
  let grip = 0;
  for (let dx = 15; dx < 160 && !grip; dx += 6) {
    await page.mouse.move(gx + dx, gy);
    await page.waitForTimeout(60);
    if ((await host.getAttribute('data-gizmo-axis')) === 'X') grip = dx;
  }
  expect(grip).toBeGreaterThan(0);
  await page.mouse.down();
  await page.mouse.move(gx + grip + 80, gy, { steps: 8 });
  // Another client changes the show in the middle of the drag: the gizmo stays under the hand.
  await page.waitForTimeout(300);
  const held = (await at('data-gizmo'))[0];
  await page.evaluate(async () => {
    const ws = new WebSocket(`ws://${location.host}/ws`);
    await new Promise<void>((ok) => {
      ws.onopen = () => {
        ws.send(JSON.stringify({ type: 'hello', name: 'other' }));
        ok();
      };
    });
    await new Promise((r) => setTimeout(r, 200));
    ws.send(JSON.stringify({ type: 'command', id: 7000, command: { type: 'set_stage_size', width_m: 13, depth_m: 8 } }));
    await new Promise((r) => setTimeout(r, 400));
    ws.close();
  });
  expect((await at('data-gizmo'))[0]).toBeCloseTo(held, 0);
  // From the drop on, the gizmo never goes back to where they were (no flicker).
  const watch = page.evaluate(
    ({ from }) =>
      new Promise<boolean>((done) => {
        const el = document.querySelector('.stage3d .canvas') as HTMLElement;
        const x = (name: string) => Number((el.getAttribute(name) ?? '').split(',')[0]);
        let back = false;
        const end = performance.now() + 1500;
        const tick = () => {
          if (Math.abs(x('data-gizmo') - from) < 8) back = true;
          if (performance.now() < end) requestAnimationFrame(tick);
          else done(back);
        };
        requestAnimationFrame(tick);
      }),
    { from: gx },
  );
  await page.mouse.up();
  expect(await watch).toBe(false);
  // The gizmo follows the fixture to where it was dropped, not back to where it started.
  await expect.poll(async () => Math.abs((await at('data-gizmo'))[0] - (await at('data-first-head'))[0])).toBeLessThan(15);
  // The engine confirms the new place and the head stays there.
  await expect.poll(async () => (await at('data-first-head'))[0]).toBeGreaterThan(start + 30);
  const [dropped] = await at('data-first-head');
  await page.waitForTimeout(1500);
  expect((await at('data-first-head'))[0]).toBeCloseTo(dropped, 0);
  // One undo step takes it back.
  await page.getByRole('button', { name: /Undo/ }).click();
  await expect.poll(async () => (await at('data-first-head'))[0]).toBeCloseTo(start, 0);
});

test('a click on a body, or just next to it, selects it and does not move the picture', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  const mode = page.getByRole('button', { name: /^(SHOW|Design) mode$/ });
  if (/SHOW/.test((await mode.textContent()) ?? '')) await mode.click();
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  await page.getByRole('tab', { name: '3D view' }).click();
  const host = page.locator('.stage3d .canvas');
  await expect(host).toHaveAttribute('data-first-head', /,/);
  const before = await host.getAttribute('data-first-head');
  const size = await host.boundingBox();
  const [hx, hy] = (before ?? '').split(',').map(Number) as [number, number];
  const name = host.locator('.selection');

  // Twice on the same spot: the second click still finds the fixture there.
  for (let i = 0; i < 2; i++) {
    await page.mouse.click(hx, hy);
    await expect(host).toHaveAttribute('data-gizmo', /,/);
    await page.waitForTimeout(300);
    expect(await host.boundingBox()).toEqual(size);
    expect(await host.getAttribute('data-first-head')).toBe(before);
    await expect(name).toContainText('RGB Par');
  }
  // A handle pressed and released without a drag keeps the selection.
  const [gx, gy] = ((await host.getAttribute('data-gizmo')) ?? '').split(',').map(Number) as [number, number];
  let grip = 0;
  for (let dx = 15; dx < 160; dx += 6) {
    await page.mouse.move(gx + dx, gy);
    await page.waitForTimeout(60);
    // The far end of the arrow: well off the body.
    if ((await host.getAttribute('data-gizmo-axis')) === 'X') grip = dx;
  }
  expect(grip).toBeGreaterThan(0);
  await page.mouse.click(gx + grip, gy);
  await page.waitForTimeout(200);
  await expect(name).toContainText('RGB Par');
  // Far from everything: nothing is selected. Then a click just off the body selects it.
  await page.mouse.click(size!.x + size!.width - 10, size!.y + size!.height - 10);
  await expect(name).toHaveText('');
  await page.mouse.click(hx - 14, hy);
  await expect(name).toContainText('RGB Par');
});

test('the 3D camera is where it was left when the view is opened again', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  await page.getByRole('tab', { name: '3D view' }).click();
  const host = page.locator('.stage3d .canvas');
  await expect(host).toHaveAttribute('data-first-head', /,/);
  await page.getByRole('button', { name: 'Top', exact: true }).click();
  await page.waitForTimeout(500);
  const where = async () => {
    const at = (await host.getAttribute('data-first-head')) ?? '';
    return at.split(',').map((v) => Math.round(Number(v)));
  };
  const top = await where();
  // Away to the 2D view and back: still seen from above, not at FOH.
  await page.getByRole('tab', { name: '2D view' }).click();
  await page.getByRole('tab', { name: '3D view' }).click();
  await expect(host).toHaveAttribute('data-first-head', /,/);
  await page.waitForTimeout(500);
  expect(await where()).toEqual(top);
});

test('the monitor window shows only the monitor, and in a browser it has no desktop controls', async ({ page }) => {
  await page.goto('/monitor');
  await expect(page.getByRole('tab', { name: 'DMX monitor' })).toBeVisible();
  await page.getByRole('tab', { name: '2D view' }).click();
  await expect(page.getByRole('tab', { name: '2D view' })).toHaveAttribute('aria-selected', 'true');
  // No screens, no status bar, and nothing that only the desktop app can do.
  await expect(page.getByRole('button', { name: 'Fixtures', exact: true })).toHaveCount(0);
  await expect(page.getByLabel('Always on top')).toHaveCount(0);
});

test('a small monitor window shows the view alone, with its controls only under the pointer', async ({ page }) => {
  // A preview corner beside another app.
  await page.setViewportSize({ width: 490, height: 390 });
  await page.goto('/monitor');
  await page.mouse.move(245, 300);
  const tab = page.getByRole('tab', { name: 'DMX monitor' });
  await expect(tab).toBeAttached();
  // The DMX cells fill the window; the universe and the filter come over them
  // under the pointer, so neither is stuck at what it was.
  const dmxBar = page.locator('.bar-top').filter({ has: page.getByLabel('Monitor universe') });
  await page.mouse.move(-1, -1);
  await expect(dmxBar).toHaveCSS('opacity', '0');
  await page.mouse.move(245, 300);
  await expect(dmxBar).toHaveCSS('opacity', '1');
  await page.getByLabel('Patched only').check();
  await page.getByLabel('Patched only').uncheck();
  // The header is there, over the view, only while the pointer is on the window.
  const head = page.locator('.head').filter({ has: tab });
  await page.mouse.move(-1, -1);
  await expect(head).toHaveCSS('opacity', '0');
  await page.mouse.move(245, 200);
  await expect(head).toHaveCSS('opacity', '1');
  await page.getByRole('tab', { name: '3D view' }).click();
  await expect(page.getByLabel('3D view quality')).toBeHidden();
  await expect(page.getByLabel('Stage layout tools')).toHaveCount(0);
  await page.screenshot({ path: test.info().outputPath('small-3d-hover.png') });
  await page.mouse.move(-1, -1);
  await page.waitForTimeout(300);
  await expect(head).toHaveCSS('opacity', '0');
  await page.screenshot({ path: test.info().outputPath('small-3d.png') });

  // Made larger again, every control is back.
  await page.setViewportSize({ width: 900, height: 700 });
  await expect(page.getByLabel('3D view quality')).toBeVisible();
  await expect(page.getByLabel('Stage layout tools')).toBeVisible();
});

test('a small monitor window only shows the 3D stage: a click selects, moves or points nothing', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  // Design mode, where a large window would select the head and show the gizmo.
  const mode = page.getByRole('button', { name: /^(SHOW|Design) mode$/ });
  if (/SHOW/.test((await mode.textContent()) ?? '')) await mode.click();
  // The RGB Par of the first test is still on the stage.
  await page.setViewportSize({ width: 490, height: 390 });
  await page.goto('/monitor');
  await page.mouse.move(245, 200); // the tabs come over the view
  await page.getByRole('tab', { name: '3D view' }).click();
  const host = page.locator('.stage3d .canvas');
  await expect(host).toHaveAttribute('data-first-head', /,/);
  const [hx, hy] = ((await host.getAttribute('data-first-head')) ?? '').split(',').map(Number) as [number, number];
  await page.mouse.click(hx, hy);
  await page.waitForTimeout(500);
  await expect(host).not.toHaveAttribute('data-gizmo', /,/);
  await expect(page.locator('.stage3d .selection span')).toHaveCount(0);
});

test.describe('on a touch screen', () => {
  test.use({ hasTouch: true, isMobile: true });

  test('a small monitor window keeps its tabs and the DMX universe in reach', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 700 });
    await page.goto('/monitor');
    const tab = page.getByRole('tab', { name: '2D view' });
    await expect(page.locator('.head').filter({ has: tab })).toHaveCSS('opacity', '1');
    await expect(page.locator('.bar-top').filter({ has: page.getByLabel('Monitor universe') })).toHaveCSS('opacity', '1');
    await tab.tap();
    await expect(tab).toHaveAttribute('aria-selected', 'true');
  });
});

test('in the desktop app the Monitor button opens a window, which can be kept on top', async ({ page }) => {
  // Stands in for the shell: records what the page asks of it. The steps of
  // the start, for the startup log, are kept apart.
  await page.addInitScript(() => {
    const calls: Array<[string, unknown]> = [];
    const marks: string[] = [];
    (window as unknown as Record<string, unknown>).__calls = calls;
    (window as unknown as Record<string, unknown>).__marks = marks;
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (command: string, args?: unknown) => {
        if (command === 'startup_mark') marks.push((args as { stage: string }).stage);
        else calls.push([command, args]);
      },
    };
  });
  const calls = () => page.evaluate(() => (window as unknown as { __calls: Array<[string, unknown]> }).__calls);
  const marks = () => page.evaluate(() => (window as unknown as { __marks: string[] }).__marks);

  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  // Every step of the start reaches the startup log; the two frame marks race each other.
  await expect
    .poll(async () => [...(await marks())].sort())
    .toEqual(['core ready', 'engine welcome', 'first frame', 'first frame with the show', 'mounted', 'script running', 'show received']);
  // At start the page asks once for a show file the app was launched with.
  await expect.poll(async () => (await calls()).map((c) => c[0])).toEqual(['take_pending_show']);
  await page.getByRole('button', { name: 'Monitor', exact: true }).click();
  expect((await calls()).map((c) => c[0])).toEqual(['take_pending_show', 'open_monitor_window']);
  // The window is the shell's: no floating panel in this page.
  await expect(page.getByRole('tab', { name: 'DMX monitor' })).toHaveCount(0);

  // The window itself: the choice is sent, and remembered.
  await page.goto('/monitor');
  const top = page.getByLabel('Always on top');
  await top.check();
  await expect.poll(async () => (await calls()).at(-1)).toEqual(['set_monitor_always_on_top', { on: true }]);
  await page.reload();
  await expect(page.getByLabel('Always on top')).toBeChecked();
  await expect.poll(async () => (await calls()).at(-1)).toEqual(['set_monitor_always_on_top', { on: true }]);
  await page.getByLabel('Always on top').uncheck();
  await expect.poll(async () => (await calls()).at(-1)).toEqual(['set_monitor_always_on_top', { on: false }]);
});

test('a show file the desktop app was launched with opens the Show window on it, which stays open if it cannot be read', async ({ page }) => {
  await page.addInitScript(() => {
    let pending: string | null = '/nowhere/gig.klight';
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (command: string) => {
        if (command !== 'take_pending_show') return null;
        const path = pending;
        pending = null;
        return path;
      },
    };
  });
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await expect(page.getByLabel('Open show by full path')).toHaveValue('/nowhere/gig.klight');
});

test('when the system refuses "always on top", the switch goes back off and is not remembered', async ({ page }) => {
  await page.addInitScript(() => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: async (command: string) => {
        if (command === 'set_monitor_always_on_top') throw new Error('not supported');
      },
    };
  });
  await page.goto('/monitor');
  // click, not check: the box is unchecked again at once, which is the point.
  await page.getByLabel('Always on top').click();
  await expect(page.getByText('not available')).toBeVisible();
  await expect(page.getByLabel('Always on top')).not.toBeChecked();
  await page.reload();
  await expect(page.getByLabel('Always on top')).not.toBeChecked();
  await expect(page.getByText('not available')).toHaveCount(0);
});
