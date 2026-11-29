// "Second opinion" in Reviews (`docs/specs/second-opinion.md`): which agent
// reads the changes, the prompt it gets and the reading of its answer.
// Pure functions: `SecondOpinion.svelte` runs the session.

import { fitPrompt, plainLines } from "../git/assist";
import type { AgentKind, ReviewItem } from "../lib/protocol";
import { plainLog } from "./describe";
import { diffsSection, listed, MAX_SUMMARY } from "./explain";

export type Severity = "high" | "medium" | "low";

/** One problem the reviewer found, in a changed file. */
export type Problem = { severity: Severity; path: string; line: number | null; text: string };

/** What the reviewer said: its problems, none when it found nothing. */
export type Opinion = { problems: Problem[] };

/** The most problems shown, and the most characters of one. */
export const MAX_PROBLEMS = 12;
const MAX_TEXT = 300;

/** The order other vendors are asked in: another vendor's eyes first. */
const ORDER: AgentKind[] = ["gemini", "codex", "claude"];

/**
 * The agents that may give a second opinion on a change `author` made,
 * among the startable ones: other vendors first, then Claude, whose fresh
 * session reads it without the author's context even when Claude made it.
 * Gemini and Codex read only a worker's own copy (`isolated`), never the
 * main checkout.
 */
export function reviewers(author: AgentKind | null, startable: readonly AgentKind[], isolated: boolean): AgentKind[] {
  const others = ORDER.filter((a) => a !== author && a !== "claude" && startable.includes(a) && isolated);
  return startable.includes("claude") ? [...others, "claude"] : others;
}

/** Asks for the problems only, one per line, or that there are none. */
export function opinionPrompt(
  item: ReviewItem,
  task: string,
  patches: readonly { path: string; patch: string }[],
): string {
  const summary = item.summary?.trim().slice(0, MAX_SUMMARY);
  const count = item.files.length;
  return fitPrompt(
    [
      `Review these changes in ${count} file${count === 1 ? "" : "s"}`,
      "Another agent made the changes below for the task named here, and a person decides whether to keep " +
        "them. Give a second opinion: find real problems, such as a bug, a broken edge case, a test that " +
        "checks nothing, something the task asked for that is missing, or a security hole. Leave out style " +
        "and taste. Only read files: do not edit files, run commands or use other tools. The folder you are " +
        "in has the changed files as the agent left them.",
      `List at most ${MAX_PROBLEMS} problems, most serious first, one per line, exactly like this:\n` +
        "- [high] path/to/file.ts:42 - what is wrong and why it matters\n" +
        "Use high, medium or low, and only paths from the list of changed files; leave out the line number " +
        "when the problem has none. If you find no real problem, answer only: No problems found.",
      `Task: ${task}`,
      summary ? `The agent's own summary:\n${summary}` : "",
      `Changed files:\n${listed(item.files)}`,
      `Diffs:\n${diffsSection(patches, item.files)}`,
    ]
      .filter(Boolean)
      .join("\n\n"),
  );
}

const PROBLEM = /^\s*(?:[-*•]|\d+[.)])?\s*\[(high|medium|low)\]\s+(\S+?)(?::(\d+))?\s+[-–—:]\s+(.+)$/i;
const NONE = /^\s*no problems found\.?\s*$/im;

/**
 * The problems in an answer to `opinionPrompt`, in its order. Lines of
 * another shape, and problems in files that are not among `paths`, are
 * dropped. Null when the answer neither lists a problem nor says there is none.
 */
export function readOpinion(answer: string, paths: readonly string[]): Opinion | null {
  const known = new Set(paths);
  const problems: Problem[] = [];
  // Without escapes, control characters or direction overrides: nothing in it may hide a line.
  for (const raw of plainLog(answer.split("\n")).split("\n")) {
    const match = PROBLEM.exec(raw);
    if (!match) continue;
    const [, severity = "", path = "", line, said = ""] = match;
    const file = path.replace(/^`|`$/g, "");
    if (!known.has(file)) continue;
    const text = plainLines(said, 1).join(" ");
    if (!text) continue;
    problems.push({
      severity: severity.toLowerCase() as Severity,
      path: file,
      line: line ? Number(line) : null,
      text: text.length > MAX_TEXT ? `${text.slice(0, MAX_TEXT - 1)}…` : text,
    });
    if (problems.length === MAX_PROBLEMS) break;
  }
  if (problems.length) return { problems };
  return NONE.test(answer) ? { problems: [] } : null;
}

/** The comment for the agent that made the change, which the person edits and sends. */
export function problemComment(problem: Problem): string {
  const where = problem.line === null ? problem.path : `${problem.path}:${problem.line}`;
  return `A second opinion found this in ${where}: ${problem.text}`;
}
