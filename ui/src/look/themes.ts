// Themes are data: a set of token values for the dark and the light scheme
// plus a few shared choices (corners, density, fonts, text size), laid over
// Paper, the look in shell/theme.css. Nothing in a theme is code, so a theme
// from a file or an agent changes only how Ovra looks.

import { nudge, over, parse, parseColour, type Rgba, ratio, withAlpha } from "./colour";

export type Scheme = "dark" | "light";
export type Colours = Record<string, string>;
export type Density = "compact" | "regular" | "roomy";

export type Theme = {
  id: string;
  name: string;
  /** A built-in theme whose values fill what this one leaves out; Paper when absent. */
  base?: string;
  dark: Colours;
  light: Colours;
  /** The corner radius of buttons and fields in px; the other radii follow. */
  radius?: number;
  density?: Density;
  /** `system`, `serif`, `rounded`, `mono` or a font family installed on the computer. */
  font?: string;
  /** `system` or a monospace family installed on the computer. */
  codeFont?: string;
  /** Text size in percent of the person's own, 85 to 125. */
  textSize?: number;
};

/** Paper's colours, the same as shell/theme.css (theme.test.ts keeps them equal). */
export const PAPER: Record<Scheme, Colours> = {
  dark: {
    page: "#121110",
    s0: "#161514",
    s1: "#1b1a18",
    s2: "#201f1d",
    s3: "#2a2926",
    s4: "#34322f",
    scrim: "rgba(10, 9, 8, 0.64)",
    text: "#edebe7",
    "text-2": "#aaa59e",
    "text-3": "#79756e",
    accent: "#8a9cff",
    "accent-soft": "rgba(138, 156, 255, 0.14)",
    "accent-ink": "#0c1236",
    warn: "#f5c27a",
    "warn-soft": "rgba(245, 194, 122, 0.13)",
    ok: "#6fe3d6",
    "ok-soft": "rgba(111, 227, 214, 0.12)",
    "danger-soft": "rgba(255, 107, 152, 0.13)",
    danger: "#ff6b98",
    "waits-fill": "#f5c27a",
    btn: "#2a2926",
    "btn-h": "#34322f",
    sel: "#2b2a27",
    "sel-focus": "rgba(138, 156, 255, 0.16)",
    separator: "rgba(255, 245, 230, 0.09)",
    "ctl-edge": "rgba(255, 245, 230, 0.4)",
    "seg-track": "rgba(255, 245, 230, 0.07)",
    "seg-thumb": "#34322f",
    menu: "rgba(44, 42, 39, 0.9)",
    "selection-text": "rgba(138, 156, 255, 0.3)",
    kw: "#a9b6ff",
    ty: "#7fcfc4",
    str: "#bcd58e",
    num: "#f0b27c",
    com: "#8f8b84",
    fn: "#e8e3da",
    attr: "#dba5e2",
  },
  light: {
    page: "#e9e7e2",
    s0: "#ebe9e4",
    s1: "#ffffff",
    s2: "#fbfaf8",
    s3: "#f1efeb",
    s4: "#e6e3dd",
    scrim: "rgba(232, 230, 225, 0.62)",
    text: "#1c1b19",
    "text-2": "#5b5751",
    "text-3": "#89847c",
    accent: "#2f45c5",
    "accent-soft": "rgba(47, 69, 197, 0.09)",
    "accent-ink": "#ffffff",
    "waits-fill": "#b86200",
    warn: "#8a4b00",
    "warn-soft": "rgba(170, 100, 10, 0.12)",
    ok: "#006b55",
    "ok-soft": "rgba(0, 107, 85, 0.09)",
    "danger-soft": "rgba(140, 13, 51, 0.08)",
    danger: "#8c0d33",
    btn: "#ebe8e2",
    "btn-h": "#dfdbd4",
    sel: "#efece7",
    "sel-focus": "rgba(47, 69, 197, 0.1)",
    separator: "rgba(40, 30, 10, 0.11)",
    "ctl-edge": "rgba(40, 30, 10, 0.5)",
    "seg-track": "rgba(40, 30, 10, 0.07)",
    "seg-thumb": "#ffffff",
    menu: "rgba(255, 255, 255, 0.92)",
    "selection-text": "rgba(47, 69, 197, 0.18)",
    kw: "#3346b8",
    ty: "#0d6e64",
    str: "#3c6e1e",
    num: "#9a5410",
    com: "#6b665e",
    fn: "#24221e",
    attr: "#8e3a8a",
  },
};

