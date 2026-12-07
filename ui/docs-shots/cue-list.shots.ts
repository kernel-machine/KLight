// Shots of docs/how-to/programming/cue-lists.md.
import { expect, test } from '@playwright/test';
import { annotate, shoot } from './annotate';

test('cue lists', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Engine: connected')).toBeVisible();
  // Something in the Simple Desk, as when a cue is about to be recorded.
  await page.getByRole('button', { name: 'Simple Desk' }).click();
  await page.getByRole('button', { name: 'Front pars', exact: true }).click();
  await page.getByTitle('#00ffff', { exact: true }).click();
  await page.getByRole('button', { name: 'FX', exact: true }).click();

  // Where a cue list is made.
  const newList = page.getByRole('button', { name: 'New cue list', exact: true });
  await annotate(page, [{ target: newList, ring: true, arrow: 'New cue list', from: 'below' }]);
  await shoot(page, 'cue-list-new', [
    page.getByRole('heading', { name: 'Functions' }),
    page.getByRole('treeitem', { name: /^Act 1/ }),
    page.getByText('Create palettes from the Simple Desk.'),
  ]);

  // The editor of a cue list: transport, what plays, recording, the cues.
  await page.getByRole('treeitem', { name: /^Act 1/ }).click();
  const transport = page.getByRole('group', { name: 'Transport' });
  const status = page.getByRole('region', { name: 'Status' });
  const cueSection = page.getByRole('region', { name: 'Cues' });
  const cue = (n: number) => cueSection.getByRole('listitem', { name: `Cue ${n}`, exact: true });
  const record = page.getByRole('button', { name: /^Record cue/ });
  await expect(cue(3)).toBeVisible();
  const editor = [page.getByLabel('Cue list name'), transport, status, cueSection];
  await annotate(page, [
    { target: transport, badge: 1, ring: true },
    { target: status, badge: 2, ring: true },
    { target: record, badge: 3, ring: true },
    { target: cue(1), badge: 4, ring: true },
  ]);
  await shoot(page, 'cue-list-editor', editor);

  // Recording: the button, once the Simple Desk has set something.
  await annotate(page, [{ target: record, arrow: 'Records the Simple Desk as a new cue', from: 'left' }], { spotlight: true });
  await shoot(page, 'cue-list-record', editor);

  // One cue's row: everything is edited in place.
  await annotate(page, [
    { target: cue(1).getByLabel('Number'), badge: 1 },
    { target: cue(1).getByLabel('Name'), badge: 2 },
    { target: cue(1).getByLabel('Follow'), badge: 3 },
    { target: cue(1).getByLabel('Move in black'), badge: 4 },
  ]);
  await shoot(page, 'cue-list-row', cue(1), 32);

  // Running: GO starts the first cue; the header shows it and the next one.
  await transport.getByRole('button', { name: 'GO' }).click();
  await expect(page.locator('[data-current]')).toContainText('Preshow');
  // Once its fade is over, so the shot is the same every time.
  await expect(status.locator('.bar i')).toHaveAttribute('style', /width:\s*100%/, { timeout: 5000 });
  await annotate(page, [
    { target: transport.getByRole('button', { name: 'GO' }), badge: 1, ring: true },
    { target: status.locator('.now'), badge: 2, ring: true },
    { target: status.locator('.next'), badge: 3, ring: true },
  ]);
  await shoot(page, 'cue-list-running', editor);
  await page.getByRole('button', { name: 'Stop all' }).click();
});
