// What the theme agent is told (Settings > Themes, "Make with an agent"),
// and how its answer is read. A theme is data: the agent only answers with
// a JSON block, which `readTheme` filters to known tokens and colours.

import { readTheme } from "./file";
import { EDITABLE, PAPER, type Theme } from "./themes";

const tokenLines = () =>
  EDITABLE.flatMap((g) =>
    g.tokens.map(
      ([t, label]) => `- ${t}: ${label} (${g.group}). Paper: dark ${PAPER.dark[t]}, light ${PAPER.light[t]}`,
    ),
  ).join("\n");

/** The first message: the person's words, then the format and the rules. */
export function themePrompt(ask: string, current: Theme | null): string {
  return `Make a colour theme for Ovra, a code editor, from the person's description and any image attached. You only design the theme: do not change, create or run anything.

The person asked:
"""
${ask}
"""
${current ? `\nTheir theme now, to start from if they ask for a change:\n\`\`\`json\n${JSON.stringify(current)}\n\`\`\`\n` : ""}
Answer with exactly one \`\`\`json block holding the whole theme, then at most two short sentences on the idea. The JSON:
{
  "name": "Short name, 1-3 words",
  "dark": { token: "#rrggbb", ... },
  "light": { token: "#rrggbb", ... },
  "radius": 0-20 (corner radius of buttons in px; Paper 8),
  "density": "compact" | "regular" | "roomy",
  "font": "system" | "serif" | "rounded" | "mono",
  "text_size": 85-125 (percent; Paper 100)
}
Give both "dark" and "light", each with every token below, as #rrggbb. Make both schemes belong to one idea; if the image shows only one, derive the other.

Tokens:
${tokenLines()}

Rules (Ovra checks them and asks again when one fails):
- Surfaces step from page (lowest) through s0, s1, s2, s3 to s4 (highest, menus). In dark themes each step is a little lighter; in light themes s1 and s2 may both be near white.
- text, text-2, accent, warn, ok and danger keep 4.5:1 contrast on every surface s0-s4, sel and btn; text-3 keeps 3:1 on s0-s2.
- Code colours (kw, ty, str, num, fn, attr, com) keep 4.5:1 on s2.
- accent, warn, ok and danger must stay distinct for colour-blind eyes (protan, deutan, tritan) and differ in lightness, not hue alone. Red against green is never enough on its own.
- btn differs from s1 and s2; btn-h differs from btn.`;
}

/** The message when Ovra's checks failed: what to change. */
export function fixPrompt(problems: string[]): string {
  return `Ovra checked the theme and these fail:\n${problems.map((p) => `- ${p}`).join("\n")}\nChange only what is needed and answer again with the whole theme in one \`\`\`json block.`;
}

/** The last JSON block of `answer`, read as a theme, and the words around it. */
export function readAnswer(answer: string): { theme: Theme | null; words: string; why?: string } {
  const blocks = [...answer.matchAll(/```(?:json)?\s*\n([\s\S]*?)```/g)];
  const last = blocks.at(-1);
  const words = answer
    .replace(/```(?:json)?\s*\n[\s\S]*?```/g, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  if (!last) return { theme: null, words, why: "The agent's answer held no theme." };
  const read = readTheme(last[1] ?? "");
  return read.ok ? { theme: read.theme, words } : { theme: null, words, why: read.why };
}
