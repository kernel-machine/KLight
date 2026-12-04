import { describe, expect, it } from 'vitest';
import { isLocalClient } from './localClient';

describe('local client', () => {
  const at = (hostname: string, protocol = 'http:') => isLocalClient({ hostname, protocol });

  it('is the loopback address or the desktop app', () => {
    expect(at('127.0.0.1')).toBe(true);
    expect(at('localhost')).toBe(true);
    expect(at('[::1]')).toBe(true);
    expect(at('tauri.localhost')).toBe(true);
    expect(at('', 'tauri:')).toBe(true);
  });

  it('is not a tablet on the network', () => {
    expect(at('192.168.1.20')).toBe(false);
    expect(at('klight.lan')).toBe(false);
    expect(isLocalClient(undefined)).toBe(false);
  });
});
