// WebSocket client of the engine. The core is the only source of truth:
// this class only mirrors what the engine publishes and sends commands.

import type {
  ClientMessage,
  Command,
  Permission,
  RuntimeSnapshot,
  ServerMessage,
  Show,
  SystemStatus,
  ApiError,
  InputMessage,
  ProfileProbe,
} from './protocol';

export type ConnectionState = 'connecting' | 'connected' | 'disconnected';

export interface ClientState {
  connection: ConnectionState;
  permission: Permission | null;
  /** This client's id (the sandbox names its owner by it). */
  clientId: number | null;
  /** Show the stage in the visualizers even with a sandbox open (SPEC §8.5). */
  liveView: boolean;
  show: Show | null;
  runtime: RuntimeSnapshot | null;
  status: SystemStatus | null;
  dmx: Map<number, number[]>;
  /** What the layers below give each channel fader of the console, 0..1. */
  faderLevels: Map<number, number>;
  /** Number of sequence gaps detected (each triggers a resync). */
  resyncs: number;
}

export interface SocketLike {
  send(data: string): void;
  close(): void;
  onopen: ((ev: unknown) => void) | null;
  onclose: ((ev: unknown) => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onerror: ((ev: unknown) => void) | null;
}

export type SocketFactory = (url: string) => SocketLike;

export class CommandFailed extends Error {
  constructor(
    public readonly error: ApiError,
    message?: string,
  ) {
    super(message ?? describeError(error));
  }
}

export function describeError(e: ApiError): string {
  switch (e.kind) {
    case 'command': {
      const c = e.error;
      switch (c.type) {
        case 'not_found':
          return `${c.what} not found`;
        case 'invalid_value':
          return `Invalid value: ${c.reason}`;
        case 'address_conflicts':
          return `Address conflict: ${c.conflicts
            .map((x) => `fixtures ${x.first} and ${x.second} at ${x.address}`)
            .join(', ')}`;
        case 'patch':
          return `Patch error: ${JSON.stringify(c.error)}`;
        case 'show_mode_locked':
          return 'Show mode: structural edits are locked';
        case 'bad_pin':
          return 'Wrong PIN';
        case 'sandbox_open':
          return 'A sandbox is open: Design mode is not available';
        case 'sandbox_read_only':
          return `${c.what} is playing on the lights: it is read-only in the sandbox`;
        case 'sandbox_unavailable':
          return `Not available in the sandbox: ${c.what}`;
        case 'sandbox_blocked':
          return `The sandbox changes what is playing on stage: ${c.functions.join(', ')}. Stop it on the live, then commit.`;
        default:
          return c.type.replace(/_/g, ' ');
      }
    }
    case 'malformed':
      return `Malformed message: ${e.reason}`;
    case 'busy':
      return 'The engine is not reachable or busy';
    case 'sandbox':
      return `Sandbox: ${e.reason}`;
    case 'forbidden':
      return 'Not permitted for this client';
    default:
      return e.kind;
  }
}

/** MIDI learn ended without a control being moved (cancelled, timed out, disconnected). */
export class LearnCancelled extends Error {
  constructor(readonly reason: 'cancelled' | 'timeout' | 'disconnected') {
    super(reason === 'timeout' ? 'No control was moved' : reason === 'disconnected' ? 'Connection lost' : 'MIDI learn cancelled');
  }
}

/**
 * How long a command waits for its answer. The engine answers each one; one
 * that never comes (lost when a sandbox closed, or by a fault) must not hang
 * the caller, nor the edits an editor queued after it.
 */
export const COMMAND_TIMEOUT_MS = 15_000;

/**
 * How long a sandbox request waits. A commit waits for the sandbox to hand
 * over its edits and then for the live (up to 14 s in the engine), and opening
 * one waits for a copy of the live: well past that, so that a slow answer is
 * never taken for a lost one.
 */
export const SANDBOX_REQUEST_TIMEOUT_MS = 30_000;

/** The engine did not answer a command in time. */
const NO_ANSWER = 'The engine did not answer: the change may not have been made';

/** How long MIDI learn waits for a control by default. */
export const LEARN_TIMEOUT_MS = 30_000;

interface LearnWaiter {
  resolve: (l: { device: string; message: InputMessage }) => void;
  reject: (e: LearnCancelled) => void;
}

interface Pending {
  resolve: (warnings: string[]) => void;
  reject: (e: CommandFailed) => void;
}

export class EngineClient {
  state: ClientState = {
    connection: 'disconnected',
    permission: null,
    clientId: null,
    liveView: false,
    show: null,
    runtime: null,
    status: null,
    dmx: new Map(),
    faderLevels: new Map(),
    resyncs: 0,
  };
  private socket: SocketLike | null = null;
  private lastSeq = 0;
  private nextId = 1;
  private pending = new Map<number, Pending>();
  private listeners = new Set<(s: ClientState) => void>();
  private learnWaiters: LearnWaiter[] = [];
  /** Version of the show we hold (from snapshots and show updates). */
  private showSeq = 0;
  /** Acknowledged commands waiting for the show version that includes them. */
  private awaitingShow: Array<{ seq: number; resolve: () => void }> = [];
  private retryMs = 250;
  private closed = false;
  /** Told of the errors no request is waiting for. */
  onProblem: ((e: ApiError) => void) | null = null;
  private dmxSubscription: number[] = [];
  private dmxWatchers = new Map<number, number>();
  /** The rate each watcher asked for (null: every frame). */
  private dmxRates = new Set<{ hz: number | null }>();