/** The colours a person edits, by group; every other colour follows from them. */
export const EDITABLE: { group: string; tokens: [string, string][] }[] = [
  {
    group: "Surfaces",
    tokens: [
      ["page", "Window"],
      ["s0", "Rail and title bar"],
      ["s1", "Panels"],
      ["s2", "Editor"],
      ["s3", "Fields and hover"],
      ["s4", "Raised"],
      ["sel", "Selection"],
    ],
  },
  {
    group: "Text",
    tokens: [
      ["text", "Text"],
      ["text-2", "Secondary text"],
      ["text-3", "Icons"],
    ],
  },
  {
    group: "States",
    tokens: [
      ["accent", "Accent"],
      ["warn", "Waiting"],
      ["ok", "Done"],
      ["danger", "Error"],
    ],
  },
  {
    group: "Buttons",
    tokens: [
      ["btn", "Button"],
      ["btn-h", "Button hover"],
    ],
  },
  {
    group: "Code",
    tokens: [
      ["kw", "Keywords"],
      ["ty", "Types"],
      ["str", "Strings"],
      ["num", "Numbers"],
      ["com", "Comments"],
      ["fn", "Names"],
      ["attr", "Attributes"],
    ],
  },
];

/** Colours that follow others unless a theme sets them itself, with what they follow. */
const FOLLOWS: Record<string, string[]> = {
  "accent-soft": ["accent"],
  "accent-ink": ["accent"],
  "sel-focus": ["accent"],
  "selection-text": ["accent"],
  "warn-soft": ["warn"],
  "waits-fill": ["warn"],
  "ok-soft": ["ok"],
  "danger-soft": ["danger"],
  scrim: ["page"],
  menu: ["s1", "s4"],
  "seg-thumb": ["s1", "s4"],
  "seg-track": ["text"],
  separator: ["text"],
  "ctl-edge": ["text", "s0", "s1", "s2", "s3", "s4", "sel"],
  shadow: ["text"],
  "card-shadow": ["text"],
  "island-ring": ["text"],
};

const SURFACES = ["page", "s0", "s1", "s2", "s3", "s4", "sel"];

