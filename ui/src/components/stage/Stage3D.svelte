<script lang="ts">
  // The stage in 3D (SPEC §7.8): the same heads as the 2D plan, as bodies with
  // a cone of light, driven by the DMX frames the client receives. It is a
  // client like the 2D view: it reads frames and the show, edits only by
  // sending PlaceFixtures, and never touches the output. Every number (pose,
  // beam, colour, angles) comes from the core; three.js only draws them.
  // This component is loaded on demand, with three.js, when the view opens.
  import { onDestroy, onMount, untrack } from 'svelte';
  import type * as THREE_NS from 'three';
  import { app, client, notify, run } from '../../lib/app.svelte';
  import { StageDecoder, type StageHeadInfo } from '../../lib/core';
  import { LOOK_FIELDS } from '../../lib/stage';
  import { buildScene, type SceneDescription } from '../../lib/stage3d/sceneBuilder';
  import { updateBeams, updateParts } from '../../lib/stage3d/frameUpdater';
  import { rememberCamera, rememberedCamera } from '../../lib/stage3d/cameraMemory';
  import { baseGeometry, clampGeometry, headGeometry, yokeGeometry } from '../../lib/stage3d/parts';
  import { fixturePicker, pickNear } from '../../lib/stage3d/pick';
  import { pointCommands } from '../../lib/stage3d/pointing';
  import { changed, rotateEdit, translateEdit } from '../../lib/stage3d/placementEdit';
  import { BUDGET, loadQuality, saveQuality, type Quality } from '../../lib/stage3d/quality';
  import type { StagePlacement } from '../../lib/protocol';
  import StageTools from './StageTools.svelte';

  // `bare`: the stage alone, without its bars (a small monitor window).
  let { onfallback, bare = false }: { onfallback?: () => void; bare?: boolean } = $props();

  // The name of what is selected, so the user always knows which fixture a tool acts on.
  const selectedLabel = $derived.by(() => {
    const names = (app.s.show?.fixtures ?? []).filter((f) => selected.has(f.id)).map((f) => f.name);
    if (names.length === 0) return '';
    return names.length === 1 ? (names[0] ?? '') : `${names.length} fixtures selected`;
  });

  type Three = typeof THREE_NS;
  type Preset = 'foh' | 'top' | 'side';

  let quality = $state<Quality>(loadQuality());
  let failure = $state<string | null>(null);
  let box: HTMLDivElement | undefined = $state();
  let heads = $state<StageHeadInfo[]>([]);
  let universes = $state<number[]>([]);
  let selected = $state<ReadonlySet<number>>(new Set());
  let mode = $state<'translate' | 'rotate'>('translate');
  let snap = $state(0.5);
  let ready = $state(false);
  // "Point": a click on the floor aims the selected heads there (a programmer value, not an edit of the show).
  let pointing = $state(false);

  const show = $derived(app.s.show);
  const plan = $derived({ w: show?.stage.width_m ?? 12, d: show?.stage.depth_m ?? 8 });
  // A bare view is a preview: without its bars nothing would show a selection,
  // a mode or the way out of Point, so it neither edits nor points.
  const editable = $derived(!bare && app.s.permission === 'full' && app.s.runtime?.state.mode === 'Design');
  const canPoint = $derived(!bare && app.s.connection === 'connected' && app.s.permission !== 'read_only');
  const touch = typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches;

  $effect(() => saveQuality(quality));
  // Without the right to edit or to point, nothing stays selected.
  $effect(() => {
    if (!canPoint) pointing = false;
    if (!editable && !(pointing && canPoint) && selected.size) selected = new Set();
  });

  let decoder: StageDecoder | null = null;
  let scene: SceneDescription = buildScene([]);
  const frameBuf = new Uint8Array(512);
  const seen = new Map<number, number[]>();
  let stale = true;
  let dirty = true;
  // A drag is on: a show that arrives meanwhile (any client's edit, a controller) must not
  // rebuild the bodies or move the gizmo under the hand; it is applied when the drag ends.
  let dragging = false;
  let rebuildAfterDrag = false;
  // The edit sent on a drop, until the show shows it: other shows that arrive meanwhile are
  // older, and drawing them would put the bodies and the gizmo back where they were.
  let awaiting: StagePlacement[] | null = null;
  let settleTimer: ReturnType<typeof setTimeout> | undefined;
  const confirmed = () => {
    const a = awaiting;
    if (!a) return true;
    const now = a.map((p) => app.s.show?.stage.fixtures.find((q) => q.fixture === p.fixture) ?? p);
    return !changed(a, now);
  };
  /** The edit is in the show (or refused): draw the show and put the gizmo on it. */
  function settle() {
    awaiting = null;
    clearTimeout(settleTimer);
    rebuild?.();
    attachGizmo?.();
  }

  // ---- the show: a new decoder and scene when it really changes ----
  $effect(() => {
    const s = app.s.show;
    if (!s) return;
    const d = new StageDecoder(s);
    decoder?.free();
    decoder = d;
    stale = true;
    for (const [u, data] of seen) if (d.universes().includes(u)) d.setFrame(u, Uint8Array.from(data));
    // Built from the plain list: reading the state proxy would make this effect depend on what it writes.
    const list = d.heads();
    heads = list;
    scene = buildScene(list);
    const next = d.universes();
    if (next.length !== universes.length || next.some((u, i) => u !== universes[i])) universes = next;
    // The rebuild reads the selection to paint it: not a dependency of this effect.
    untrack(() => {
      if (dragging) rebuildAfterDrag = true;
      else if (awaiting && !confirmed()) rebuildAfterDrag = true;
      else if (awaiting) settle();
      else rebuild?.();
    });
  });
  // Frames only while the view is open and on, at the rate of its quality.
  $effect(() => {
    if (quality === 'off' || !universes.length) return undefined;
    return client.watchDmx(universes, BUDGET[quality].dmxHz);
  });
  $effect(() => {
    void selected;
    void quality;
    void mode;
    void snap;
    void editable;
    // The gizmo sits on the placements of the selection: follow them. Read here, not only
    // inside attachGizmo, which returns early during a drag and would then track nothing.
    void app.s.show?.stage.fixtures;
    paintSelection?.();
    attachGizmo?.();
  });
  $effect(() => {
    void plan;
    void quality;
    buildFloor?.();
  });

  let rebuild: (() => void) | undefined;
  let paintSelection: (() => void) | undefined;
  let attachGizmo: (() => void) | undefined;
  let buildFloor: (() => void) | undefined;
  let setPreset: ((p: Preset) => void) | undefined;
  let stop: (() => void) | undefined;

  async function start(host: HTMLDivElement, cancelled: () => boolean) {
    let T: Three;
    let OrbitControls: typeof import('three/examples/jsm/controls/OrbitControls.js').OrbitControls;
    let TransformControls: typeof import('three/examples/jsm/controls/TransformControls.js').TransformControls;
    let mergeGeometries: typeof import('three/examples/jsm/utils/BufferGeometryUtils.js').mergeGeometries;
    try {
      T = await import('three');
      ({ OrbitControls } = await import('three/examples/jsm/controls/OrbitControls.js'));
      ({ TransformControls } = await import('three/examples/jsm/controls/TransformControls.js'));
      ({ mergeGeometries } = await import('three/examples/jsm/utils/BufferGeometryUtils.js'));
    } catch {
      if (!cancelled()) failure = 'The 3D view could not be loaded.';
      return;
    }
    // Closed or switched while three.js was loading: build nothing.
    if (cancelled()) return;
    let renderer: THREE_NS.WebGLRenderer;
    try {
      renderer = new T.WebGLRenderer({ antialias: quality === 'high', powerPreference: 'high-performance' });
    } catch {
      failure = 'This device cannot draw the 3D view (WebGL is not available).';
      return;
    }
    const budget = BUDGET[quality === 'off' ? 'low' : quality];
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, budget.pixelRatio));
    const canvas = renderer.domElement;
    canvas.setAttribute('aria-label', 'Stage seen in 3D');
    canvas.style.cssText = 'width:100%;height:100%;display:block;touch-action:none';
    host.appendChild(canvas);
    canvas.addEventListener('webglcontextlost', (e) => {
      e.preventDefault();
      failure = 'The graphics context was lost.';
    });

    const three = new T.Scene();
    three.background = new T.Color(0x0b0c10);
    three.add(new T.AmbientLight(0xffffff, 0.9));
    const key = new T.DirectionalLight(0xffffff, 1.2);
    key.position.set(4, 10, 8);
    three.add(key);
    const camera = new T.PerspectiveCamera(50, 1, 0.1, 200);
    const orbit = new OrbitControls(camera, canvas);
    orbit.enableDamping = false;
    orbit.addEventListener('change', () => {
      dirty = true;
      rememberCamera(camera.position.toArray(), orbit.target.toArray());
    });

    // The floor: the plan, with a 1 m grid; the audience is towards +z (stage y).
    const floor = new T.Group();
    three.add(floor);
    const floorMat = new T.MeshBasicMaterial({ color: 0x14161c });
    const gridMat = new T.LineBasicMaterial({ color: 0x2a2e38 });
    buildFloor = () => {
      for (const c of [...floor.children]) {
        floor.remove(c);
        (c as THREE_NS.Mesh).geometry?.dispose();
      }
      const { w, d } = plan;
      const plane = new T.Mesh(new T.PlaneGeometry(w, d), floorMat);
      plane.rotation.x = -Math.PI / 2;
      plane.position.set(w / 2, 0, d / 2);
      floor.add(plane);
      const pts: number[] = [];
      for (let x = 0; x <= w + 1e-6; x += 1) pts.push(x, 0.002, 0, x, 0.002, d);
      for (let z = 0; z <= d + 1e-6; z += 1) pts.push(0, 0.002, z, w, 0.002, z);
      const g = new T.BufferGeometry();
      g.setAttribute('position', new T.Float32BufferAttribute(pts, 3));
      floor.add(new T.LineSegments(g, gridMat));
      dirty = true;
    };
    buildFloor();

    setPreset = (p) => {
      const { w, d } = plan;
      const c = new T.Vector3(w / 2, 2, d / 2);
      if (p === 'foh') camera.position.set(w / 2, 3, d + Math.max(5, w * 0.5));
      else if (p === 'top') camera.position.set(w / 2, Math.max(w, d) * 1.4, d / 2 + 0.01);
      else camera.position.set(w + Math.max(8, d), 4, d / 2);
      orbit.target.copy(c);
      orbit.update();
      dirty = true;
    };
    // Back from another screen: the camera where it was left; the first time, FOH.
    const back = rememberedCamera();
    if (back) {
      camera.position.set(...back.position);
      orbit.target.set(...back.target);
      orbit.update();
    } else setPreset('foh');

    // ---- the heads: instanced meshes (the body or base, the clamp, the yoke, the head and the beams): a draw call each whatever the count ----
    const merge = (list: THREE_NS.BufferGeometry[]) => mergeGeometries(list);
    const partGeos = [baseGeometry(T), clampGeometry(T, merge), yokeGeometry(T, merge), headGeometry(T, merge)];
    const bodyMat = new T.MeshLambertMaterial({ vertexColors: true });
    const coneGeo = new T.ConeGeometry(1, 1, 24, 1, true);
    coneGeo.translate(0, -0.5, 0); // apex at the origin, base at y = -1
    const pos = coneGeo.getAttribute('position');
    const shade = new Float32Array(pos.count * 3);
    for (let i = 0; i < pos.count; i++) {
      const f = 1 + 0.85 * pos.getY(i); // 1 at the apex, 0.15 at the base
      shade.set([f, f, f], i * 3);
    }
    coneGeo.setAttribute('color', new T.BufferAttribute(shade, 3));
    const beamMat = new T.MeshBasicMaterial({ vertexColors: true, transparent: true, blending: T.AdditiveBlending, depthWrite: false, side: T.DoubleSide });
    let bodies: THREE_NS.InstancedMesh | null = null;
    // The clamp (hung fixtures), the yoke and the head (moving heads).
    let clamps: THREE_NS.InstancedMesh | null = null;
    let yokes: THREE_NS.InstancedMesh | null = null;
    let headMeshes: THREE_NS.InstancedMesh | null = null;
    const solids = () => [bodies, clamps, yokes, headMeshes].filter((m): m is THREE_NS.InstancedMesh => m !== null);
    let beams: THREE_NS.InstancedMesh | null = null;
    const hidden = new Set<number>();
    const PLAIN = new T.Color(1, 1, 1);
    const PICKED = new T.Color(1.5, 1.0, 0.25);

    rebuild = () => {
      hidden.clear();
      for (const m of [...solids(), beams]) {
        if (m) {
          three.remove(m);
          m.dispose();
        }
      }
      bodies = clamps = yokes = headMeshes = beams = null;
      if (!scene.count) {
        dirty = true;
        return;
      }
      const make = (geo: THREE_NS.BufferGeometry) => {
        const m = new T.InstancedMesh(geo, bodyMat, scene.count);
        m.instanceColor = new T.InstancedBufferAttribute(new Float32Array(scene.count * 3), 3);
        m.frustumCulled = false;
        return m;
      };
      bodies = make(partGeos[0]!);
      bodies.instanceMatrix.array.set(scene.bodyMatrices);
      clamps = make(partGeos[1]!);
      clamps.instanceMatrix.array.set(scene.clampMatrices);
      yokes = make(partGeos[2]!);
      headMeshes = make(partGeos[3]!);
      // Yokes and heads are written with every frame (the core gives their turn); dark until then.
      yokes.instanceMatrix.array.fill(0);
      headMeshes.instanceMatrix.array.fill(0);
      beams = new T.InstancedMesh(coneGeo, beamMat, scene.count);
      beams.instanceColor = new T.InstancedBufferAttribute(new Float32Array(scene.count * 3), 3);
      beams.frustumCulled = false;
      three.add(...solids(), beams);
      paintSelection?.();
      stale = true;
      dirty = true;
    };
    paintSelection = () => {
      for (const m of solids()) {
        const arr = m.instanceColor?.array as Float32Array | undefined;
        if (!arr) continue;
        scene.fixtures.forEach((f, i) => {
          const c = selected.has(f) ? PICKED : PLAIN;
          arr.set([c.r, c.g, c.b], i * 3);
        });
        m.instanceColor!.needsUpdate = true;
      }
      dirty = true;
    };
    rebuild();

    // ---- the gizmo (Design mode, not on touch screens) ----
    const pivot = new T.Object3D();
    three.add(pivot);
    const gizmo = new TransformControls(camera, canvas);
    gizmo.setSpace('world');
    const helper = gizmo.getHelper();
    three.add(helper);
    let drag: { start: StagePlacement[]; origin: THREE_NS.Vector3; base: Float32Array } | null = null;

    const selectedPlacements = (): StagePlacement[] => (app.s.show?.stage.fixtures ?? []).filter((p) => selected.has(p.fixture));
    attachGizmo = () => {
      if (dragging || (awaiting && !confirmed())) return;
      gizmo.setMode(mode);
      gizmo.setTranslationSnap(snap > 0 ? snap : null);
      gizmo.setRotationSnap(T.MathUtils.degToRad(15));
      const first = selectedPlacements();
      const usable = editable && !touch && quality !== 'off' && first.length > 0;
      if (!usable) {
        gizmo.detach();
        helper.visible = false;
        dirty = true;
        return;
      }
      const n = first.length;
      pivot.position.set(first.reduce((a, p) => a + p.x_m, 0) / n, first.reduce((a, p) => a + p.height_m, 0) / n, first.reduce((a, p) => a + p.y_m, 0) / n);
      pivot.quaternion.identity();
      gizmo.attach(pivot);
      helper.visible = true;
      dirty = true;
    };
    const toStage = (v: THREE_NS.Vector3): [number, number, number] => [v.x, v.z, v.y];
    /** Moves the bodies being dragged (a ghost: nothing is sent until the release). */
    function preview() {
      const m = bodies;
      const d = drag;
      if (!m || !d) return;
      const arr = m.instanceMatrix.array as Float32Array;
      const delta = new T.Vector3().subVectors(pivot.position, d.origin);
      const rot = new T.Matrix4().makeRotationFromQuaternion(pivot.quaternion);
      const e = rot.elements;
      scene.fixtures.forEach((f, i) => {
        if (!selected.has(f)) return;
        const o = i * 16;
        if (mode === 'translate') {
          arr[o + 12] = (d.base[o + 12] ?? 0) + delta.x;
          arr[o + 13] = (d.base[o + 13] ?? 0) + delta.y;
          arr[o + 14] = (d.base[o + 14] ?? 0) + delta.z;
        } else {
          // Turned about its own mounting point.
          const px = scene.positions[i * 3] ?? 0;
          const py = scene.positions[i * 3 + 1] ?? 0;
          const pz = scene.positions[i * 3 + 2] ?? 0;
          for (let c = 0; c < 3; c++) {
            const x = d.base[o + c * 4] ?? 0;
            const y = d.base[o + c * 4 + 1] ?? 0;
            const z = d.base[o + c * 4 + 2] ?? 0;
            arr[o + c * 4] = (e[0] ?? 0) * x + (e[4] ?? 0) * y + (e[8] ?? 0) * z;
            arr[o + c * 4 + 1] = (e[1] ?? 0) * x + (e[5] ?? 0) * y + (e[9] ?? 0) * z;
            arr[o + c * 4 + 2] = (e[2] ?? 0) * x + (e[6] ?? 0) * y + (e[10] ?? 0) * z;
          }
          const rx = (d.base[o + 12] ?? 0) - px;
          const ry = (d.base[o + 13] ?? 0) - py;
          const rz = (d.base[o + 14] ?? 0) - pz;
          arr[o + 12] = px + (e[0] ?? 0) * rx + (e[4] ?? 0) * ry + (e[8] ?? 0) * rz;
          arr[o + 13] = py + (e[1] ?? 0) * rx + (e[5] ?? 0) * ry + (e[9] ?? 0) * rz;
          arr[o + 14] = pz + (e[2] ?? 0) * rx + (e[6] ?? 0) * ry + (e[10] ?? 0) * rz;
        }
      });
      m.instanceMatrix.needsUpdate = true;
      dirty = true;
    }
    gizmo.addEventListener('dragging-changed', (ev) => {
      const on = (ev as unknown as { value: boolean }).value;
      orbit.enabled = !on;
      dragging = on;
      if (on) {
        rebuildAfterDrag = false;
        const start = selectedPlacements();
        drag = { start, origin: pivot.position.clone(), base: Float32Array.from(bodies?.instanceMatrix.array ?? []) };
        for (const p of start) hidden.add(p.fixture);
        // The clamps stay behind otherwise: they are collapsed with the ghost (the yokes and heads follow `hidden`).
        const c = clamps?.instanceMatrix.array as Float32Array | undefined;
        scene.fixtures.forEach((f, i) => {
          if (hidden.has(f)) c?.fill(0, i * 16, i * 16 + 16);
        });
        if (clamps) clamps.instanceMatrix.needsUpdate = true;
        return;
      }
      const d = drag;
      drag = null;
      rebuildAfterDrag = false;
      if (!d) return;
      let edited: StagePlacement[];
      if (mode === 'translate') {
        const [dx, dy, dz] = toStage(new T.Vector3().subVectors(pivot.position, d.origin));
        edited = translateEdit(d.start, [dx, dy, dz], snap);
      } else {
        // The rotation of the gizmo in stage axes: the swap of y and z on both sides.
        const e = new T.Matrix4().makeRotationFromQuaternion(pivot.quaternion).elements;
        const g = (r: number, c: number) => e[c * 4 + r] ?? 0;
        const s = [0, 2, 1];
        const delta = s.flatMap((r) => s.map((c) => g(r, c)));
        edited = rotateEdit(d.start, delta, 15);
      }
      // The ghost stays until the engine confirms (the show changes), so
      // nothing jumps back, and the beams stay hidden until then. An edit that
      // changes nothing, or that the engine refuses, restores the bodies.
      // The gizmo stays where it was dropped too: it moves again only when the
      // engine confirms (the effect that follows the placements), or back if it refuses.
      if (changed(d.start, edited)) {
        awaiting = edited;
        void run({ type: 'place_fixtures', placements: edited }).then((ok) => {
          if (!ok) settle();
          // Accepted: the show follows. If it never shows the edit as sent, draw it anyway.
          else settleTimer = setTimeout(() => awaiting && settle(), 2000);
        });
      } else {
        rebuild?.();
        attachGizmo?.();
      }
    });
    gizmo.addEventListener('objectChange', preview);
    gizmo.addEventListener('change', () => (dirty = true));
    gizmo.addEventListener('axis-changed', () => (dirty = true));

    // ---- selecting: a click on a body (raycast on the instances) ----
    const ray = new T.Raycaster();
    const ndc = new T.Vector2();
    let downAt: { x: number; y: number; gizmo: boolean } | null = null;
    canvas.addEventListener('pointerdown', (e) => (downAt = { x: e.clientX, y: e.clientY, gizmo: gizmoBusy() }));
    canvas.addEventListener('pointerup', (e) => {
      const from = downAt;
      downAt = null;
      if (!from || !(editable || (pointing && canPoint)) || gizmoBusy() || Math.hypot(e.clientX - from.x, e.clientY - from.y) > 4) return;
      const r = canvas.getBoundingClientRect();
      const pick = fixturePicker(ray, { fixed: [bodies, clamps], turning: [yokes, headMeshes] }, scene);
      const cast = (dx: number, dy: number) => {
        const x = (e.clientX + dx - r.left) / r.width;
        const y = (e.clientY + dy - r.top) / r.height;
        // Out of the picture: nothing there can be seen, so nothing is picked.
        if (x < 0 || x > 1 || y < 0 || y > 1) return undefined;
        ray.setFromCamera(ndc.set(x * 2 - 1, 1 - y * 2), camera);
        return pick();
      };
      const toPoint = pointing && canPoint;
      // Next to a fixture is close enough, except with Point on (it means the floor behind) or on a handle.
      const fixture = pickNear(cast, !toPoint && !from.gizmo);
      // A handle pressed and released without a drag: the selection stays, unless another fixture is right there.
      if (from.gizmo && !toPoint && !e.shiftKey && (fixture === undefined || selected.has(fixture))) return;
      if (fixture === undefined) {
        if (toPoint) {
          pointAt();
          return;
        }
        if (!e.shiftKey) selected = new Set();
        return;
      }
      const next = new Set(e.shiftKey ? selected : []);
      if (e.shiftKey && next.has(fixture)) next.delete(fixture);
      else next.add(fixture);
      selected = next;
    });
    /** The point of the floor under the pointer, in stage axes, aimed at by the selected heads. */
    function pointAt() {
      const d = decoder;
      if (!d || selected.size === 0) {
        notify('Select the heads to point first.', 'info');
        return;
      }
      const hit = ray.ray.intersectPlane(new T.Plane(new T.Vector3(0, 1, 0), 0), new T.Vector3());
      if (!hit) return;
      const { w, d: depth } = plan;
      const target: [number, number, number] = [Math.min(Math.max(hit.x, 0), w), Math.min(Math.max(hit.z, 0), depth), 0];
      const p = pointCommands(heads, selected, d, target);
      for (const c of p.commands) void run(c);
      if (p.unreachable) notify(`${p.unreachable} ${p.unreachable === 1 ? 'head cannot' : 'heads cannot'} point there.`, 'warning');
    }
    const gizmoBusy = () => (gizmo as unknown as { dragging: boolean }).dragging;

    // ---- size and the loop ----
    const resize = () => {
      const w = Math.max(1, host.clientWidth);
      const h = Math.max(1, host.clientHeight);
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      dirty = true;
    };
    const ro = new ResizeObserver(resize);
    ro.observe(host);
    resize();

    let raf = 0;
    let last = 0;
    let spent = 0;
    let frames = 0;
    let statsAt = 0;
    const minGap = 1000 / budget.fps - 1;
    const loop = (now: number) => {
      raf = requestAnimationFrame(loop);
      if (failure || document.hidden || now - last < minGap) return;
      const d = decoder;
      if (!d) return;
      const t0 = performance.now();
      for (const u of universes) {
        const data = app.s.dmx.get(u);
        if (data && seen.get(u) !== data) {
          seen.set(u, data);
          frameBuf.fill(0);
          frameBuf.set(data.length > 512 ? data.slice(0, 512) : data);
          d.setFrame(u, frameBuf);
          stale = true;
        }
      }
      let looks: Float32Array | null = null;
      if (stale) {
        stale = false;
        d.decode();
        looks = d.looks();
        lastLooks = looks;
        dirty = true;
      } else looks = lastLooks;
      const strobing = looks ? anyStrobe(looks) : false;
      if (!dirty && !strobing) return;
      dirty = false;
      last = now;
      if (looks && yokes && headMeshes) {
        updateParts(looks, scene, yokes.instanceMatrix.array as Float32Array, headMeshes.instanceMatrix.array as Float32Array, hidden);
        yokes.instanceMatrix.needsUpdate = true;
        headMeshes.instanceMatrix.needsUpdate = true;
      }
      if (looks && beams) {
        const colors = beams.instanceColor!;
        updateBeams(looks, scene, beams.instanceMatrix.array as Float32Array, colors.array as Float32Array, now, hidden, camera.position);
        beams.instanceMatrix.needsUpdate = true;
        colors.needsUpdate = true;
      }
      renderer.render(three, camera);
      // Where the gizmo is on the screen (for the end-to-end test that drags it).
      const screen = (x: number, y: number, z: number) => {
        const q = new T.Vector3(x, y, z).project(camera);
        const r = canvas.getBoundingClientRect();
        return `${r.left + ((q.x + 1) / 2) * r.width},${r.top + ((1 - q.y) / 2) * r.height}`;
      };
      host.dataset.firstHead = scene.count ? screen(scene.positions[0] ?? 0, (scene.positions[1] ?? 0) - 0.15, scene.positions[2] ?? 0) : '';
      if (helper.visible) {
        host.dataset.gizmo = screen(pivot.position.x, pivot.position.y, pivot.position.z);
      } else delete host.dataset.gizmo;
      host.dataset.gizmoAxis = gizmo.axis ?? '';
      spent += performance.now() - t0;
      frames++;
      if (now - statsAt > 1000) {
        // CPU time per rendered frame (what the user guide quotes).
        host.dataset.frameMs = (spent / Math.max(1, frames)).toFixed(2);
        host.dataset.frames = String(frames);
        host.dataset.heads = String(scene.count);
        spent = 0;
        frames = 0;
        statsAt = now;
      }
    };
    let lastLooks: Float32Array | null = null;
    const STROBE = LOOK_FIELDS.indexOf('strobe_hz');
    const WIDTH = LOOK_FIELDS.length;
    const anyStrobe = (b: Float32Array) => {
      const n = b.length / WIDTH;
      for (let i = 0; i < n; i++) if ((b[i * WIDTH + STROBE] ?? 0) > 0) return true;
      return false;
    };
    raf = requestAnimationFrame(loop);
    ready = true;

    stop = () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      gizmo.detach();
      gizmo.dispose();
      orbit.dispose();
      for (const m of [...solids(), beams]) m?.dispose();
      for (const g of partGeos) g.dispose();
      coneGeo.dispose();
      bodyMat.dispose();
      beamMat.dispose();
      for (const c of [...floor.children]) (c as THREE_NS.Mesh).geometry?.dispose();
      floorMat.dispose();
      gridMat.dispose();
      renderer.dispose();
      canvas.remove();
      rebuild = paintSelection = attachGizmo = buildFloor = setPreset = undefined;
    };
  }

  // The scene lives only while the view is on.
  $effect(() => {
    const host = box;
    if (!host || quality === 'off' || failure) return undefined;
    let off = false;
    void start(host, () => off);
    return () => {
      off = true;
      stop?.();
      stop = undefined;
      ready = false;
    };
  });
  onMount(() => {
    dirty = true;
  });
  onDestroy(() => {
    // A drop still waiting for the engine: nothing is left to settle.
    clearTimeout(settleTimer);
    stop?.();
    decoder?.free();
    decoder = null;
  });
