import { describe, expect, it } from 'vitest';
import { latestPerFrame } from './perFrame';

function frames() {
  const queued: (() => void)[] = [];
  return {
    nextFrame: (run: () => void) => queued.push(run),
    flush: () => queued.splice(0).forEach((run) => run()),
    count: () => queued.length,
  };
}

describe('latestPerFrame', () => {
  it('runs only the last task of each key, once per frame', () => {
    const f = frames();
    const send = latestPerFrame(f.nextFrame);
    const log: string[] = [];
    send('pan', () => log.push('pan 10'));
    send('pan', () => log.push('pan 20'));
    send('zoom', () => log.push('zoom 5'));
    expect(f.count()).toBe(1);
    expect(log).toEqual([]);
    f.flush();
    expect(log).toEqual(['pan 20', 'zoom 5']);
  });

  it('schedules a new frame for tasks given after one has run', () => {
    const f = frames();
    const send = latestPerFrame(f.nextFrame);
    const log: string[] = [];
    send('pan', () => log.push('a'));
    f.flush();
    send('pan', () => log.push('b'));
    expect(f.count()).toBe(1);
    f.flush();
    expect(log).toEqual(['a', 'b']);
  });
});
