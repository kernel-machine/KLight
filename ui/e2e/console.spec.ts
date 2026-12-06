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
