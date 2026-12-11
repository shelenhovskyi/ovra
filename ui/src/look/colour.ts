// Colour arithmetic for the theme checks (WCAG 2 contrast, colour-blind
// simulation, CIE L*a*b*): shared by theme.test.ts, which guards the
// built-in themes, and by Settings > Themes, which checks a person's own.

export type Rgba = [number, number, number, number];

/** `#rgb`, `#rrggbb` or `rgba(r, g, b, a)`; null for anything else. */
export function parseColour(value: string | undefined): Rgba | null {
  const v = value?.trim().toLowerCase();
  if (!v) return null;
  if (/^#[0-9a-f]{3}$/.test(v)) return [1, 2, 3].map((i) => parseInt(`${v[i]}${v[i]}`, 16)).concat(1) as Rgba;
  if (/^#[0-9a-f]{6}$/.test(v)) return [1, 3, 5].map((i) => parseInt(v.slice(i, i + 2), 16)).concat(1) as Rgba;
  const m = v.match(/^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*(0|1|0?\.\d+|1\.0+)\s*)?\)$/);
  if (!m) return null;
  const [r, g, b] = [m[1], m[2], m[3]].map(Number) as [number, number, number];
  if (r > 255 || g > 255 || b > 255) return null;
  return [r, g, b, m[4] === undefined ? 1 : Number(m[4])];
}

/** Like `parseColour`, but throws on what is not a colour. */
export function parse(value: string | undefined): Rgba {
  const c = parseColour(value);
  if (!c) throw new Error(`not a colour: ${value}`);
  return c;
}

const hex2 = (n: number) =>
  Math.round(Math.min(255, Math.max(0, n)))
    .toString(16)
    .padStart(2, "0");

/** `#rrggbb` of an opaque colour. */
export function toHex([r, g, b]: Rgba): string {
  return `#${hex2(r)}${hex2(g)}${hex2(b)}`;
}

/** `rgba(r, g, b, a)` with `alpha` in place of the colour's own. */
export function withAlpha([r, g, b]: Rgba, alpha: number): string {
  return `rgba(${Math.round(r)}, ${Math.round(g)}, ${Math.round(b)}, ${Math.round(alpha * 1000) / 1000})`;
}

const channel = (c: number) => (c / 255 <= 0.03928 ? c / 255 / 12.92 : ((c / 255 + 0.055) / 1.055) ** 2.4);
const luminance = ([r, g, b]: Rgba) => 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
const mixOne = (top: number, under: number, alpha: number) => top * alpha + under * (1 - alpha);

/** `top` laid over the opaque `under`. */
export const over = ([r, g, b, a]: Rgba, [R, G, B]: Rgba): Rgba => [
  mixOne(r, R, a),
  mixOne(g, G, a),
  mixOne(b, B, a),
  1,
];

/** `share` of `a` and the rest of `b`, opaque. */
const mix = (a: Rgba, b: Rgba, share: number): Rgba => over([a[0], a[1], a[2], share], b);

/** WCAG 2 contrast ratio, 1 to 21. */
export function ratio(a: Rgba, b: Rgba): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

// Colour vision deficiencies (Machado, Oliveira and Fernandes 2009, severity 1), in linear RGB.
export const CVD: Record<string, number[][] | null> = {
  normal: null,
  protan: [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
  ],
  deutan: [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.01182, 0.04294, 0.968881],
  ],
  tritan: [
    [1.255528, -0.076749, -0.178779],
    [-0.078411, 0.930809, 0.147602],
    [0.004733, 0.691367, 0.3039],
  ],
};
const unlinear = (l: number) => 255 * (l <= 0.0031308 ? 12.92 * l : 1.055 * l ** (1 / 2.4) - 0.055);

/** How `colour` looks to an eye with the deficiency `m` (null: as it is). */
export function simulate(colour: Rgba, m: number[][] | null): Rgba {
  if (!m) return colour;
  const lin = colour.slice(0, 3).map(channel);
  const mixed = (row: number[]) => row.reduce((sum, k, i) => sum + k * (lin[i] ?? 0), 0);
  const out = m.map((row) => unlinear(Math.min(1, Math.max(0, mixed(row)))));
  return [out[0] ?? 0, out[1] ?? 0, out[2] ?? 0, 1];
}

/** CIE L*a*b* (D65). */
function lab(colour: Rgba): [number, number, number] {
  const [r, g, b] = colour.slice(0, 3).map(channel) as [number, number, number];
  const f = (t: number) => (t > 0.008856 ? Math.cbrt(t) : 7.787 * t + 16 / 116);
  const x = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
  const y = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
  const z = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
  return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
}
export const lightness = (colour: Rgba) => lab(colour)[0];
export const deltaE = (a: Rgba, b: Rgba) => Math.hypot(...lab(a).map((v, i) => v - (lab(b)[i] ?? 0)));

/**
 * `colour` at its own OKLab lightness with `chroma` in `hue` (degrees), as
 * CSS draws `oklch(from colour l chroma hue)`: a project card's tint.
 */
export function tint(colour: Rgba, chroma: number, hue: number): Rgba {
  const [r, g, b] = colour.slice(0, 3).map(channel) as [number, number, number];
  const l0 = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m0 = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s0 = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const L = 0.2104542553 * l0 + 0.793617785 * m0 - 0.0040720468 * s0;
  const [A, B] = [chroma * Math.cos((hue * Math.PI) / 180), chroma * Math.sin((hue * Math.PI) / 180)];
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3;
  const m = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3;
  const s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3;
  const out = [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ].map((v) => unlinear(Math.min(1, Math.max(0, v))));
  return [out[0] ?? 0, out[1] ?? 0, out[2] ?? 0, colour[3]];
}

const WHITE: Rgba = [255, 255, 255, 1];
const BLACK: Rgba = [0, 0, 0, 1];

/**
 * The colour nearest `colour` (mixed toward white when `lighter`, else
 * black) for which `ok` holds; the colour itself when it already does, and
 * the far end when nothing between does.
 */
export function nudge(colour: Rgba, lighter: boolean, ok: (c: Rgba) => boolean): Rgba {
  if (ok(colour)) return colour;
  const end = lighter ? WHITE : BLACK;
  let [lo, hi] = [0, 1];
  if (!ok(mix(end, colour, 1))) return mix(end, colour, 1);
  for (let i = 0; i < 20; i++) {
    const mid = (lo + hi) / 2;
    if (ok(mix(end, colour, mid))) hi = mid;
    else lo = mid;
  }
  return mix(end, colour, hi);
}
