import { describe, expect, it } from 'vitest';
import { previewTurns, SINGLE_SHOT_REST } from './previewTurns';

describe('previewTurns', () => {
  it('runs on for a loop and a ping-pong', () => {
    expect(previewTurns(5000, 1000, 'Loop')).toBe(5);
    expect(previewTurns(5000, 1000, 'PingPong')).toBe(5);
  });
  it('rests a single shot at its end, then starts again', () => {
    expect(previewTurns(500, 1000, 'SingleShot')).toBe(0.5);
    expect(previewTurns(1200, 1000, 'SingleShot')).toBeGreaterThan(1);
    expect(previewTurns(1000 * (1 + SINGLE_SHOT_REST), 1000, 'SingleShot')).toBe(0);
  });
  it('is still without a period', () => {
    expect(previewTurns(5000, 0, 'Loop')).toBe(0);
  });
});
