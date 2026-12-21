<script lang="ts">
  // The stage seen from above (SPEC §7.8): every placed head drawn as the DMX
  // frames make it look. All the numbers come from the core (StageDecoder);
  // this file only paints them and turns a drag into one command. Editing
  // is for Design mode with full permission.
  import { onDestroy } from 'svelte';
  import { app, client, pref, run, setPref } from '../../lib/app.svelte';
  import { colorToHex, StageDecoder, type StageHeadInfo } from '../../lib/core';
  import { beamEnd, fitPlan, hitHead, readLook, strobeOn, toCanvas, toPlan, type HeadLook, type Viewport } from '../../lib/stage';
  import { moveCommand, snapDelta } from '../../lib/stageLayout';
  import StageTools from './StageTools.svelte';

  let heads = $state<StageHeadInfo[]>([]);
  let universes = $state<number[]>([]);
  let decoder: StageDecoder | null = null;
  let summary = $state<Array<{ key: string; name: string; look: string; hex: string; intensity: number }>>([]);
  let canvas: HTMLCanvasElement | undefined = $state();
  let box: HTMLDivElement | undefined = $state();

  const show = $derived(app.s.show);
  const plan = $derived({ w: show?.stage.width_m ?? 12, d: show?.stage.depth_m ?? 8 });
  const editable = $derived(app.s.permission === 'full' && app.s.runtime?.state.mode === 'Design');
  let selected = $state<ReadonlySet<number>>(new Set());
  let snap = $state(pref<number>('stage.snap', 0.5));
  $effect(() => setPref('stage.snap', snap));
  // A drag in progress, in metres from where it started (drawn, not yet sent).
  let drag: { id: number; x: number; y: number; px: number; py: number; dx: number; dy: number; moved: boolean } | null = null;
  let viewport: Viewport = { scale: 1, ox: 0, oy: 0 };
  const placedCount = $derived(show?.stage.fixtures.length ?? 0);

  // A new decoder whenever the show changes (the client keeps unchanged
  // objects identical, so this only runs on real edits).
  $effect(() => {
    const s = app.s.show;
    if (!s) return;
    const d = new StageDecoder(s);
    decoder?.free();
    decoder = d;
    stale = true;
    // The new decoder starts dark: hand it the frames already received, or the
    // panel blinks until the next frame arrives.
    for (const [u, data] of seen) if (d.universes().includes(u)) d.setFrame(u, Uint8Array.from(data));
    heads = d.heads();
    // Keep the same array when the universes did not change, so the
    // subscription is not dropped and renewed at every edit.
    const next = d.universes();
    if (next.length !== universes.length || next.some((u, i) => u !== universes[i])) universes = next;
  });
  $effect(() => (universes.length ? client.watchDmx(universes) : undefined));

  const SIZE = 0.5; // metres: the drawn size of a glyph
  // Drawing choices of this view, not physics: the core gives the beam in
  // space and its top view (direction, how much is seen, pool on the floor).
  const BEAM_LENGTH_M = 8; // a level beam that lights no floor is drawn this long
  const MIN_POOL_PX = 4; // a pool smaller than this is drawn this big
  const FULL_POOL_M = 2; // a longer pool is drawn fainter: the same light, spread
  let raf = 0;
  let lastSummary = 0;
  const seen = new Map<number, number[]>();
  // Decoding and reading the styles are redone only when their input changes.
  let looks: Array<HeadLook | null> = [];
  let stale = true;
  let colors: { fg: string; muted: string; border: string } | null = null;
  const themeWatch = new MutationObserver(() => (colors = null));
  themeWatch.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
  const hexOf = (l: HeadLook) => colorToHex({ r: l.r * l.intensity, g: l.g * l.intensity, b: l.b * l.intensity });

  /** Where cell `i` of a multi-head fixture is: its row laid flat on the plan (by the core). */
  function cellPos(h: StageHeadInfo): [number, number] {
    const mx = drag && selected.has(h.fixture) ? drag.dx : 0;
    const my = drag && selected.has(h.fixture) ? drag.dy : 0;
    const [ox, oy] = h.cell_offset_m;
    return [h.x_m + mx + ox, h.y_m + my + oy];
  }

  const point = (e: PointerEvent): [number, number] => {
    const r = canvas?.getBoundingClientRect();
    return [e.clientX - (r?.left ?? 0), e.clientY - (r?.top ?? 0)];
  };
  function down(e: PointerEvent) {
    const [px, py] = point(e);
    const i = hitHead(viewport, heads.map((h) => { const [x_m, y_m] = cellPos(h); return { x_m, y_m }; }), px, py);
    const hd = heads[i];
    if (!hd) {
      if (!e.shiftKey) selected = new Set();
      return;
    }
    const next = new Set(e.shiftKey ? selected : []);
    if (e.shiftKey && next.has(hd.fixture)) next.delete(hd.fixture);
    else next.add(hd.fixture);
    if (!selected.has(hd.fixture) || e.shiftKey) selected = next;
    if (editable && next.has(hd.fixture)) {
      drag = { id: hd.fixture, x: hd.x_m, y: hd.y_m, px, py, dx: 0, dy: 0, moved: false };
      canvas?.setPointerCapture(e.pointerId);
    }
  }
  function move(e: PointerEvent) {
    if (!drag) return;
    const [px, py] = point(e);
    if (!drag.moved && Math.hypot(px - drag.px, py - drag.py) < 4) return;
    const [ax, ay] = toPlan(viewport, drag.px, drag.py);
    const [bx, by] = toPlan(viewport, px, py);
    const [dx, dy] = snapDelta({ x: drag.x, y: drag.y }, bx - ax, by - ay, snap);
    drag = { ...drag, dx, dy, moved: true };
  }
  function up() {
    const d = drag;
    if (!d) return;
    // Kept until the engine confirms (the show changes), so the glyph does not jump back.
    if (d.moved && app.s.show) {
      const c = moveCommand(app.s.show, selected, d.dx, d.dy);
      drag = null;
      if (c) void run(c);
    } else drag = null;
  }

  function frame(now: number) {
    raf = requestAnimationFrame(frame);
    const d = decoder;
    const c = canvas;
    const b = box;
    if (!d || !c || !b) return;
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.floor(b.clientWidth));
    const h = Math.max(1, Math.floor(b.clientHeight));
    if (c.width !== Math.floor(w * dpr) || c.height !== Math.floor(h * dpr)) {
      c.width = Math.floor(w * dpr);
      c.height = Math.floor(h * dpr);
    }
    for (const u of universes) {
      const data = app.s.dmx.get(u);
      if (data && seen.get(u) !== data) {
        seen.set(u, data);
        d.setFrame(u, Uint8Array.from(data));
        stale = true;
      }
    }
    if (stale) {
      stale = false;
      d.decode();
      const buf = d.looks();
      looks = heads.map((_, i) => readLook(buf, i));
    }
    const ctx = c.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    if (!colors) {
      const css = getComputedStyle(c);
      colors = {
        fg: css.getPropertyValue('--text') || '#ddd',
        muted: css.getPropertyValue('--muted') || '#888',
        border: css.getPropertyValue('--border') || '#444',
      };
    }
    const { fg, muted, border } = colors;
    ctx.clearRect(0, 0, w, h);
    const v = fitPlan(w, h, plan.w, plan.d);
    viewport = v;
    // The plan: a floor with a 1 m grid; the audience is at the bottom.
    const [x0, y0] = toCanvas(v, 0, 0);
    ctx.fillStyle = '#0b0c10';
    ctx.fillRect(x0, y0, plan.w * v.scale, plan.d * v.scale);
    ctx.strokeStyle = border;
    ctx.lineWidth = 0.5;
    ctx.beginPath();
    for (let x = 0; x <= plan.w + 1e-6; x += 1) {
      const [px] = toCanvas(v, x, 0);
      ctx.moveTo(px, y0);
      ctx.lineTo(px, y0 + plan.d * v.scale);
    }
    for (let y = 0; y <= plan.d + 1e-6; y += 1) {
      const [, py] = toCanvas(v, 0, y);
      ctx.moveTo(x0, py);
      ctx.lineTo(x0 + plan.w * v.scale, py);
    }
    ctx.stroke();
    ctx.strokeStyle = muted;
    ctx.lineWidth = 1;
    ctx.strokeRect(x0, y0, plan.w * v.scale, plan.d * v.scale);
    ctx.fillStyle = muted;
    ctx.font = '11px sans-serif';
    ctx.textAlign = 'center';
    ctx.fillText('Audience', x0 + (plan.w * v.scale) / 2, y0 + plan.d * v.scale + 14);

    // Beams first, so the glyphs are on top of them.
    ctx.globalCompositeOperation = 'lighter';
    heads.forEach((hd, i) => {
      const l = looks[i];
      if (!l?.beam) return;
      const lit = strobeOn(l.strobeHz, now);
      const [bx, by] = cellPos(hd);
      const [sx, sy] = toCanvas(v, bx, by);
      const alpha = (lit ? 0.45 : 0) * Math.min(1, l.intensity);
      const col = colorToHex({ r: l.r, g: l.g, b: l.b });
      ctx.fillStyle = col;
      ctx.globalAlpha = alpha;
      const half = (l.beam.half * Math.PI) / 180;
      const pool = l.beam.pool;
      if (pool) {
        // The cone goes from the head to the sides of the pool on the floor.
        const [cx, cy] = toCanvas(v, bx + pool.dx, by + pool.dy);
        const dir = Math.atan2(cy - sy, cx - sx);
        const along = Math.max(MIN_POOL_PX, pool.along * v.scale);
        const across = Math.max(MIN_POOL_PX, pool.across * v.scale);
        if (Math.hypot(cx - sx, cy - sy) >= 1) {
          ctx.beginPath();
          ctx.moveTo(sx, sy);
          ctx.lineTo(cx + Math.sin(dir) * across, cy - Math.cos(dir) * across);
          ctx.lineTo(cx - Math.sin(dir) * across, cy + Math.cos(dir) * across);
          ctx.closePath();
          ctx.fill();
        }
        ctx.globalAlpha = alpha * Math.min(1, FULL_POOL_M / pool.along);
        ctx.beginPath();
        ctx.ellipse(cx, cy, along, across, dir, 0, Math.PI * 2);
        ctx.fill();
      } else {
        const [ex, ey] = toCanvas(v, ...beamEnd({ x_m: bx, y_m: by }, l.beam, BEAM_LENGTH_M));
        const ang = Math.atan2(ey - sy, ex - sx);
        const len = Math.hypot(ex - sx, ey - sy);
        if (len >= 1) {
          ctx.beginPath();
          ctx.moveTo(sx, sy);
          ctx.lineTo(sx + Math.cos(ang - half) * len, sy + Math.sin(ang - half) * len);
          ctx.lineTo(sx + Math.cos(ang + half) * len, sy + Math.sin(ang + half) * len);
          ctx.closePath();
          ctx.fill();
        }
      }
    });
    ctx.globalAlpha = 1;
    ctx.globalCompositeOperation = 'source-over';

    let lowest = 0;
    heads.forEach((hd, i) => {
      const l = looks[i];
      const [px, py] = (() => {
        const [cx, cy] = cellPos(hd);
        return toCanvas(v, cx, cy);
      })();
      const r = (SIZE * v.scale) / (hd.heads > 1 ? 3 : 2);
      const lit = l ? strobeOn(l.strobeHz, now) : true;
      const level = l && lit ? l.intensity : 0;
      const hex = l ? colorToHex({ r: l.r * level, g: l.g * level, b: l.b * level }) : '#000';
      ctx.save();
      if (selected.has(hd.fixture)) {
        ctx.strokeStyle = '#4f9dff';
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.arc(px, py, r + 5, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.fillStyle = hex;
      ctx.strokeStyle = level > 0 ? fg : muted;
      ctx.lineWidth = 1.5;
      if (level > 0) {
        ctx.shadowColor = hex;
        ctx.shadowBlur = 16 * level;
      }
      ctx.beginPath();
      if (hd.kind === 'Other' || hd.kind === 'Strobe' || hd.kind === 'Effect') ctx.rect(px - r, py - r, r * 2, r * 2);
      else if (hd.kind === 'LedBarPixels' || hd.kind === 'LedBarBeams') ctx.rect(px - r, py - r * 0.6, r * 2, r * 1.2);
      else ctx.arc(px, py, r, 0, Math.PI * 2);
      ctx.fill();
      ctx.shadowBlur = 0;
      ctx.stroke();
      if (hd.kind === 'MovingHead' || hd.kind === 'Scanner') {
        // A notch towards where tilt leans the beam at pan 0 (from the core
        // pose); shorter as that axis turns vertical.
        const [fx, fy] = hd.forward_on_plan;
        ctx.beginPath();
        ctx.moveTo(px, py);
        ctx.lineTo(px + fx * r * 1.5, py + fy * r * 1.5);
        ctx.stroke();
      }
      ctx.restore();
      if (l && l.strobeHz > 0 && l.intensity > 0) {
        ctx.fillStyle = fg;
        ctx.font = '10px sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(`${l.strobeHz < 10 ? l.strobeHz.toFixed(1) : Math.round(l.strobeHz)} Hz`, px, py - r - 4);
      }
      // The name goes under the whole fixture, after its last cell is drawn.
      if (hd.head === 0) lowest = py;
      lowest = Math.max(lowest, py);
      if (hd.head === hd.heads - 1) {
        const [mx] = toCanvas(v, cellPos(hd)[0] - hd.cell_offset_m[0], 0);
        ctx.fillStyle = muted;
        ctx.font = '10px sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(hd.name, mx, lowest + r + 12);
      }
    });

    // The text list is refreshed a few times a second (screen readers, tests).
    if (now - lastSummary > 200) {
      lastSummary = now;
      summary = heads.map((hd, i) => {
        const l = looks[i];
        const hex = l ? hexOf(l) : '#000000';
        const on = l ? l.intensity > 0.004 : false;
        return {
          key: `${hd.fixture}:${hd.head}`,
          name: hd.heads > 1 ? `${hd.name} ${hd.head + 1}` : hd.name,
          look: on ? hex : 'off',
          hex,
          intensity: l?.intensity ?? 0,
        };
      });
    }
  }
  raf = requestAnimationFrame(frame);
  onDestroy(() => {
    cancelAnimationFrame(raf);
    themeWatch.disconnect();
    decoder?.free();
    decoder = null;
  });
</script>

<div class="stage">
  <div class="canvas" bind:this={box}>
    <canvas bind:this={canvas} aria-label="Stage plan seen from above" style="width:100%;height:100%;touch-action:none" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}></canvas>
    {#if placedCount === 0}
      <p class="empty">No fixture is placed on the stage yet.</p>
    {/if}
  </div>
  <StageTools {selected} {editable} bind:snap {plan} />
  <ul class="looks" aria-label="Fixtures on the stage">
    {#each summary as s (s.key)}
      <li data-look={s.look} data-intensity={s.intensity.toFixed(2)}>{s.name}</li>
    {/each}
  </ul>
</div>

<style>
  .stage { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .canvas { flex: 1; min-height: 0; position: relative; }
  .empty { position: absolute; inset: 0; display: grid; place-items: center; margin: 0; color: var(--muted); pointer-events: none; }
  .looks { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); margin: 0; padding: 0; list-style: none; }
</style>