  constructor(
    private readonly url: string,
    private readonly factory: SocketFactory,
    private readonly token: string | null = null,
    private readonly scheduler: (f: () => void, ms: number) => void = (f, ms) => {
      setTimeout(f, ms);
    },
  ) {}

  subscribe(f: (s: ClientState) => void): () => void {
    this.listeners.add(f);
    f(this.state);
    return () => this.listeners.delete(f);
  }

  private emit() {
    this.state = { ...this.state };
    for (const l of this.listeners) l(this.state);
  }

  connect() {
    this.closed = false;
    this.state.connection = 'connecting';
    this.emit();
    const s = this.factory(this.url);
    this.socket = s;
    s.onopen = () => {
      this.retryMs = 250;
      this.lastSeq = 0;
      this.raw({ type: 'hello', name: 'klight-ui', token: this.token });
    };
    s.onmessage = (ev) => {
      if (typeof ev.data !== 'string') return;
      let msg: ServerMessage;
      try {
        msg = JSON.parse(ev.data) as ServerMessage;
      } catch {
        return;
      }
      this.handle(msg);
    };
    s.onclose = () => {
      this.socket = null;
      this.state.connection = 'disconnected';
      this.state.permission = null;
      for (const p of this.pending.values()) p.reject(new CommandFailed({ kind: 'busy' }));
      this.pending.clear();
      for (const w of this.learnWaiters.splice(0)) w.reject(new LearnCancelled('disconnected'));
      this.emit();
      if (!this.closed) {
        this.scheduler(() => this.connect(), this.retryMs);
        this.retryMs = Math.min(this.retryMs * 2, 5000);
      }
    };
    s.onerror = () => {
      /* onclose follows */
    };
  }

  close() {
    this.closed = true;
    this.socket?.close();
  }

  /** A key of this keyboard pressed or released: the core maps it (SPEC §10.4). */
  keyIn(code: string, mods: { ctrl: boolean; shift: boolean; alt: boolean }, down: boolean) {
    this.raw({ type: 'key_in', code, ...mods, down });
  }

