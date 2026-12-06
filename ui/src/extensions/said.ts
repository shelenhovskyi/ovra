// Ovra's sentences about an extension put a command line in backticks
// ("It runs `tr a-z A-Z`."): those parts show as code, as text only.

export type Part = { text: string; code: boolean };

/** `text` cut at its backticks; a backtick with no partner stays as it is. */
export function parts(text: string): Part[] {
  const cut = text.split("`");
  // An odd number of backticks: the last one opens nothing.
  if (cut.length % 2 === 0) cut.splice(-2, 2, `${cut.at(-2)}\`${cut.at(-1)}`);
  return cut.map((piece, i) => ({ text: piece, code: i % 2 === 1 })).filter((p) => p.text !== "");
}

/** A refusal from the core as a sentence: "the folder has no x" reads "The folder has no x." */
export function sentence(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return trimmed;
  // Only a plain first word is capitalized, never a name like `acme.zig`.
  const start = /^[a-z]+(?=\s)/.test(trimmed) ? trimmed[0]?.toUpperCase() + trimmed.slice(1) : trimmed;
  return /[.!?]$/.test(start) ? start : `${start}.`;
}
