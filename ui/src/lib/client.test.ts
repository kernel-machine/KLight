import { describe, expect, it } from 'vitest';
import { EngineClient, LearnCancelled, defaultUrl, type SocketLike } from './client';
import type { ServerMessage } from './protocol';

class FakeSocket implements SocketLike {
  sent: unknown[] = [];
  onopen: ((ev: unknown) => void) | null = null;
  onclose: ((ev: unknown) => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  send(data: string) {
    this.sent.push(JSON.parse(data));
  }
  close() {
    this.onclose?.({});
  }
  push(m: ServerMessage) {
    this.onmessage?.({ data: JSON.stringify(m) });
  }
}

function setup() {
  const sockets: FakeSocket[] = [];
  const scheduled: Array<() => void> = [];
  const c = new EngineClient(
    'ws://x/ws',
    () => {
      const s = new FakeSocket();
      sockets.push(s);
      return s;
    },
    'tok',
    (f) => scheduled.push(f),
  );
  c.connect();
  const s = sockets[0]!;
  s.onopen?.({});
  s.push({ type: 'welcome', client: 1, permission: 'full', protocol: 1, server: 'test' });
  return { c, s, sockets, scheduled };
}

describe('EngineClient', () => {
  it('sends hello with token and becomes connected', () => {
    const { c, s } = setup();
    expect(s.sent[0]).toEqual({ type: 'hello', name: 'klight-ui', token: 'tok' });
    expect(c.state.connection).toBe('connected');
  });

  it('resolves commands on ack and rejects on error', async () => {
    const { c, s } = setup();
    const ok = c.command({ type: 'set_blackout', on: true });
    const bad = c.command({ type: 'start_function', id: 9 });
    s.push({ type: 'ack', seq: 1, id: 1, warnings: ['w'], show_seq: 0 });
    s.push({ type: 'error', seq: 2, id: 2, error: { kind: 'command', error: { type: 'not_found', what: 'function 9' } } });
    await expect(ok).resolves.toEqual(['w']);
    await expect(bad).rejects.toThrow('function 9 not found');
  });

  it('sends a probe, never bytes, and hears back whether the engine showed it', async () => {
    const { c, s } = setup();
    const message = { type: 'midi_note', channel: 0, note: 11 } as const;
    const ok = c.profileProbe('Pad', { type: 'value', message, value: 5 });
    const bad = c.profileProbe('Pad', { type: 'value', message, value: 200 });
    expect(s.sent.slice(1, 3)).toEqual([
      { type: 'profile_probe', id: 1, device: 'Pad', probe: { type: 'value', message, value: 5 } },
      { type: 'profile_probe', id: 2, device: 'Pad', probe: { type: 'value', message, value: 200 } },
    ]);
    s.push({ type: 'ack', seq: 1, id: 1, warnings: [], show_seq: 0 });
    s.push({ type: 'error', seq: 2, id: 2, error: { kind: 'malformed', reason: 'value 200 is over 127' } });
    await expect(ok).resolves.toBeUndefined();
    await expect(bad).rejects.toThrow('value 200 is over 127');
  });

  it('keeps the levels the core sends for the channel faders', () => {
    const { c, s } = setup();
    expect(c.state.faderLevels.size).toBe(0);
    let seen: number | undefined;
    c.subscribe((x) => (seen = x.faderLevels.get(4)));
    s.push({ type: 'fader_levels', seq: 1, levels: [{ widget: 4, level: 0.25 }, { widget: 5, level: 1 }] });
    expect(seen).toBe(0.25);
    s.push({ type: 'fader_levels', seq: 2, levels: [{ widget: 5, level: 0.5 }] });
    // The whole list each time: a fader that is gone is forgotten.
    expect([...c.state.faderLevels]).toEqual([[5, 0.5]]);
  });

  it('requests a snapshot when a sequence gap is detected', () => {
    const { c, s } = setup();
    s.push({ type: 'pong', seq: 1 });
    s.push({ type: 'pong', seq: 5 });
    expect(c.state.resyncs).toBe(1);
    expect(s.sent.at(-1)).toEqual({ type: 'request_snapshot' });
  });

  it('reconnects with backoff after the socket closes', () => {
    const { c, s, sockets, scheduled } = setup();
    s.close();
    expect(c.state.connection).toBe('disconnected');
    expect(scheduled.length).toBe(1);
    scheduled[0]!();
    expect(sockets.length).toBe(2);
  });

  it('builds the websocket URL', () => {
    expect(defaultUrl({ protocol: 'http:', host: 'tablet:9400' })).toBe('ws://tablet:9400/ws');
    expect(defaultUrl({ protocol: 'tauri:', host: 'localhost' })).toBe('ws://127.0.0.1:9400/ws');
  });

  it('resolves an edit only after the show that contains it arrived', async () => {
    const { c, s } = setup();
    let done = false;
    const p = c.command({ type: 'set_show_name', name: 'x' }).then(() => (done = true));
    s.push({ type: 'ack', seq: 1, id: 1, warnings: [], show_seq: 5 });
    await Promise.resolve();
    expect(done).toBe(false);
    s.push({ type: 'show_changed', seq: 2, show_seq: 5, show: { name: 'x' } as never });
    await p;
    expect(done).toBe(true);
  });

  it('asks for the fastest rate of the watchers, and every frame if one wants it', () => {
    const { c, s } = setup();
    const a = c.watchDmx([1], 15);
    expect(s.sent.at(-1)).toEqual({ type: 'subscribe_dmx', universes: [1], max_rate_hz: 15 });
    const b = c.watchDmx([1], 30);
    expect(s.sent.at(-1)).toEqual({ type: 'subscribe_dmx', universes: [1], max_rate_hz: 30 });
    const all = c.watchDmx([2]);
    expect(s.sent.at(-1)).toEqual({ type: 'subscribe_dmx', universes: [1, 2], max_rate_hz: null });
    all();
    b();
    expect(s.sent.at(-1)).toEqual({ type: 'subscribe_dmx', universes: [1], max_rate_hz: 15 });
    a();
  });

  it('merges DMX watchers', () => {
    const { c, s } = setup();
    const a = c.watchDmx([1]);
    const b = c.watchDmx([1, 2]);
    expect(s.sent.at(-1)).toEqual({ type: 'subscribe_dmx', universes: [1, 2], max_rate_hz: null });
    b();
    expect(s.sent.at(-1)).toEqual({ type: 'subscribe_dmx', universes: [1], max_rate_hz: null });
    a();
    expect(s.sent.at(-1)).toEqual({ type: 'subscribe_dmx', universes: [], max_rate_hz: null });
  });

  // Regression: learn waited forever if no control was moved, leaving every
  // MIDI learn button disabled until the page was reloaded.
  it('MIDI learn can be cancelled, times out and ends on disconnect', async () => {
    const { c, s, scheduled } = setup();
    const ctl = new AbortController();
    const cancelled = c.learn({ signal: ctl.signal });
    ctl.abort();
    await expect(cancelled).rejects.toBeInstanceOf(LearnCancelled);

    const timedOut = c.learn({ timeoutMs: 10 });
    scheduled.at(-1)!();
    await expect(timedOut).rejects.toMatchObject({ reason: 'timeout' });

    const dropped = c.learn();
    s.close();
    await expect(dropped).rejects.toMatchObject({ reason: 'disconnected' });
  });

  it('MIDI learn resolves with the control moved', async () => {
    const { c, s, scheduled } = setup();
    const p = c.learn();
    expect(s.sent.at(-1)).toEqual({ type: 'midi_learn' });
    const message = { type: 'midi_note', channel: 0, note: 36 } as const;
    s.push({ type: 'learned', seq: 1, device: 'pad', message });
    await expect(p).resolves.toEqual({ device: 'pad', message });
    // The timeout firing later changes nothing.
    scheduled.at(-1)!();
  });
});