  /** Profile wizard: shows `probe` on a controller and pauses its normal LED
   * feedback. The engine builds the bytes; rejects with the reason it refused. */
  profileProbe(device: string, probe: ProfileProbe): Promise<void> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      if (!this.socket || this.state.connection !== 'connected') {
        reject(new CommandFailed({ kind: 'busy' }));
        return;
      }
      this.track(id, { resolve: () => resolve(), reject });
      this.raw({ type: 'profile_probe', id, device, probe });
    });
  }

  /** The wizard is done with the controller: its LEDs are brought up to date. */
  profileProbeEnd(device: string) {
    this.raw({ type: 'profile_probe_end', device });
  }

  /** Waits for the answer to `id`, rejecting it after `timeoutMs`. */
  private track(id: number, p: Pending, timeoutMs = COMMAND_TIMEOUT_MS) {
    this.pending.set(id, p);
    this.scheduler(() => {
      if (this.pending.get(id) !== p) return; // answered (or the connection dropped)
      this.pending.delete(id);
      p.reject(new CommandFailed({ kind: 'busy' }, NO_ANSWER));
    }, timeoutMs);
  }

  private raw(m: ClientMessage) {
    this.socket?.send(JSON.stringify(m));
  }

  /** Handles one server message (public for tests). */
  handle(msg: ServerMessage) {
    if (msg.type === 'welcome') {
      this.state.connection = 'connected';
      this.state.permission = msg.permission;
      this.state.clientId = msg.client;
      if (this.dmxSubscription.length) this.sendDmxSubscription();
      if (this.followingSandbox) this.raw({ type: 'follow_sandbox', follow: true });
      this.emit();
      return;
    }
    // Gap detection: any missing seq means we lost something → resync.
    const seq = msg.seq;
    const gap = this.lastSeq !== 0 && seq !== this.lastSeq + 1 && msg.type !== 'snapshot';
    this.lastSeq = seq;
    if (gap) {
      this.state.resyncs += 1;
      this.raw({ type: 'request_snapshot' });
    }
    switch (msg.type) {
      case 'snapshot':
        this.showSeq = Math.max(this.showSeq, msg.show_seq);
        this.state.show = msg.show;
        this.state.runtime = msg.runtime;
        this.state.status = msg.status;
        break;
      case 'show_changed':
        this.showSeq = Math.max(this.showSeq, msg.show_seq);
        this.state.show = msg.show;
        break;
      case 'runtime':
        this.state.runtime = msg.runtime;
        break;
      case 'status':
        this.state.status = msg.status;
        break;
      case 'dmx':
        this.state.dmx.set(msg.universe, msg.data);
        break;
      case 'fader_levels':
        this.state.faderLevels = new Map(msg.levels.map((f) => [f.widget, f.level]));
        break;
      case 'ack': {
        const p = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (!p) return;
        // Resolve only once our show includes the change: callers can then
        // compute the next id or address from an up-to-date show.
        this.whenShowAt(msg.show_seq, () => p.resolve(msg.warnings));
        return;
      }
      case 'error': {
        if (msg.id !== null) {
          const p = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          p?.reject(new CommandFailed(msg.error));
        } else {
          this.onProblem?.(msg.error);
        }
        return;
      }
      case 'learned': {
        const w = this.learnWaiters.shift();
        w?.resolve({ device: msg.device, message: msg.message });
        return;
      }
      default:
        return;
    }
    this.emit();
    this.flushAwaiting();
  }

  private whenShowAt(seq: number, resolve: () => void) {
    if (seq <= this.showSeq) {
      resolve();
      return;
    }
    const entry = { seq, resolve };
    this.awaitingShow.push(entry);
    // Safety net: never hang a caller if an update is lost.
    this.scheduler(() => {
      const i = this.awaitingShow.indexOf(entry);
      if (i >= 0) {
        this.awaitingShow.splice(i, 1);
        resolve();
      }
    }, 2000);
  }

  private flushAwaiting() {
    if (!this.awaitingShow.length) return;
    const ready = this.awaitingShow.filter((a) => a.seq <= this.showSeq);
    this.awaitingShow = this.awaitingShow.filter((a) => a.seq > this.showSeq);
    for (const a of ready) a.resolve();
  }

  /** Sends a command; resolves with warnings, rejects with a typed error. */
  command(command: Command): Promise<string[]> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      if (!this.socket || this.state.connection !== 'connected') {
        reject(new CommandFailed({ kind: 'busy' }));
        return;
      }
      this.track(id, { resolve, reject });
      this.raw({ type: 'command', id, command });
    });
  }

  /**
   * Streams the DMX output of some universes until the returned function is
   * called. Several components can watch at the same time (monitor, scene
   * preview, channel desk): the engine receives the union, at the fastest
   * rate asked for. `maxRateHz` limits the frames per second sent to this
   * client (the 3D view on a remote one); without it every frame is sent.
   */
  watchDmx(universes: number[], maxRateHz?: number): () => void {
    const rate = { hz: maxRateHz ?? null };
    this.dmxRates.add(rate);
    for (const u of universes) this.dmxWatchers.set(u, (this.dmxWatchers.get(u) ?? 0) + 1);
    this.sendDmxSubscription();
    let done = false;
    return () => {
      if (done) return;
      done = true;
      this.dmxRates.delete(rate);
      for (const u of universes) {
        const n = (this.dmxWatchers.get(u) ?? 1) - 1;
        if (n <= 0) this.dmxWatchers.delete(u);
        else this.dmxWatchers.set(u, n);
      }
      this.sendDmxSubscription();
    };
  }

  private sendDmxSubscription() {
    this.dmxSubscription = [...this.dmxWatchers.keys()].sort((a, b) => a - b);
    // The fastest rate asked for; one watcher that wants every frame wins.
    const rates = [...this.dmxRates];
    const limited = rates.length > 0 && rates.every((r) => r.hz !== null);
    const max_rate_hz = limited ? Math.max(...rates.map((r) => r.hz as number)) : null;
    this.raw({ type: 'subscribe_dmx', universes: this.dmxSubscription, max_rate_hz, live: this.state.liveView });
  }

  /**
   * Chooses what the visualizers show while this client has a sandbox open:
   * the sandbox (default) or what goes on stage (SPEC §8.5).
   */
  setLiveView(live: boolean) {
    if (this.state.liveView === live) return;
    this.state.liveView = live;
    if (this.dmxSubscription.length) this.sendDmxSubscription();
    this.emit();
  }

  private followingSandbox = false;

  /**
   * For a viewer of its own (the monitor window of the desktop app): see the
   * sandbox of whoever has one open, as that client does (SPEC §8.5). Kept
   * across reconnections.
   */
  followSandbox(follow = true) {
    this.followingSandbox = follow;
    // Before the welcome the socket may still be connecting, and a browser
    // WebSocket throws on `send` then: the welcome sends it.
    if (this.state.connection === 'connected') this.raw({ type: 'follow_sandbox', follow });
  }

  /** A request about the sandbox, answered by an `ack` or an `error` (SPEC §8.5). */
  private request(make: (id: number) => ClientMessage): Promise<void> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      if (!this.socket || this.state.connection !== 'connected') {
        reject(new CommandFailed({ kind: 'busy' }));
        return;
      }
      this.track(id, { resolve: () => resolve(), reject }, SANDBOX_REQUEST_TIMEOUT_MS);
      this.raw(make(id));
    });
  }

  /** Opens the sandbox; the PIN is needed from a remote client when the show has one. */
  sandboxEnter(pin: string | null = null): Promise<void> {
    return this.request((id) => ({ type: 'sandbox_enter', pin, id }));
  }

  /** Hands the sandbox over to the live as one undo step; refused, naming them, while a changed function plays. */
  sandboxCommit(): Promise<void> {
    return this.request((id) => ({ type: 'sandbox_commit', id }));
  }

  sandboxDiscard(): Promise<void> {
    return this.request((id) => ({ type: 'sandbox_discard', id }));
  }

  /** Takes over a sandbox whose owner went away (a reloaded page). */
  sandboxTakeOver(): Promise<void> {
    return this.request((id) => ({ type: 'sandbox_take_over', id }));
  }

  /** Reopens the sandbox that was open when the engine stopped. */
  sandboxRestore(): Promise<void> {
    return this.request((id) => ({ type: 'sandbox_restore', id }));
  }

  sandboxDismissRestore() {
    this.raw({ type: 'sandbox_dismiss_restore' });
  }

  /** The learn was confirmed or cancelled: a control the sandbox held back is let go (SPEC §8.5). */
  learnEnd() {
    this.raw({ type: 'midi_learn_end' });
  }

  /**
   * Resolves with the next control moved on any controller. Rejects with
   * `LearnCancelled` when `signal` aborts, after `timeoutMs`, or when the
   * connection drops, so a caller never waits forever.
   */
  learn(opts: { signal?: AbortSignal; timeoutMs?: number } = {}): Promise<{ device: string; message: InputMessage }> {
    return new Promise((resolve, reject) => {
      const stop = (reason: LearnCancelled['reason']) => {
        const i = this.learnWaiters.indexOf(waiter);
        if (i < 0) return; // already answered
        this.learnWaiters.splice(i, 1);
        reject(new LearnCancelled(reason));
      };
      const waiter: LearnWaiter = { resolve, reject };
      if (opts.signal?.aborted) {
        reject(new LearnCancelled('cancelled'));
        return;
      }
      this.learnWaiters.push(waiter);
      opts.signal?.addEventListener('abort', () => stop('cancelled'), { once: true });
      this.scheduler(() => stop('timeout'), opts.timeoutMs ?? LEARN_TIMEOUT_MS);
      this.raw({ type: 'midi_learn' });
    });
  }
}

export function defaultUrl(loc: { protocol: string; host: string } | undefined): string {
  // Inside Tauri (or file://) the engine runs locally.
  if (!loc || !loc.host || loc.protocol === 'tauri:' || loc.protocol === 'file:') {
    return 'ws://127.0.0.1:9400/ws';
  }
  return `${loc.protocol === 'https:' ? 'wss' : 'ws'}://${loc.host}/ws`;
}
