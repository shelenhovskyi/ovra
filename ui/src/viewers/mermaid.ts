// ```mermaid blocks in rendered Markdown (agents' answers, Markdown files)
// drawn as diagrams. The library (MIT) is loaded only when a page has one.
// It runs at its strict security level: labels are SVG text, never HTML;
// clicks and scripts in a diagram do nothing; a diagram's own `%%{init}%%`
// cannot change the security settings, the theme or its CSS. A block that
// does not parse stays as its source, with a quiet line saying so.

type Mermaid = {
  initialize(config: Record<string, unknown>): void;
  render(id: string, text: string): Promise<{ svg: string }>;
};

/** Keys a diagram's own directives may not set: Mermaid's defaults, and the look and the labels' kind. */
const SECURE = [
  "secure",
  "securityLevel",
  "startOnLoad",
  "maxTextSize",
  "suppressErrorRendering",
  "maxEdges",
  "htmlLabels",
  "textPlacement",
  "theme",
  "themeCSS",
  "themeVariables",
  "darkMode",
  "fontFamily",
  "altFontFamily",
  "look",
  "legacyMathML",
  "forceLegacyMathML",
];
/** Longer sources stay as code: drawing them would hold the page up. */
const MAX_TEXT = 20_000;
/** Diagrams drawn already, by theme and source: a conversation draws its rows again as it grows. */
const CACHE_SIZE = 50;

let loaded: Promise<Mermaid> | null = null;
let loader: () => Promise<Mermaid> = async () => (await import("mermaid")).default as unknown as Mermaid;
let theme: "dark" | "neutral" | null = null;
let next = 0;
/** A drawn diagram's SVG and the id it was drawn with (every id inside it starts with it). */
const drawn = new Map<string, { svg: string; id: string }>();

/** For tests: draws with `load` instead of the library. */
export function useMermaid(load: () => Promise<Mermaid>): void {
  loader = load;
  loaded = null;
  theme = null;
  drawn.clear();
}

function dark(): boolean {
  return typeof matchMedia !== "function" || !matchMedia("(prefers-color-scheme: light)").matches;
}

async function library(want: "dark" | "neutral"): Promise<Mermaid> {
  // A failed load is tried again with the next diagram.
  loaded ??= loader().catch((error: unknown) => {
    loaded = null;
    throw error;
  });
  const mermaid = await loaded;
  if (theme !== want) {
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      htmlLabels: false,
      flowchart: { htmlLabels: false },
      // These two place their text in a foreignObject by default: SVG text instead.
      journey: { textPlacement: "tspan" },
      timeline: { textPlacement: "tspan" },
      suppressErrorRendering: true,
      maxTextSize: MAX_TEXT,
      theme: want,
      fontFamily: "inherit",
      secure: SECURE,
    });
    theme = want;
  }
  return mermaid;
}

/**
 * The SVG for `source` in the current theme, with ids of its own: a diagram
 * drawn before is reused under a new id, so two copies on a page never share
 * the ids their arrowheads point at. A theme switch shows in diagrams drawn after it.
 */
async function draw(source: string): Promise<string> {
  const want = dark() ? "dark" : "neutral";
  const key = `${want}\n${source}`;
  next += 1;
  const id = `ovra-diagram-${next}`;
  const known = drawn.get(key);
  if (known !== undefined) return known.svg.replaceAll(known.id, id);
  const mermaid = await library(want);
  const { svg } = await mermaid.render(id, source);
  drawn.set(key, { svg, id });
  if (drawn.size > CACHE_SIZE) drawn.delete(drawn.keys().next().value ?? "");
  return svg;
}

/**
 * Draws each `pre > code.language-mermaid` under `root`. The diagram goes
 * inside the block's own `<pre>` (class `diagram`), so a page that renders
 * its Markdown again replaces it like any other block.
 */
export function drawDiagrams(root: HTMLElement): void {
  for (const code of root.querySelectorAll<HTMLElement>("pre > code.language-mermaid")) {
    const pre = code.parentElement;
    const source = code.textContent ?? "";
    if (!pre || !source.trim() || source.length > MAX_TEXT) continue;
    void draw(source).then(
      (svg) => {
        if (!root.contains(code)) return;
        const figure = document.createElement("div");
        figure.className = "diagram-svg";
        figure.setAttribute("role", "figure");
        figure.setAttribute("aria-label", "Diagram");
        // Safe: Mermaid at its strict level sanitizes the SVG it returns (DOMPurify), with SVG-only labels.
        figure.innerHTML = svg;
        pre.classList.add("diagram");
        pre.replaceChildren(figure);
      },
      () => {
        if (!root.contains(code) || pre.querySelector(".diagram-note")) return;
        const note = document.createElement("span");
        note.className = "diagram-note";
        note.dataset.findSkip = "";
        note.textContent = "Could not draw this diagram; its source:";
        pre.prepend(note);
      },
    );
  }
}
