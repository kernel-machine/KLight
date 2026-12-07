// Helpers of the documentation screenshots: a steady page, annotations drawn
// over the real app (arrows, numbered badges, rings, a spotlight) and the
// shot itself. Nothing here ships with the app: the overlay is plain DOM
// added by the test and removed after the shot.
import type { Locator, Page } from '@playwright/test';

/** Where the generated images go, from `ui/`. */
const IMAGES = '../docs/images/shots';

export type Note = {
  /** The element pointed at. */
  target: Locator;
  /** A numbered badge on its left, matched by step N in the text. */
  badge?: number;
  /** Where the badge sits when the left would cover a neighbour. */
  at?: 'left' | 'top' | 'bottom';
  /** A ring around it. */
  ring?: boolean;
  /** An arrow pointing at it, with this label at its tail. */
  arrow?: string;
  /** Where the label of the arrow sits; by default the side with most room. */
  from?: 'left' | 'right' | 'above' | 'below';
};

type Box = { x: number; y: number; width: number; height: number };

/**
 * Makes the page look the same on every run: no notices, no tap beat, no
 * blinking caret, and fixed text on badges whose value changes on its own.
 */
export async function steady(page: Page) {
  await page.addStyleTag({
    content: `
      .notices { display: none !important; }
      .tap.beat, .tap.beat.down { background: var(--panel-2) !important; border-color: var(--border) !important; color: inherit !important; }
      * { caret-color: transparent !important; }
    `,
  });
  await page.evaluate(() => {
    for (const el of document.querySelectorAll('footer .badge, .statusbar .badge')) {
      if (/^Jitter p99/.test(el.textContent ?? '')) el.textContent = 'Jitter p99 0.1 ms';
    }
    (document.activeElement as HTMLElement | null)?.blur();
  });
}

