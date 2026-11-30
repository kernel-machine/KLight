<script lang="ts">
  // The stage seen from above (SPEC §7.8): every placed head drawn as the DMX
  // frames make it look. All the numbers come from the core (StageDecoder);
  // this file only paints them. Read-only: fixtures are placed with commands.
  import { onDestroy } from 'svelte';
  import { app, client } from '../../lib/app.svelte';
  import { colorToHex, StageDecoder, type StageHeadInfo } from '../../lib/core';
  import { beamEnd, fitPlan, readLook, strobeOn, toCanvas, type HeadLook } from '../../lib/stage';
  import FloatingPanel from '../FloatingPanel.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let heads = $state<StageHeadInfo[]>([]);
  let universes = $state<number[]>([]);
  let decoder: StageDecoder | null = null;
  let summary = $state<Array<{ key: string; name: string; look: string; hex: string; intensity: number }>>([]);
  let canvas: HTMLCanvasElement | undefined = $state();
  let box: HTMLDivElement | undefined = $state();

  const show = $derived(app.s.show);
  const plan = $derived({ w: show?.stage.width_m ?? 12, d: show?.stage.depth_m ?? 8 });
  const placedCount = $derived(show?.stage.fixtures.length ?? 0);

  // A new decoder whenever the show changes (the client keeps unchanged
  // objects identical, so this only runs on real edits).
  $effect(() => {
    const s = app.s.show;
    if (!s) return;
    const d = new StageDecoder(s);
    decoder?.free();
    decoder = d;
    heads = d.heads();
    universes = d.universes();
  });
  $effect(() => (universes.length ? client.watchDmx(universes) : undefined));

  const SIZE = 0.5; // metres: the drawn size of a glyph
  let raf = 0;
  let lastSummary = 0;
  const seen = new Map<number, number[]>();
  const hexOf = (l: HeadLook) => colorToHex({ r: l.r * l.intensity, g: l.g * l.intensity, b: l.b * l.intensity });

  /** Where cell `i` of a multi-head fixture is: spread along its width. */
  function cellPos(h: StageHeadInfo): [number, number] {
    if (h.heads <= 1) return [h.x_m, h.y_m];
    const off = (h.head - (h.heads - 1) / 2) * 0.3;
    const a = (h.rotation_deg * Math.PI) / 180;
    return [h.x_m + Math.cos(a) * off, h.y_m + Math.sin(a) * off];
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
      }
    }
    d.decode();
    const buf = d.looks();
    const ctx = c.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const css = getComputedStyle(c);
    const fg = css.getPropertyValue('--text') || '#ddd';
    const muted = css.getPropertyValue('--muted') || '#888';
    const border = css.getPropertyValue('--border') || '#444';
    ctx.clearRect(0, 0, w, h);
    const v = fitPlan(w, h, plan.w, plan.d);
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

    const looks = heads.map((_, i) => readLook(buf, i));
    // Beams first, so the glyphs are on top of them.
    ctx.globalCompositeOperation = 'lighter';
    heads.forEach((hd, i) => {
      const l = looks[i];
      if (!l?.beam) return;
      const lit = strobeOn(l.strobeHz, now);
      const [bx, by] = cellPos(hd);
      const [sx, sy] = toCanvas(v, bx, by);
      const [ex, ey] = toCanvas(v, ...beamEnd({ x_m: bx, y_m: by }, l.beam));
      const alpha = (lit ? 0.45 : 0) * Math.min(1, l.intensity);
      const col = colorToHex({ r: l.r, g: l.g, b: l.b });
      ctx.fillStyle = col;
      ctx.globalAlpha = alpha;
      const ang = Math.atan2(ey - sy, ex - sx);
      const len = Math.hypot(ex - sx, ey - sy);
      if (len < 4 || Math.abs(l.beam.elevation) > 75) {
        // Pointing (nearly) straight down or up: a pool of light under it.
        ctx.beginPath();
        ctx.arc(sx, sy, SIZE * v.scale * 1.6, 0, Math.PI * 2);
        ctx.fill();
      } else {
        const half = (l.beam.half * Math.PI) / 180;
        ctx.beginPath();
        ctx.moveTo(sx, sy);
        ctx.lineTo(sx + Math.cos(ang - half) * len, sy + Math.sin(ang - half) * len);
        ctx.lineTo(sx + Math.cos(ang + half) * len, sy + Math.sin(ang + half) * len);
        ctx.closePath();
        ctx.fill();
      }
    });
    ctx.globalAlpha = 1;
    ctx.globalCompositeOperation = 'source-over';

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
        // A notch towards where it is rotated: where pan 0 points.
        const a = (hd.rotation_deg * Math.PI) / 180;
        ctx.beginPath();
        ctx.moveTo(px, py);
        ctx.lineTo(px - Math.sin(a) * r * 1.5, py + Math.cos(a) * r * 1.5);
        ctx.stroke();
      }
      ctx.restore();
      if (l && l.strobeHz > 0 && l.intensity > 0) {
        ctx.fillStyle = fg;
        ctx.font = '10px sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(`${l.strobeHz < 10 ? l.strobeHz.toFixed(1) : Math.round(l.strobeHz)} Hz`, px, py - r - 4);
      }
      if (hd.head === 0) {
        ctx.fillStyle = muted;
        ctx.font = '10px sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(hd.name, px, py + r + 12);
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
    decoder?.free();
    decoder = null;
  });
</script>

<FloatingPanel title="Stage" prefKey="stage.size" resizeLabel="Resize stage" {onclose} fill defaults={{ w: 640, h: 440 }}>
  <div class="canvas" bind:this={box}>
    <canvas bind:this={canvas} aria-label="Stage plan seen from above" style="width:100%;height:100%"></canvas>
    {#if placedCount === 0}
      <p class="empty">No fixture is placed on the stage yet.</p>
    {/if}
  </div>
  <ul class="looks" aria-label="Fixtures on the stage">
    {#each summary as s (s.key)}
      <li data-look={s.look} data-intensity={s.intensity.toFixed(2)}>{s.name}</li>
    {/each}
  </ul>
</FloatingPanel>

<style>
  .canvas { flex: 1; min-height: 0; position: relative; }
  .empty { position: absolute; inset: 0; display: grid; place-items: center; margin: 0; color: var(--muted); pointer-events: none; }
  .looks { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); margin: 0; padding: 0; list-style: none; }
</style>
