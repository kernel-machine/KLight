// Switching the pattern of a matrix keeps the colors the person chose: the
// main color goes to the main color of the new pattern and the second one
// (background, or the other end of a gradient) to its second. Editor
// convenience only: what the effect does with them is the core's.
import type { Color, MatrixAlgorithm, MatrixControls } from './protocol';

type Colors = { main?: Color; second?: Color };

const colorsOf = (a: MatrixAlgorithm): Colors => {
  const o = a as Record<string, unknown>;
  const main = (o.color ?? o.from) as Color | undefined;
  const second = (o.background ?? o.to) as Color | undefined;
  return { main, second };
};

const same = (a: Color, b: Color) => a.r === b.r && a.g === b.g && a.b === b.b;

/**
 * `next` (a pattern with its default colors) wearing the colors of `old`. On
 * the dimmer only the brightness of a color counts, and the default colors are
 * all at full: a second one that `old` does not have is dark, or the pattern
 * would be the same level everywhere. On the color, a default second color
 * equal to the main one of `old` gives way to the default main color, for the
 * same reason.
 */
export function carryColors(old: MatrixAlgorithm, next: MatrixAlgorithm, controls: MatrixControls = 'color'): MatrixAlgorithm {
  const { main, second } = colorsOf(old);
  const o = { ...next } as Record<string, unknown>;
  const mainKey = 'color' in o ? 'color' : 'from' in o ? 'from' : null;
  const secondKey = 'background' in o ? 'background' : 'to' in o ? 'to' : null;
  if (mainKey && main) o[mainKey] = { ...main };
  if (secondKey && second) o[secondKey] = { ...second };
  else if (secondKey && controls === 'dimmer') o[secondKey] = { r: 0, g: 0, b: 0 };
  else if (mainKey && secondKey && main && same(main, o[secondKey] as Color)) o[secondKey] = { ...colorsOf(next).main };
  return o as MatrixAlgorithm;
}
