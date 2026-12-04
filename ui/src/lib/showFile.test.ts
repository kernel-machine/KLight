import { describe, expect, it } from 'vitest';
import { importedShowName, showFileName } from './showFile';

describe('show file names', () => {
  it('saves a show as .klight', () => {
    expect(showFileName('Friday gig')).toBe('Friday gig.klight');
    expect(showFileName('a/b:c')).toBe('a_b_c.klight');
    expect(showFileName('  ')).toBe('show.klight');
  });

  it('imports under the show extension, whatever the old one was', () => {
    expect(importedShowName('event.klight.json')).toBe('event.klight');
    expect(importedShowName('event.json')).toBe('event.klight');
    expect(importedShowName('event.KLIGHT')).toBe('event.klight');
    expect(importedShowName('event')).toBe('event.klight');
    expect(importedShowName('.json')).toBe('show.klight');
  });
});
