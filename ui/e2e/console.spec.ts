import { expect, test, type Page } from '@playwright/test';

// The virtual console played from the screen: a flash button must let go of
// its function however the press ends. Before the fix a press released with
// the mouse outside the button (or cancelled by the browser) never sent the
// release, and the flash stayed on stage.

/** Sends commands to the engine over its WebSocket, one after the other. */
async function send(baseURL: string, commands: object[]) {
  const ws = new WebSocket(`${baseURL.replace(/^http/, 'ws')}/ws`);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = reject;
  });
  const answers = new Map<number, (m: { type: string }) => void>();
  ws.onmessage = (ev) => {
    const m = JSON.parse(String(ev.data));
    if ((m.type === 'ack' || m.type === 'error') && answers.has(m.id)) answers.get(m.id)!(m);
  };
  ws.send(JSON.stringify({ type: 'hello', name: 'e2e', token: null }));
  let id = 0;
  for (const command of commands) {
    id += 1;
    const n = id;
    const answer = await new Promise<{ type: string }>((resolve) => {
      answers.set(n, resolve);
      ws.send(JSON.stringify({ type: 'command', id: n, command }));
    });
    if (answer.type !== 'ack') throw new Error(`${JSON.stringify(command)}: ${JSON.stringify(answer)}`);
  }
  ws.close();
}

async function active(page: Page): Promise<number[]> {
  const r = await (await page.request.get('/api/runtime')).json();
  return r.state.active.map((a: { id: number }) => a.id);
}

test('a flash released with the mouse outside the button lets go of its function', async ({ page, baseURL }) => {
  await send(baseURL!, [
    {
      type: 'set_function',
      function: {
        id: 1,
        name: 'Flash me',
        folder: null,
        kind: {
          type: 'scene',
          members: [],
          new_members_follow: false,
          values: [],
          timing: { delay: { ms: 0 }, fade_in: { ms: 0 }, fade_out: { ms: 0 } },
        },
      },
    },
    {
      type: 'add_widgets',
      parent: null,
      page: 0,
      x: 40,
      y: 40,
      widgets: [
        {
          id: 0,
          kind: { type: 'button', action: 'Flash' },
          props: { x: 0, y: 0, width: 120, height: 80, label: 'Flash me', color: null, page: 0 },
          function: 1,
          children: [],
        },
      ],
    },
    { type: 'set_mode', mode: 'Show', pin: null },
  ]);
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Virtual Console', exact: true }).click();
  const button = page.locator('[data-widget-id]', { hasText: 'Flash me' });
  const box = (await button.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await expect.poll(() => active(page)).toEqual([1]);
  // Slides off the button, and lets go there.
  await page.mouse.move(box.x + box.width + 200, box.y + box.height + 200, { steps: 5 });
  await page.mouse.up();
  await expect.poll(() => active(page)).toEqual([]);
});

// An animation widget with two movements as patterns: the buttons play one at
// a time, and dragging the drawing moves the shape of the selected one (the
// frame is written to both patterns).
test('an animation widget switches movements and moves the drawing live', async ({ page, baseURL }) => {
  const movement = (id: number, name: string, shape: string) => ({
    type: 'set_function',
    function: {
      id,
      name,
      folder: null,
      kind: {
        type: 'movement_effect',
        group: 1,
        shape: { type: shape },
        center_pan: 0,
        center_tilt: 0,
        width: 60,
        height: 30,
        period: { ms: 4000 },
        phase_spread: 0,
        direction: 'Forward',
        rotation: 0,
        mirror: 'none',
        run_mode: 'Loop',
        relative: false,
        area: null,
        fade_in: { ms: 0 },
        fade_out: { ms: 0 },
      },
    },
  });
  await send(baseURL!, [
    { type: 'set_mode', mode: 'Design', pin: null },
    { type: 'set_group', group: { id: 1, name: 'Heads', members: [], grid_width: 1, grid_height: 1 } },
    movement(21, 'Eight', 'eight'),
    movement(22, 'Round', 'circle'),
    {
      type: 'add_widgets',
      parent: null,
      page: 0,
      x: 20,
      y: 20,
      widgets: [
        {
          id: 0,
          kind: { type: 'animation' },
          props: { x: 0, y: 0, width: 360, height: 360, label: 'Move', color: null, page: 0, patterns: [22] },
          function: 21,
          children: [],
        },
      ],
    },
    { type: 'set_mode', mode: 'Show', pin: null },
  ]);
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  await page.getByRole('button', { name: 'Virtual Console', exact: true }).click();
  const widget = page.locator('[data-widget-id]', { hasText: 'Move' });
  await widget.getByRole('button', { name: 'Eight', exact: true }).click();
  await expect.poll(() => active(page)).toEqual([21]);
  await widget.getByRole('button', { name: 'Round', exact: true }).click();
  await expect.poll(() => active(page)).toEqual([22]);

  // Drag the center of the drawing: both patterns get the new center.
  const center = widget.getByRole('button', { name: /^Center:/ });
  const box = (await center.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2 + 40, box.y + box.height / 2 - 20, { steps: 6 });
  await page.mouse.up();
  await expect
    .poll(async () => {
      const r = await (await page.request.get('/api/runtime')).json();
      return r.state.effect_overrides.map((o: { function: number; center_pan: number | null }) => [o.function, o.center_pan !== null && o.center_pan !== 0]).sort();
    })
    .toEqual([[21, true], [22, true]]);
});