function derive(token: string, c: Colours, scheme: Scheme): string {
  const dark = scheme === "dark";
  const col = (name: string) => parse(c[name]);
  const text = col("text");
  switch (token) {
    case "accent-soft":
      return withAlpha(col("accent"), dark ? 0.14 : 0.09);
    case "sel-focus":
      return withAlpha(col("accent"), dark ? 0.16 : 0.1);
    case "selection-text":
      return withAlpha(col("accent"), dark ? 0.3 : 0.18);
    case "accent-ink": {
      const accent = col("accent");
      return ratio([255, 255, 255, 1], accent) >= ratio([0, 0, 0, 1], accent) ? "#ffffff" : "#000000";
    }
    case "warn-soft":
      return withAlpha(col("warn"), dark ? 0.13 : 0.12);
    case "ok-soft":
      return withAlpha(col("ok"), dark ? 0.12 : 0.09);
    case "danger-soft":
      return withAlpha(col("danger"), dark ? 0.13 : 0.08);
    case "waits-fill":
      return c.warn ?? "";
    case "scrim":
      return withAlpha(col("page"), dark ? 0.64 : 0.62);
    case "menu":
      return withAlpha(col(dark ? "s4" : "s1"), dark ? 0.9 : 0.92);
    case "seg-thumb":
      return c[dark ? "s4" : "s1"] ?? "";
    case "seg-track":
      return withAlpha(text, 0.07);
    case "separator":
      return withAlpha(text, dark ? 0.09 : 0.11);
    case "ctl-edge": {
      // The faintest edge of the text's colour that keeps 3:1 on every surface.
      let alpha = dark ? 0.4 : 0.5;
      while (
        alpha < 1 &&
        !SURFACES.every((s) => ratio(over([...text.slice(0, 3), alpha] as Rgba, col(s)), col(s)) >= 3)
      )
        alpha = Math.round((alpha + 0.02) * 100) / 100;
      return withAlpha(text, Math.min(1, alpha));
    }
    case "shadow":
      return `0 24px 64px -20px rgba(0, 0, 0, ${dark ? 0.7 : 0.3}), 0 0 0 1px ${withAlpha(text, dark ? 0.06 : 0.08)}`;
    case "card-shadow":
      return `0 16px 40px -16px rgba(0, 0, 0, ${dark ? 0.6 : 0.28}), 0 0 0 1px ${withAlpha(text, dark ? 0.07 : 0.09)}`;
    case "island-ring":
      return dark
        ? `0 0 0 1px ${withAlpha(text, 0.07)}`
        : `0 1px 3px ${withAlpha(text, 0.07)}, 0 0 0 1px ${withAlpha(text, 0.09)}`;
    default:
      return c[token] ?? "";
  }
}

