// Which text reads on a color the user chose (a console button that is on).
// Only how the screen draws it: nothing here reaches the lights.

/** 0–255 per channel. */
export type Rgb = { r: number; g: number; b: number };

/** The two inks of the interface: `--on-fill` in app.css, and white. */
export const DARK_INK = '#0b1018';
export const LIGHT_INK = '#ffffff';

const luminance = ({ r, g, b }: Rgb): number => {
  const linear = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
};

/** WCAG contrast ratio, from 1 (the same) to 21 (black on white). */
export function contrastRatio(a: Rgb, b: Rgb): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** `#rrggbb` to channels. */
export function parseHex(hex: string): Rgb {
  const n = Number.parseInt(hex.slice(1), 16);
  return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 };
}

/** The ink that reads best on `fill`. */
export function inkOn(fill: Rgb): string {
  return contrastRatio(fill, parseHex(DARK_INK)) >= contrastRatio(fill, parseHex(LIGHT_INK)) ? DARK_INK : LIGHT_INK;
}