</script>

<div class="stage3d">
  <div class="bar" class:gone={bare}>
    <label>3D
      <select bind:value={quality} onchange={() => (failure = null)} aria-label="3D view quality">
        <option value="off">Off</option>
        <option value="low">Low (15 fps)</option>
        <option value="high">High (30 fps)</option>
      </select>
    </label>
    {#if quality !== 'off' && ready}
      <span class="sep"></span>
      {#each ['foh', 'top', 'side'] as const as p (p)}
        <button onclick={() => setPreset?.(p)}>{p === 'foh' ? 'FOH' : p === 'top' ? 'Top' : 'Side'}</button>
      {/each}
      {#if canPoint}
        <span class="sep"></span>
        <button class:active={pointing} aria-pressed={pointing} title="Select heads, then click the floor to point them there" onclick={() => (pointing = !pointing)}>Point</button>
      {/if}
      {#if editable && !touch}
        <span class="sep"></span>
        <button class:active={mode === 'translate'} onclick={() => (mode = 'translate')}>Move</button>
        <button class:active={mode === 'rotate'} onclick={() => (mode = 'rotate')}>Rotate</button>
      {/if}
    {/if}
  </div>
  <div class="canvas" bind:this={box}>
    {#if failure}
      <div class="notice">
        <p>{failure}</p>
        {#if onfallback}<button onclick={onfallback}>Use the 2D view</button>{/if}
      </div>
    {:else if quality === 'off'}
      <div class="notice">
        <p>The 3D view is off on this device.</p>
        <button onclick={() => (quality = isLow() ? 'low' : 'high')}>Turn it on</button>
      </div>
    {:else if heads.length === 0}
      <p class="empty">No fixture is placed on the stage yet.</p>
    {/if}
    <div class="selection" aria-live="polite">{#if selectedLabel}<span title={selectedLabel}>{selectedLabel}</span>{/if}</div>
  </div>
  {#if quality !== 'off' && !failure && !bare}
    <StageTools {selected} {editable} bind:snap {plan} />
  {/if}
</div>

<script lang="ts" module>
  /** A remote client turns it on at the low setting. */
  import { isRemoteClient as remote } from '../../lib/stage3d/quality';
  const isLow = () => remote();
</script>

<style>
  .stage3d { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .bar { display: flex; gap: 6px; align-items: center; flex-wrap: wrap; padding: 4px 6px; }
  .bar.gone { display: none; }
  .sep { width: 1px; align-self: stretch; background: var(--border); }
  .canvas { flex: 1; min-height: 0; position: relative; }
  .notice, .empty { position: absolute; inset: 0; display: grid; place-content: center; justify-items: center; gap: 8px; margin: 0; color: var(--muted); }
  .empty { pointer-events: none; }
  .selection { position: absolute; left: 8px; top: 8px; max-width: calc(100% - 16px); pointer-events: none; }
  .selection span { display: block; padding: 2px 8px; border-radius: 4px; background: var(--panel, rgba(0, 0, 0, 0.6)); border: 1px solid var(--border); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  button.active { outline: 2px solid var(--accent, currentColor); }
</style>