export const BUILT_IN: Theme[] = [
  { id: "paper", name: "Paper", dark: {}, light: {} },
  {
    id: "graphite",
    name: "Graphite",
    dark: {
      page: "#0b0b0c",
      s0: "#0f0f10",
      s1: "#141415",
      s2: "#19191b",
      s3: "#232325",
      s4: "#2d2d30",
      text: "#ededef",
      "text-2": "#a1a1a8",
      "text-3": "#707077",
      accent: "#c4f06a",
      warn: "#d98c22",
      ok: "#5bd6f5",
      danger: "#ff6bb5",
      btn: "#2a2a2d",
      "btn-h": "#353539",
      sel: "#252527",
      kw: "#c4f06a",
      ty: "#5bd6f5",
      str: "#f2d78a",
      num: "#e0a050",
      com: "#8b8b93",
      fn: "#ededef",
      attr: "#d9a6ff",
    },
    light: {
      page: "#e6e6e9",
      s0: "#ececee",
      s1: "#f5f5f6",
      s2: "#ffffff",
      s3: "#e8e8eb",
      s4: "#dedee2",
      text: "#111113",
      "text-2": "#55555c",
      "text-3": "#85858c",
      accent: "#2a6a10",
      warn: "#b02a10",
      ok: "#005a99",
      danger: "#97127f",
      btn: "#e2e2e6",
      "btn-h": "#d5d5da",
      sel: "#e6e6e9",
      kw: "#2a6a10",
      ty: "#005a99",
      str: "#7a5200",
      num: "#a3350a",
      com: "#606067",
      fn: "#111113",
      attr: "#7d2fb0",
    },
    radius: 6,
    density: "compact",
    textSize: 94,
  },
  {
    id: "dusk",
    name: "Dusk",
    dark: {
      page: "#0f0d16",
      s0: "#14121c",
      s1: "#1a1724",
      s2: "#201d2b",
      s3: "#2a2638",
      s4: "#353045",
      text: "#efecf8",
      "text-2": "#aca6c2",
      "text-3": "#7b7592",
      accent: "#b3a1ff",
      warn: "#ffc98f",
      ok: "#6ad8f0",
      danger: "#ff7aa0",
      btn: "#2a2638",
      "btn-h": "#353045",
      sel: "#2c2839",
      kw: "#b3a1ff",
      ty: "#6ad8f0",
      str: "#c7df8f",
      num: "#ffb870",
      com: "#9690ad",
      fn: "#ebe6ff",
      attr: "#ff9fd0",
    },
    light: {
      page: "#e8e5f1",
      s0: "#ecebf4",
      s1: "#f5f4fa",
      s2: "#ffffff",
      s3: "#ece9f5",
      s4: "#e2deee",
      text: "#1a1726",
      "text-2": "#5a5470",
      "text-3": "#8a84a0",
      accent: "#5a3ed6",
      warn: "#8a4600",
      ok: "#006b5b",
      danger: "#ad1044",
      btn: "#e3dfef",
      "btn-h": "#d6d0e6",
      sel: "#ebe8f4",
      kw: "#5a3ed6",
      ty: "#006b5b",
      str: "#4a6b12",
      num: "#8a4600",
      com: "#625c78",
      fn: "#1a1726",
      attr: "#a3207a",
    },
    radius: 14,
    density: "roomy",
    textSize: 106,
  },
  {
    id: "sage",
    name: "Sage",
    dark: {
      page: "#0f1311",
      s0: "#121714",
      s1: "#171c19",
      s2: "#1c221e",
      s3: "#262d28",
      s4: "#303832",
      text: "#e8eee9",
      "text-2": "#a0aca3",
      "text-3": "#6f7b72",
      accent: "#a8e6c0",
      warn: "#f2c46d",
      ok: "#b8a6ff",
      danger: "#ff6f7f",
      btn: "#262d28",
      "btn-h": "#303832",
      sel: "#252c27",
      kw: "#7fd6a0",
      ty: "#8ec5ff",
      str: "#d9cf8a",
      num: "#f0a878",
      com: "#8a958c",
      fn: "#e3ebe5",
      attr: "#d6a5e0",
    },
    light: {
      page: "#e4e9e4",
      s0: "#e8ece8",
      s1: "#ffffff",
      s2: "#f9fbf9",
      s3: "#eef2ee",
      s4: "#e1e7e2",
      text: "#18201b",
      "text-2": "#4f5b53",
      "text-3": "#7d8980",
      accent: "#1d6b40",
      warn: "#8a4b00",
      ok: "#1f55a8",
      danger: "#a3122f",
      btn: "#e6ebe6",
      "btn-h": "#d8dfd9",
      sel: "#eaefea",
      kw: "#1d6b40",
      ty: "#1f55a8",
      str: "#6b5a00",
      num: "#9a4a10",
      com: "#5f6b62",
      fn: "#18201b",
      attr: "#8a3585",
    },
    radius: 10,
  },
  {
    id: "ink",
    name: "Ink",
    dark: {
      page: "#000000",
      s0: "#050505",
      s1: "#0b0b0b",
      s2: "#111111",
      s3: "#1d1d1d",
      s4: "#292929",
      text: "#ffffff",
      "text-2": "#c4c4c4",
      "text-3": "#8f8f8f",
      accent: "#7fb4ff",
      warn: "#ffd166",
      ok: "#5ff0c8",
      danger: "#ff6b8a",
      btn: "#222222",
      "btn-h": "#2e2e2e",
      sel: "#1f1f1f",
      kw: "#8fbcff",
      ty: "#5ff0c8",
      str: "#c8e58c",
      num: "#ffb36b",
      com: "#a0a0a0",
      fn: "#ffffff",
      attr: "#f0a6ff",
    },
    light: {
      page: "#f0f0f0",
      s0: "#f4f4f4",
      s1: "#ffffff",
      s2: "#ffffff",
      s3: "#ececec",
      s4: "#e0e0e0",
      text: "#000000",
      "text-2": "#3d3d3d",
      "text-3": "#6e6e6e",
      accent: "#0b4fc4",
      warn: "#7a4100",
      ok: "#00664f",
      danger: "#a8002a",
      btn: "#e6e6e6",
      "btn-h": "#d6d6d6",
      sel: "#e8e8e8",
      kw: "#0b4fc4",
      ty: "#00664f",
      str: "#4d6400",
      num: "#963f00",
      com: "#575757",
      fn: "#000000",
      attr: "#8a2a8a",
    },
    radius: 4,
  },
];