/** Draws the notes over the page, until `clear` (or the next `annotate`). */
export async function annotate(page: Page, notes: Note[], options: { spotlight?: boolean } = {}) {
  const items: Array<Omit<Note, 'target'> & { box: Box }> = [];
  for (const { target, ...rest } of notes) {
    await target.scrollIntoViewIfNeeded();
    const box = await target.boundingBox();
    if (!box) throw new Error(`annotate: ${target} is not visible`);
    items.push({ ...rest, box });
  }
  await page.evaluate(
    ({ items, spotlight }) => {
      document.getElementById('docs-annotations')?.remove();
      const ns = 'http://www.w3.org/2000/svg';
      const W = window.innerWidth;
      const H = window.innerHeight;
      const COLOR = '#ffb000';
      const INK = '#111';
      const PAD = 6;
      const svg = document.createElementNS(ns, 'svg');
      svg.id = 'docs-annotations';
      svg.setAttribute('width', String(W));
      svg.setAttribute('height', String(H));
      svg.setAttribute('style', 'position:fixed;inset:0;z-index:2147483647;pointer-events:none;font-family:system-ui,sans-serif');
      // In the page from the start: labels are measured to size their box.
      document.body.appendChild(svg);
      const el = (name: string, attrs: Record<string, string | number>, parent: Element = svg) => {
        const e = document.createElementNS(ns, name);
        for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
        parent.appendChild(e);
        return e;
      };
      const defs = el('defs', {});
      const marker = el('marker', { id: 'docs-head', viewBox: '0 0 10 10', refX: 8, refY: 5, markerWidth: 5, markerHeight: 5, orient: 'auto-start-reverse' }, defs);
      el('path', { d: 'M0,0 L10,5 L0,10 z', fill: COLOR }, marker);

      if (spotlight) {
        const mask = el('mask', { id: 'docs-spot' }, defs);
        el('rect', { x: 0, y: 0, width: W, height: H, fill: 'white' }, mask);
        for (const { box } of items) {
          el('rect', { x: box.x - PAD, y: box.y - PAD, width: box.width + 2 * PAD, height: box.height + 2 * PAD, rx: 8, fill: 'black' }, mask);
        }
        el('rect', { x: 0, y: 0, width: W, height: H, fill: '#000', opacity: 0.55, mask: 'url(#docs-spot)' });
      }

      for (const { box, badge, at, ring, arrow, from } of items) {
        if (ring) {
          el('rect', { x: box.x - PAD, y: box.y - PAD, width: box.width + 2 * PAD, height: box.height + 2 * PAD, rx: 8, fill: 'none', stroke: INK, 'stroke-width': 6, opacity: 0.6 });
          el('rect', { x: box.x - PAD, y: box.y - PAD, width: box.width + 2 * PAD, height: box.height + 2 * PAD, rx: 8, fill: 'none', stroke: COLOR, 'stroke-width': 3 });
        }
        if (arrow) {
          const cx = box.x + box.width / 2;
          const cy = box.y + box.height / 2;
          const room = { left: box.x, right: W - box.x - box.width, above: box.y, below: H - box.y - box.height };
          const side = from ?? (Object.entries(room).sort((a, b) => b[1] - a[1])[0]?.[0] as keyof typeof room);
          const GAP = 90;
          // The tip stops just outside the element (and its ring).
          const tip = {
            left: [box.x - PAD - 4, cy], right: [box.x + box.width + PAD + 4, cy],
            above: [cx, box.y - PAD - 4], below: [cx, box.y + box.height + PAD + 4],
          }[side] as [number, number];
          const tail = {
            left: [tip[0] - GAP, tip[1]], right: [tip[0] + GAP, tip[1]],
            above: [tip[0], tip[1] - GAP], below: [tip[0], tip[1] + GAP],
          }[side] as [number, number];
          for (const [stroke, width] of [[INK, 7], [COLOR, 4]] as const) {
            el('line', { x1: tail[0], y1: tail[1], x2: tip[0], y2: tip[1], stroke, 'stroke-width': width, 'stroke-linecap': 'round', 'marker-end': stroke === COLOR ? 'url(#docs-head)' : '' });
          }
          const label = el('g', {});
          const text = el('text', { 'font-size': 17, 'font-weight': 600, fill: INK, 'dominant-baseline': 'middle' }, label);
          text.textContent = arrow;
          const t = (text as SVGTextElement).getBBox();
          const w = t.width + 24;
          const h = 34;
          let lx = { left: tail[0] - w, right: tail[0], above: tail[0] - w / 2, below: tail[0] - w / 2 }[side];
          let ly = { left: tail[1] - h / 2, right: tail[1] - h / 2, above: tail[1] - h, below: tail[1] }[side];
          lx = Math.max(4, Math.min(W - w - 4, lx));
          ly = Math.max(4, Math.min(H - h - 4, ly));
          const bg = el('rect', { x: lx, y: ly, width: w, height: h, rx: 8, fill: COLOR, stroke: INK, 'stroke-width': 1.5 });
          label.insertBefore(bg, text);
          text.setAttribute('x', String(lx + 12));
          text.setAttribute('y', String(ly + h / 2 + 1));
        }
        if (badge !== undefined) {
          // On the left of the element, mid-height; on its corner if there is no room.
          const R = 15;
          const left = box.x - PAD - R - 2;
          let bx = left >= R + 2 ? left : Math.max(R + 2, box.x - PAD);
          let by = left >= R + 2 ? box.y + box.height / 2 : Math.max(R + 2, box.y - PAD);
          if (at === 'top') {
            bx = box.x + box.width / 2;
            by = Math.max(R + 2, box.y - PAD - R - 2);
          } else if (at === 'bottom') {
            bx = box.x + box.width / 2;
            by = Math.min(H - R - 2, box.y + box.height + PAD + R + 2);
          }
          el('circle', { cx: bx, cy: by, r: R, fill: COLOR, stroke: INK, 'stroke-width': 2 });
          const n = el('text', { x: bx, y: by + 1, 'font-size': 17, 'font-weight': 700, fill: INK, 'text-anchor': 'middle', 'dominant-baseline': 'middle' });
          n.textContent = String(badge);
        }
      }
    },
    { items, spotlight: options.spotlight ?? false },
  );
}

/** Removes the annotations. */
export async function clear(page: Page) {
  await page.evaluate(() => document.getElementById('docs-annotations')?.remove());
}

/**
 * Saves `docs/images/shots/<name>.png`: the whole window, or only the area
 * around `region` (one element or several), with some margin so the
 * annotations near its edge are kept.
 */
export async function shoot(page: Page, name: string, region?: Locator | Locator[], margin = 48) {
  await steady(page);
  let clip: Box | undefined;
  if (region) {
    const boxes: Box[] = [];
    for (const r of Array.isArray(region) ? region : [region]) {
      const b = await r.boundingBox();
      if (!b) throw new Error(`shoot: ${r} is not visible`);
      boxes.push(b);
    }
    const left = Math.min(...boxes.map((b) => b.x));
    const top = Math.min(...boxes.map((b) => b.y));
    const box = {
      x: left,
      y: top,
      width: Math.max(...boxes.map((b) => b.x + b.width)) - left,
      height: Math.max(...boxes.map((b) => b.y + b.height)) - top,
    };
    const vp = page.viewportSize() ?? { width: 1440, height: 900 };
    const x = Math.max(0, box.x - margin);
    const y = Math.max(0, box.y - margin);
    clip = {
      x,
      y,
      width: Math.min(vp.width, box.x + box.width + margin) - x,
      height: Math.min(vp.height, box.y + box.height + margin) - y,
    };
  }
  await page.screenshot({ path: `${IMAGES}/${name}.png`, clip, animations: 'disabled' });
  await clear(page);
}
