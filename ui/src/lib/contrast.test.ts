import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { contrastRatio, DARK_INK, inkOn, LIGHT_INK, parseHex } from './contrast';

const css = readFileSync('src/app.css', 'utf8');
/** The colors a theme sets; the light one overrides the dark one. */
function tokens(selector: string): Record<string, string> {
  const start = css.indexOf(`${selector} {`);
  const block = css.slice(start, css.indexOf('}', start));
  return Object.fromEntries([...block.matchAll(/(--[\w-]+): (#[0-9a-f]{6});/g)].map((m) => [m[1]!, m[2]!]));
}
const dark = tokens(':root');
const themes = { dark, light: { ...dark, ...tokens(":root[data-theme='light']") } };

describe('inkOn', () => {
  it('writes dark on bright colors and white on deep ones', () => {
    expect(inkOn({ r: 255, g: 128, b: 0 })).toBe(DARK_INK);
    expect(inkOn({ r: 255, g: 255, b: 255 })).toBe(DARK_INK);
    expect(inkOn({ r: 0, g: 0, b: 255 })).toBe(LIGHT_INK);
    expect(inkOn({ r: 0, g: 0, b: 0 })).toBe(LIGHT_INK);
  });

  it('never falls below 4.3:1, the best the two inks can do on a mid grey', () => {
    for (let r = 0; r <= 255; r += 51)
      for (let g = 0; g <= 255; g += 51)
        for (let b = 0; b <= 255; b += 51)
          expect(contrastRatio({ r, g, b }, parseHex(inkOn({ r, g, b })))).toBeGreaterThanOrEqual(4.3);
  });
});

describe.each(Object.entries(themes))('%s theme', (_, t) => {
  const ratio = (a: string, b: string) => contrastRatio(parseHex(t[a]!), parseHex(t[b]!));

  it.each(['--accent', '--ok', '--warn', '--danger'])('text on a %s fill reads', (fill) => {
    expect(ratio('--on-fill', fill)).toBeGreaterThanOrEqual(4.5);
  });

  it.each(['--text', '--muted', '--accent-text', '--ok-text', '--warn-text', '--danger-text'])('%s reads on every surface', (ink) => {
    for (const surface of ['--bg', '--chassis', '--panel', '--panel-2']) expect(ratio(ink, surface), surface).toBeGreaterThanOrEqual(4.5);
  });

  it('the focus ring stands out from surfaces and from the accent', () => {
    for (const under of ['--bg', '--panel', '--panel-2', '--accent']) expect(ratio('--focus', under), under).toBeGreaterThanOrEqual(2.7);
  });
});
