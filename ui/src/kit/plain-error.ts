// An agent's error in the person's words: what the claude CLI or the API
// said ("API Error: 529 Overloaded") is for logs, not for a notification.
// Known passing failures get a plain sentence; anything else keeps its own
// words without the "API Error: NNN" prefix and any JSON around them.

const PLAIN: [RegExp, string][] = [
  [/overloaded|\b529\b/i, "Claude's servers are busy right now."],
  [/rate.?limit|\b429\b/i, "Claude got too many requests at once."],
  [/timed? ?out|etimedout/i, "The connection to Claude timed out."],
  [/connection error|econnreset|econnrefused|network/i, "The connection to Claude dropped."],
  [/api error: 5\d\d|internal server error|bad gateway|service unavailable/i, "Claude's service had an error."],
];

/** The error `message` as one plain sentence. */
export function plainError(message: string): string {
  const line = message.trim().split("\n")[0] ?? "";
  for (const [pattern, words] of PLAIN) if (pattern.test(line)) return words;
  // The API's JSON body says it best in its "message" field.
  const said = /"message"\s*:\s*"((?:[^"\\]|\\.)*)"/.exec(line)?.[1];
  const text = (said ?? line).replace(/^api error:?\s*\d*\s*/i, "").trim();
  if (!text) return "Something went wrong.";
  const sentence = text.charAt(0).toUpperCase() + text.slice(1);
  return /[.!?]$/.test(sentence) ? sentence : `${sentence}.`;
}