export function builtIn(id: string | undefined): Theme | undefined {
  return BUILT_IN.find((t) => t.id === id);
}

/** Every colour token of `theme` in `scheme`: Paper, then its base, then its own, then what follows from them. */
export function resolve(theme: Theme, scheme: Scheme): Colours {
  const base = theme.base && theme.base !== theme.id ? builtIn(theme.base) : undefined;
  const own = { ...(base?.[scheme] ?? {}), ...theme[scheme] };
  const out: Colours = { ...PAPER[scheme], ...own };
  for (const [token, sources] of Object.entries(FOLLOWS)) {
    if (token in own) continue;
    if (sources.some((s) => s in own)) out[token] = derive(token, out, scheme);
  }
  return out;
}

export const RADIUS_RANGE = [0, 20] as const;
export const TEXT_RANGE = [85, 125] as const;

const DENSITY: Record<Density, Record<string, string>> = {
  compact: { "ctl-sm": "24px", ctl: "30px", "ctl-lg": "34px", row: "28px", "gap-island": "6px", "pad-panel": "12px" },
  regular: { "ctl-sm": "28px", ctl: "34px", "ctl-lg": "38px", row: "32px", "gap-island": "8px", "pad-panel": "16px" },
  roomy: { "ctl-sm": "32px", ctl: "38px", "ctl-lg": "42px", row: "36px", "gap-island": "10px", "pad-panel": "20px" },
};

const FONTS: Record<string, string> = {
  serif: 'ui-serif, "New York", Charter, Georgia, "Times New Roman", serif',
  rounded: 'ui-rounded, "SF Pro Rounded", "Nunito", "Varela Round", system-ui, sans-serif',
  mono: 'ui-monospace, "SF Mono", Menlo, "Cascadia Mono", Consolas, "DejaVu Sans Mono", monospace',
};

/** Font families from a person or a file, comma separated: letters, digits, spaces, dots and dashes only, each quoted here. */
function family(name: string): string | null {
  const names = name.split(",").map((n) => n.trim());
  if (name.length > 200 || !names.every((n) => /^[\w .-]{1,60}$/.test(n))) return null;
  return names.map((n) => `"${n}"`).join(", ");
}

/** The shared (scheme-free) tokens a theme sets. */
function sharedTokens(theme: Theme): Colours {
  const out: Colours = {};
  if (theme.radius !== undefined) {
    const r = Math.round(Math.min(RADIUS_RANGE[1], Math.max(RADIUS_RANGE[0], theme.radius)));
    Object.assign(out, {
      "r-control": `${r}px`,
      "r-xs": `${Math.max(Math.min(r, 2), Math.round(r * 0.75))}px`,
      "r-sm": `${r}px`,
      "r-md": `${r + 2}px`,
      "r-lg": `${Math.round(r * 1.5)}px`,
      "r-xl": `${r * 2}px`,
    });
  }
  if (theme.density && theme.density !== "regular") Object.assign(out, DENSITY[theme.density]);
  if (theme.font && theme.font !== "system") {
    const named = Object.hasOwn(FONTS, theme.font) ? FONTS[theme.font] : undefined;
    const f = named ?? family(theme.font);
    if (f) out.font = named ? f : `${f}, system-ui, sans-serif`;
  }
  if (theme.codeFont && theme.codeFont !== "system") {
    const f = family(theme.codeFont);
    if (f) out.mono = `${f}, ui-monospace, monospace`;
  }
  return out;
}

/** Whether `theme` looks exactly like Paper. */
function isPlain(theme: Theme): boolean {
  return (
    (!theme.base || theme.base === "paper") &&
    !Object.keys(theme.dark).length &&
    !Object.keys(theme.light).length &&
    !Object.keys(sharedTokens(theme)).length &&
    (theme.textSize ?? 100) === 100
  );
}

const decls = (tokens: Colours) =>
  Object.entries(tokens)
    .map(([k, v]) => `  --${k}: ${v};`)
    .join("\n");

/** Tokens that a remote machine's window keeps as its own (ADR 0016). */
const REMOTE_OWN = new Set(["accent", "accent-soft", "accent-ink"]);

/**
 * The stylesheet that lays `theme` over shell/theme.css, or "" for Paper as
 * it is. Its rules carry `[data-theme]` and so outrank theme.css's own.
 * Increased contrast raises secondary text and edges of the theme's colours.
 */
export function themeCss(theme: Theme, opts: { remote?: boolean } = {}): string {
  if (isPlain(theme)) return "";
  const parts: string[] = [];
  const shared = sharedTokens(theme);
  const size = theme.textSize ?? 100;
  if (Object.keys(shared).length) parts.push(`:root[data-theme] {\n${decls(shared)}\n}`);
  if (size !== 100) {
    const s = Math.min(TEXT_RANGE[1], Math.max(TEXT_RANGE[0], Math.round(size)));
    parts.push(`html[data-theme] {\n  font-size: ${s}%;\n}`);
  }
  for (const scheme of ["dark", "light"] as const) {
    const own = { ...(builtIn(theme.base)?.[scheme] ?? {}), ...theme[scheme] };
    if (!Object.keys(own).length) continue;
    const all = resolve(theme, scheme);
    const colours = Object.fromEntries(
      Object.entries(all).filter(([k, v]) => v !== PAPER[scheme][k] && !(opts.remote && REMOTE_OWN.has(k))),
    );
    parts.push(`:root[data-theme][data-scheme="${scheme}"] {\n${decls(colours)}\n}`);
    parts.push(
      `@media (prefers-contrast: more) {\n:root[data-theme][data-scheme="${scheme}"] {\n${decls(more(all))}\n}\n}`,
    );
  }
  return parts.join("\n");
}

/** Increased contrast: secondary text at 7:1, icons at 4.5:1, hairlines and edges at 3:1 (as theme.css does for Paper). */
function more(c: Colours): Colours {
  const col = (n: string) => parse(c[n]);
  const text = col("text");
  const lighter = ratio(text, [0, 0, 0, 1]) > ratio(text, [255, 255, 255, 1]);
  const surfaces = ["s0", "s1", "s2", "s3", "s4"].map(col);
  const raise = (name: string, min: number) =>
    nudge(col(name), lighter, (x) => surfaces.every((s) => ratio(x, s) >= min));
  let alpha = 0.4;
  const edged = (a: number) => surfaces.every((s) => ratio(over([...text.slice(0, 3), a] as Rgba, s), s) >= 3);
  while (alpha < 1 && !edged(alpha)) alpha += 0.05;
  const edge = withAlpha(text, Math.min(1, alpha + 0.1));
  const toHexOf = (x: Rgba) =>
    `#${x
      .slice(0, 3)
      .map((n) => Math.round(n).toString(16).padStart(2, "0"))
      .join("")}`;
  return {
    "text-2": toHexOf(raise("text-2", 7)),
    "text-3": toHexOf(raise("text-3", 4.5)),
    separator: withAlpha(text, Math.min(1, alpha)),
    "ctl-edge": edge,
    "island-ring": `0 0 0 1px ${withAlpha(text, Math.min(1, alpha))}`,
    "card-shadow": `0 16px 40px -16px rgba(0, 0, 0, 0.5), 0 0 0 1px ${withAlpha(text, Math.min(1, alpha))}`,
    shadow: `0 24px 64px -20px rgba(0, 0, 0, 0.5), 0 0 0 1px ${withAlpha(text, Math.min(1, alpha))}`,
  };
}

/** Whether `value` may stand for a colour token: a colour, nothing else. */
export const isColour = (value: unknown): value is string => typeof value === "string" && parseColour(value) !== null;
