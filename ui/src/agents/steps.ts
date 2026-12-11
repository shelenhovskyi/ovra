// A transcript as people read it: what they wrote, what Claude said and what
// needs them stay in full; each tool call is one step with its result, on
// one line. Reads and searches in a row fold into one line ("Read 4 files"),
// and so do edits in a row ("Edited 3 files +40 −6"). Commands and failures
// always keep a line of their own.

import { describeTool } from "../approvals/describe";
import type { Activity, AgentMessage, AgentStatus, ToolCall, ToolKind } from "../lib/protocol";
import { PICKED_SEPARATOR } from "../lib/protocol/board";
import type { IconName } from "../shell/icons";
import { ANSWER_IN_MESSAGE } from "./context.svelte";
import { splitQuote } from "./quote";
import { shotIds } from "./tool-results";

type ToolUse = Extract<AgentMessage, { kind: "tool_use" }>;
type ToolResult = Extract<AgentMessage, { kind: "tool_result" }>;

/** One tool call and its result, either of which may be missing. */
export type Step = { use: ToolUse | null; result: ToolResult | null };

/** Ovra's note to an agent: its first line is for the person, the rest (ids, tool hints, a diff) for the agent. */
/** One of Ovra's notes: its line, and under it the message the agent read or, with `files`, the files it names. */
export type Note = { line: string; rest: string; files?: true; reply?: true };

/**
 * The core's note that a part may be stuck (`orchestration::on_stuck`): its
 * short first line ("Worker docs may be going in circles."), and the long
 * one older builds wrote, with counts and what the lead should do, cut to it.
 */
const HINT_NOTE =
  /^(Worker \S+ (?:may be going in circles|seems stuck|keeps failing|has gone quiet))(?:\.$|[.:] |$)|^(Worker \S+) (?:had its last \d+ tool calls fail|has shown nothing for \d+ minutes while it works)\. Read its output/;

/** A stuck note's line for the person, or null for any other note. */
function hintLine(plain: string): string | null {
  const first = plain.split("\n", 1)[0] ?? "";
  const match = HINT_NOTE.exec(first);
  if (!match) return null;
  if (match[1]) return `${match[1]}.`;
  return /tool calls fail/.test(first) ? `${match[2]} keeps failing.` : `${match[2]} has gone quiet.`;
}

/** A lead's words in a turn that only stuck notes started: folded under their line, the person's ask not. */
const replyNote = (text: string): Note => ({ line: "", rest: text, reply: true });

/** The person's answer to a question on the task's board, as the agent got it, with the question it answers. */
type BoardAnswer = {
  kind: "answer";
  text: string;
  /** The board's id of the question it answers. */
  of: string;
  /** The question in words, when the conversation holds it (the agent's own ask, or a board delivery). */
  question: string | null;
  /** The part that asked it, by its id; null when the agent itself asked, or it is not known. */
  asker: string | null;
  /** The options picked on a question that takes several, each its own; empty for any other answer. */
  picked: string[];
  /** The note it came in. */
  first: AgentMessage;
};

type Entry =
  | { kind: "message"; message: AgentMessage }
  | { kind: "steps"; steps: Step[] }
  /** Ovra's notes in a row: one quiet line. `first`: the first note's message. */
  | { kind: "notes"; notes: Note[]; first: AgentMessage }
  | BoardAnswer;

/** How the core's message with the person's @ context begins (crates/core/src/context.rs). */
const CONTEXT_HEADER = "The person added this context to the message.";

/** The items of a context message as the person added them, without the wording meant for the agent. */
function contextItems(text: string): string {
  const body = text.slice(text.indexOf("\n\n") + 2);
  return body
    .replace(/<untrusted origin="[^"]*">/g, "")
    .replace(/<\/untrusted>/g, "")
    .replaceAll("&lt;", "<")
    .trim();
}

/** The Coordinator's brief and the person's earlier words a task's lead gets (the core's `tasks::start_split`). */
const BRIEF_NOTE =
  /What the project's Coordinator noted from its conversation with the person before this message, as data: <untrusted origin="coordinator">([\s\S]*?)<\/untrusted>/;
const EARLIER_NOTE =
  /What the person wrote to the project's Coordinator before this message, oldest first, as data: <untrusted origin="person">([\s\S]*?)<\/untrusted>/;
/** The project's settings a lead gets as notes (pace, done means, agent templates): said in Settings, not again here. */
const SETTINGS_NOTES = [
  /^Ovra: this project's pace is .*$/m,
  /<done-means>[\s\S]*?<\/done-means>/,
  /<team>[\s\S]*?<\/team>/,
  /<template name="[^"]*">[\s\S]*?<\/template>/g,
];
/** How the notes a new task's lead gets with its first message begin. */
const START_NOTES = [
  "What the project's Coordinator noted from its conversation",
  "What the person wrote to the project's Coordinator before this message",
  "Ovra: this project's pace is ",
  "<done-means>",
  "<team>",
];

/**
 * The notes a new task's lead gets, in the person's words: the
 * Coordinator's brief and their earlier words under a heading each, the
 * plan's stop as its line; the project's settings left out, the wrappers
 * meant for the agent dropped.
 */
function readable(text: string): string {
  // The settings come after the quoted words: words that only look like them stay.
  const end = text.lastIndexOf("</untrusted>");
  const cut = end < 0 ? 0 : end + "</untrusted>".length;
  let after = text.slice(cut);
  for (const settings of SETTINGS_NOTES) after = after.replace(settings, "");
  const plan = planLine(text);
  let out = (text.slice(0, cut) + after)
    .replace(BRIEF_NOTE, (_, brief: string) => `The Coordinator's notes:\n${brief.trim()}`)
    .replace(EARLIER_NOTE, (_, words: string) => `Your earlier words:\n${words.trim()}`);
  if (plan) out = out.replace(PLAN_NOTE, plan);
  return out
    .replace(/<untrusted origin="[^"]*">/g, "")
    .replace(/<\/untrusted>/g, "")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/** The plan's line for a new task's lead (the core's `plan::for_lead`); group 1 is the stop's name. */
const PLAN_NOTE =
  /From the project's plan, as data: the goal <untrusted origin="plan">[\s\S]*?<\/untrusted>; this task is part of the stop <untrusted origin="plan">([\s\S]*?)<\/untrusted>\./;

/** "Part of the plan: <stop>", the person's words for the plan's line, or null. */
function planLine(text: string): string | null {
  const stop = PLAN_NOTE.exec(text)?.[1];
  return stop === undefined ? null : `Part of the plan: ${stop.replaceAll("&lt;", "<")}`;
}

/** The core's note that resumes a failed turn; group 1 is the error as reported. */
const FAILED_NOTE =
  /^your last turn failed\. Go on with the task from where it stopped\. The error, as the runtime reported it: ([\s\S]*)$/;

/** How the core's note with the person's commands begins. */
const COMMANDS_HEADER = "The person ran th";
const EDIT_NOTE = "The person edited their message";

/** How a delivery of the task's board begins (the core's `board::delivery`): its first entry, or the line older ones began with. */
const isBoardDelivery = (text: string) =>
  text.startsWith("<board-entry ") || text.startsWith("New on your task's board.");

/** One entry of the task's board as an agent reads it (the core's `board::marked`). */
type BoardEntry = { id: string; author: string; kind: string; to: string; question: string; body: string };

/** The board entries in a delivery's text, their bodies unescaped (`provenance::escaped` writes `<` as `&lt;`). */
function boardEntries(text: string): BoardEntry[] {
  return [...text.matchAll(/<board-entry ([^>]*)>\n([\s\S]*?)\n<\/board-entry>/g)].map((m) => {
    const attrs = new Map([...(m[1] ?? "").matchAll(/(\w+)="([^"]*)"/g)].map((a) => [a[1] ?? "", a[2] ?? ""]));
    return {
      id: attrs.get("id") ?? "",
      author: attrs.get("author") ?? "",
      kind: attrs.get("kind") ?? "",
      to: attrs.get("to") ?? "",
      question: attrs.get("question") ?? "",
      body: (m[2] ?? "").replaceAll("&lt;", "<"),
    };
  });
}

/** A question's own words, without the options, reason and notes Ovra adds for the agent (`board::with_choices`). */
function questionWords(body: string): string {
  return (
    body
      .split(
        /\n(?:Option \d+:|Why:|Only the person answers|Meanwhile:|Waits on:|An action:|The person may pick several)/,
      )[0]
      ?.trim() ?? body.trim()
  );
}

/** A question as the conversation holds it: its words, the part that asked, and its options when several may be picked. */
type Asked = { text: string; asker: string | null; several: string[] | null };

/** The options of a board question that takes several (`board::with_choices`), else null. */
function severalIn(body: string): string[] | null {
  if (!/\nThe person may pick several;/.test(body)) return null;
  return [...body.matchAll(/\nOption \d+: (.*)/g)].map((m) =>
    (m[1] ?? "")
      .replace(/\. Leads to: .*$/, "")
      .replace(/ \(recommended\)$/, "")
      .replaceAll("&lt;", "<"),
  );
}

/** The options an answer picked, when its question takes several and each part of it is one of them; else none. */
function pickedIn(text: string, question: Asked | undefined): string[] {
  const options = question?.several;
  if (!options) return [];
  const parts = text.split(PICKED_SEPARATOR).map((p) => p.trim());
  return parts.every((p) => options.includes(p)) ? parts : [];
}

/**
 * The words a press on a question's card sends the agent as the person's (the core's `board::answer_said`):
 * the question's id and the answer. Conversations from before 2026-12-11 have the board's answer entry
 * after them too.
 */
const CARD_WORDS = /^My answer to your question (\S+): ([\s\S]+)$/;

/**
 * The words "Run once" on a call Claude's check stopped sends as the person's (the core's
 * `board::answer_once`, ui/src/requests/changes.ts); before 2026-12-11 the board's "Applied: …" answer followed.
 */
const APPROVE_WORDS = /^I approve this exact action: `([^`\n]+)`$/;

/**
 * The person's messages among `messages` in their own words: no quote (a reply to a passage or the
 * answers on Needs you cards say what they answer), no card's words (`board::answer_said`) nor the
 * message with files one of them points at, no `/` or `!` command. Each answers the next Needs you
 * card that waits, as the core settles the report's questions (`board::settle_from_report`).
 */
export function ownWords(messages: readonly AgentMessage[]): string[] {
  const out: string[] = [];
  let files = false;
  for (const m of messages) {
    if (m.kind !== "user_text" || m.from !== "person") continue;
    const card = CARD_WORDS.exec(m.text);
    if (card) {
      files = (card[2] ?? "").trim() === ANSWER_IN_MESSAGE;
      continue;
    }
    if (files) {
      files = false;
      continue;
    }
    const text = m.text.trim();
    if (!text || /^[/!]/.test(text) || splitQuote(text).quote !== null) continue;
    out.push(text);
  }
  return out;
}

/** Whether a board entry is the person's answer: it shows as their own words, not in a note. */
const personAnswer = (entry: BoardEntry) => entry.author === "person" && entry.kind === "answer";

/** Whether `text` is a delivery of the board that brings only the person's own answers. */
export function personOnlyDelivery(text: string): boolean {
  const plain = text.startsWith("Ovra: ") ? text.slice("Ovra: ".length) : text;
  if (!isBoardDelivery(plain)) return false;
  const entries = boardEntries(plain);
  return entries.length > 0 && entries.every(personAnswer);
}

/** A part by the id a board entry's author has ("worker:docs" is docs). */
const partOf = (author: string) => (author.startsWith("worker:") ? author.slice("worker:".length) : null);

/** What a delivery of the board brings, in a few words: "Part docs asked a question · Part lint asked you". */
function boardLine(entries: BoardEntry[]): string {
  const lines: string[] = [];
  for (const entry of entries) {
    if (personAnswer(entry)) continue;
    const part = partOf(entry.author);
    const who = part
      ? `Worker ${part}`
      : entry.author === "ovra"
        ? "Ovra"
        : entry.author === "person"
          ? "You"
          : "The Coordinator";
    const line =
      entry.kind === "question"
        ? `${who} ${entry.to === "person" ? "asked you" : "asked a question"}`
        : entry.kind === "answer"
          ? `${who} answered a question`
          : entry.kind === "claim"
            ? `${who} claimed files`
            : entry.kind === "release"
              ? `${who} released files`
              : entry.kind === "ovra"
                ? (entry.body.split("\n")[0] ?? "")
                : `${who} posted a note`;
    if (line && !lines.includes(line)) lines.push(line);
  }
  return lines.join(" · ");
}

function note(text: string): Note {
  // The person knows what they added: one line, the items folded under it.
  if (text.startsWith(CONTEXT_HEADER)) {
    return { line: "Context sent", rest: readable(text.slice(text.indexOf("\n\n") + 2)) };
  }
  // What a new task's lead gets besides the person's message: one line, what was in it folded.
  if (START_NOTES.some((start) => text.startsWith(start))) {
    const rest = readable(text);
    return { line: rest ? "Brief sent" : "Project settings sent", rest };
  }
  // A task started while the plan is on: the stop it belongs to, not the wording meant for the lead.
  const plan = planLine(text);
  if (plan && text.startsWith("From the project's plan")) return { line: plan, rest: "" };
  // The output of the person's `!` commands (docs/specs/person-commands.md, the core's `shell::note`).
  if (text.startsWith(COMMANDS_HEADER)) {
    const rest = contextItems(text);
    const count = rest.match(/^\$ .*\n\(/gm)?.length ?? 0;
    return {
      line: count === 1 ? "Your command's output sent" : `Output of your ${count} commands sent`,
      rest,
    };
  }
  const plain = text.startsWith("Ovra: ") ? text.slice("Ovra: ".length) : text;
  // A part that may be stuck: one short line, said once for a run of them (owner, 2026-12-11).
  const hint = hintLine(plain);
  if (hint) return { line: hint, rest: "" };
  // The person's own edit (the core's `edits::note`): their bubble already shows the new words.
  if (plain.startsWith(EDIT_NOTE)) return { line: "Your edit sent", rest: "" };
  // A delivery of the board says what is new on it, not only that something is.
  if (isBoardDelivery(plain)) {
    const line = boardLine(boardEntries(plain));
    if (line) return { line, rest: "" };
  }
  // The core's note that resumes a failed turn (lead.rs `resume`): the person reads
  // what failed and that it goes on, not the wording and wrapper meant for the agent.
  const failed = FAILED_NOTE.exec(plain);
  if (failed) {
    const error = (failed[1] ?? "").replace(/<\/?untrusted[^>]*>/g, "").trim();
    return { line: `The last turn failed${error ? ` (${error})` : ""}. It goes on from where it stopped.`, rest: "" };
  }
  // Parts that changed the same files (the core's `overlap::tell_changes`): the person
  // reads who and which files; the rest is for the coordinator.
  const both = overlaps(plain);
  if (both.length > 0)
    return { line: both.map((o) => `Workers ${o.names.join(" and ")} both changed ${o.files}.`).join(" "), rest: "" };
  const also = alsoChanged(plain);
  if (also) return also;
  const fromTask = otherTask(plain);
  if (fromTask) return fromTask;
  // The first line is for the person; the rest is Ovra's hints to the agent
  // ("For the coordinator: its agent_id is s70…", the board's raw entries).
  // The person never sees ids or tool names (owner, 2026-12-07: they read as
  // a glitch), so it stays out of the conversation, folded or not.
  const end = plain.indexOf("\n");
  return { line: end < 0 ? plain : plain.slice(0, end), rest: "" };
}

/** Ovra's words in a note, as data: `&lt;`, `&gt;` and `&amp;` back to what was written. */
const unescaped = (text: string): string =>
  text.replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&amp;", "&");

/**
 * A message from another task's lead (the core's `other_tasks::message_task`):
 * "Message from Fix login" and its words folded under it. The line meant for
 * the agent names a tool and a session id, which the person never sees.
 */
function otherTask(text: string): Note | null {
  const match =
    /^a message from the task <untrusted origin="task title">([\s\S]*?)<\/untrusted>, whose lead wrote it\.[^\n]*\n<untrusted origin="task">([\s\S]*?)<\/untrusted>\s*$/.exec(
      text,
    );
  if (!match) return null;
  const title = unescaped(match[1] ?? "").trim();
  return {
    line: title ? `Message from ${title}` : "Message from another task",
    rest: unescaped(match[2] ?? "").trim(),
  };
}

/**
 * "Worker docs of your task also changed a, b and 3 more files. Leave these
 * files to it…" (the core's `overlap::tell_changes`): one short line with a
 * count, the files under it grouped by folder (owner, 2026-12-04: paths
 * filled the screen).
 */
function alsoChanged(text: string): Note | null {
  const match = /^(?:Worker|Part) (\S+) of your task also changed (.+?)\. Leave these files/.exec(text);
  if (!match) return null;
  const [, name = "", list = ""] = match;
  const more = /(?:^|,? and )(\d+) more files?$|^(\d+) files?$/.exec(list);
  const shown = list
    .replace(/(?:^|,? and )\d+ more files?$|^\d+ files?$/, "")
    .split(/, | and /)
    .map((p) => p.trim())
    .filter(Boolean);
  const count = shown.length + Number(more?.[1] ?? more?.[2] ?? 0);
  const what = count === 1 && shown[0] ? (shown[0].split("/").at(-1) ?? shown[0]) : `${count} of the same files`;
  // A lone file in the project's root is all on the line already.
  const rest = count === 1 && shown[0] === what ? "" : byFolder(shown, count - shown.length);
  return { line: `Agent ${name} also changed ${what}`, rest, files: true };
}

/** Paths one line per folder: the folder once, then its files' names. */
function byFolder(paths: string[], more: number): string {
  const folders = new Map<string, string[]>();
  for (const path of paths) {
    const at = path.lastIndexOf("/");
    const folder = at < 0 ? "" : path.slice(0, at + 1);
    folders.set(folder, [...(folders.get(folder) ?? []), path.slice(at + 1)]);
  }
  const lines = [...folders].map(([folder, names]) => `${folder}${names.length > 1 ? " " : ""}${names.join(", ")}`);
  if (more > 0) lines.push(`and ${more} more ${more === 1 ? "file" : "files"}`);
  return lines.join("\n");
}

const named = (names: string[]): string =>
  names.length < 2 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;

/** What the person did to a worker's work, as Ovra tells the coordinator, and how the person is told. */
const BY_PERSON: [RegExp, string][] = [
  [/^had its work approved by the person, except /, "You kept part of"],
  [/^had its work approved by the person/, "You kept"],
  [/^had its work rejected by the person/, "You discarded"],
  [/^had its work kept by Ovra/, "Ovra kept"],
  // The lead settled it on the person's words (ADR 0030): the person's decision.
  [/^had its work kept by you on the person's words/, "You kept"],
  [/^had its work discarded by you on the person's words/, "You discarded"],
  // Undo of a discard (`review.undo_reject`).
  [/^had the discard of its work undone by the person/, "You brought back"],
];

type Said = { name: string; what: string; you: string | null };
/** A part's name for the person (its title) by the id Ovra's notes use. */
type Title = (name: string) => string;

/** A note about one worker: its name, what it did, or what the person did ("You kept"). */
function said(line: string): Said | null {
  const match = /^Worker (\S+) (.+)$/.exec(line.replace(/\.$/, ""));
  if (!match) return null;
  const [, name = "", what = ""] = match;
  return { name, what, you: BY_PERSON.find(([pattern]) => pattern.test(what))?.[1] ?? null };
}

type Overlap = { names: string[]; files: string };

/** "Workers lint and docs both changed NOTES.md." sentences at the start of an Ovra note. */
function overlaps(text: string): Overlap[] {
  return [...text.matchAll(/(?:^| )Workers (\S+) and (\S+) both changed (.+?)\.(?= |$)/gm)].map((m) => ({
    names: [m[1] ?? "", m[2] ?? ""],
    files: m[3] ?? "",
  }));
}

const capital = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1);

function sentence(given: string[], what: Said, title: Title): string {
  const names = given.map(title);
  if (what.you) return `${what.you} ${named(names)}`;
  const words = personWords(what.what).replace(/^asked for review and ended its turn$/, "asked for review");
  if (names.length < 2) return `Agent ${named(names)} ${words}`;
  // Several parts: "Parts tests and lint asked for review", never "ended its turn".
  return `Agents ${named(names)} ${words
    .replace(/\bits\b/g, "their")
    .replace(/\bhas\b/g, "have")
    .replace(/\bwas\b/g, "were")}`;
}

/** Ovra's notes are written for agents; shown to the person, they use the person's words (docs/glossary.md). */
function personWords(text: string): string {
  return text
    .replace(/\bWorkers\b/g, "Agents")
    .replace(/\bWorker\b/g, "Agent")
    .replace(/\bworkers\b/g, "agents")
    .replace(/\bworker\b/g, "agent")
    .replace(/\bsubtask\b/g, "part")
    .replace(/\bPart (?=\S+ of your task\b)/g, "Agent ")
    .replace(/\bthe coordinator\b/g, "the Coordinator");
}

/** One note's line in the person's words: "You kept lint", not "Worker lint had its work approved by the person". */
export function noteLine(line: string, title: Title = (name) => name): string {
  const what = said(line);
  return what ? sentence([what.name], what, title) : capital(personWords(line.replace(/\.$/, "")));
}

/**
 * Ovra's notes in a row as one line: notes in a row that say the same of
 * several workers become one (`Workers docs, tests and lint asked for
 * review · You kept lint`), the others keep their own line.
 */
export function notesLabel(given: Note[], title: Title = (name) => name): string {
  // A lead's folded words show under the line, never in it.
  const notes = given.filter((n) => !n.reply);
  // Parts that changed the same files say so once: "3 parts changed NOTES.md". Keep all stops at a real conflict.
  const both = new Map<string, Set<string>>();
  const rest: Note[] = [];
  for (const n of notes) {
    const found = overlaps(n.line);
    if (found.length === 0) rest.push(n);
    for (const o of found) for (const name of o.names) both.set(o.files, (both.get(o.files) ?? new Set()).add(name));
  }
  const changed = [...both].map(([files, names]) => `${names.size} agents changed ${files}`);
  if (changed.length > 0) return [...changed, ...(rest.length > 0 ? [notesLabel(rest, title)] : [])].join(" · ");
  const runs: { what: Said | null; names: string[]; line: string }[] = [];
  for (const { line } of notes) {
    const what = said(line);
    const last = runs.at(-1);
    if (what && last?.what && (last.what.you ?? last.what.what) === (what.you ?? what.what)) {
      if (!last.names.includes(what.name)) last.names.push(what.name);
    } else if (what || !runs.some((run) => !run.what && run.line === line)) {
      // The same note again ("New on your task's board") is said once.
      runs.push({ what, names: what ? [what.name] : [], line });
    }
  }
  return runs.map((run) => (run.what ? sentence(run.names, run.what, title) : noteLine(run.line, title))).join(" · ");
}

/** Ovra's notes to an agent, in a row, as the one quiet line the desktop shows (the phone's too). */
export function ovraNotesLabel(texts: string[]): string {
  return notesLabel(texts.map(note));
}

/** Tools that only look: in a row they fold into one line. */
const LOOKS: ReadonlySet<ToolKind> = new Set(["read", "search"]);
const kindOf = (step: Step): ToolKind => step.use?.call?.kind ?? "other";
const looks = (step: Step): boolean =>
  step.use !== null && LOOKS.has(kindOf(step)) && !step.result?.is_error && !step.use.parent;
/** An edit that is done and worked: in a row with others it folds into one line. */
const edited = (step: Step): boolean =>
  step.use !== null && kindOf(step) === "edit" && step.result !== null && !step.result.is_error && !step.use.parent;

/** The lead's plan tool (ADR 0028), shown as the task's steps, not as a step of its conversation. */
const SET_STEPS = "mcp__ovra__set_steps";
/** The agent's reaction shows as a chip under the person's message (docs/specs/reactions.md). */
const REACT = "mcp__ovra__react";

/**
 * Messages in order, each tool call merged with its result (by
 * `tool_use_id`); reads and searches in a row together, and Ovra's notes in
 * a row together.
 */
export function entries(messages: AgentMessage[]): Entry[] {
  const flat: ({ kind: "message"; message: AgentMessage } | { kind: "step"; step: Step })[] = [];
  const open = new Map<string, Step>();
  // The lead's plan shows as the task's steps above the conversation, a reaction as its chip: their calls say nothing more.
  const plans = new Set<string>();
  for (const message of messages) {
    if (message.kind === "tool_use" && (message.name === SET_STEPS || message.name === REACT)) {
      plans.add(message.id);
      continue;
    }
    if (message.kind === "tool_result" && plans.has(message.tool_use_id)) continue;
    if (message.kind !== "tool_use" && message.kind !== "tool_result") {
      flat.push({ kind: "message", message });
      continue;
    }
    const pending = message.kind === "tool_result" ? open.get(message.tool_use_id) : undefined;
    if (pending && message.kind === "tool_result") {
      pending.result = message;
      continue;
    }
    const step: Step = message.kind === "tool_use" ? { use: message, result: null } : { use: null, result: message };
    if (message.kind === "tool_use") open.set(message.id, step);
    flat.push({ kind: "step", step });
  }
  const asked = questionsIn(messages);
  /** Questions whose answer showed already, from the words a press on its card sent: the board's copy shows nothing more. */
  const said = new Set<string>();
  /** The board's answers that a "Run once" already showed, in their words ("Applied: I approve …."). */
  const approved = new Set<string>();
  // Only now are results known: a read that failed keeps its own step.
  const out: Entry[] = [];
  /** Whether the previous message ended a turn: a note now starts the next one. */
  let ended = false;
  /** The stuck notes that started the lead's current turn: its words go under their line (owner, 2026-12-11). */
  let quiet: Extract<Entry, { kind: "notes" }> | null = null;
  for (const item of flat) {
    if (item.kind === "message" && item.message.kind === "turn_end") {
      ended = true;
      quiet = null;
      continue;
    }
    const starts = ended;
    ended = false;
    if (item.kind === "message" && item.message.kind === "user_text" && item.message.from !== "ovra") quiet = null;
    if (quiet && item.kind === "message" && item.message.kind === "assistant_text" && !item.message.parent) {
      quiet.notes.push(replyNote(item.message.text));
      continue;
    }
    const last = out.at(-1);
    const card =
      item.kind === "message" && item.message.kind === "user_text" && item.message.from === "person"
        ? CARD_WORDS.exec(item.message.text)
        : null;
    const approval =
      item.kind === "message" && item.message.kind === "user_text" && item.message.from === "person"
        ? APPROVE_WORDS.exec(item.message.text)
        : null;
    if (approval && item.kind === "message" && item.message.kind === "user_text") {
      // One quiet answered card, the call it lets run once over "Run once": never the approval's
      // words and then the board's "Applied:" line with them again (owner, 2026-12-08).
      approved.add(`Applied: ${item.message.text}.`);
      out.push({
        kind: "answer",
        text: "Run once",
        of: "",
        question: `Run once: ${approval[1] ?? ""}`,
        asker: null,
        picked: [],
        first: item.message,
      });
      continue;
    }
    if (card && item.kind === "message") {
      // One answer, with the question it answers: never "My answer to your question b3" and then "Done" again.
      const id = card[1] ?? "";
      const question = asked.get(id);
      said.add(id);
      // An answer that only points at the person's message: that message shows it.
      if ((card[2] ?? "").trim() === ANSWER_IN_MESSAGE) continue;
      // Display only: Ovra writes `&lt;` for each tag opener it escapes (`provenance::escaped`).
      const text = (card[2] ?? "").replaceAll("&lt;", "<").trim();
      out.push({
        kind: "answer",
        text,
        of: id,
        question: question?.text ?? null,
        asker: question?.asker ?? null,
        picked: pickedIn(text, question),
        first: item.message,
      });
      continue;
    }
    if (item.kind === "message" && item.message.kind === "user_text" && item.message.from === "ovra") {
      const message = item.message;
      // An answer that only says it went as the person's message: that message shows it, never these words.
      const raw = message.text.includes("<board-entry ") ? boardEntries(message.text) : [];
      const board = raw.filter(
        (e) =>
          !(
            personAnswer(e) &&
            (e.body.trim() === ANSWER_IN_MESSAGE || said.has(e.question) || approved.has(e.body.trim()))
          ),
      );
      if (raw.length > 0 && board.length === 0) continue;
      const answers = board.filter(personAnswer);
      // A delivery that only brings the person's answers needs no note: the answers say it.
      if (answers.length === 0 || answers.length < board.length) {
        if (last?.kind === "notes") last.notes.push(note(message.text));
        else out.push({ kind: "notes", notes: [note(message.text)], first: message });
        const target = out.at(-1);
        const hint = hintLine(message.text.replace(/^Ovra: /, "")) !== null;
        quiet = hint && (starts || quiet === target) && target?.kind === "notes" ? target : null;
      } else quiet = null;
      for (const answer of answers) {
        const question = asked.get(answer.question);
        out.push({
          kind: "answer",
          text: answer.body.trim(),
          of: answer.question,
          question: question?.text ?? null,
          asker: question?.asker ?? null,
          picked: pickedIn(answer.body.trim(), question),
          first: message,
        });
      }
      continue;
    }
    if (item.kind === "message") {
      out.push(item);
      continue;
    }
    const fold = looks(item.step) ? looks : edited(item.step) ? edited : null;
    if (fold && last?.kind === "steps" && last.steps.every(fold)) last.steps.push(item.step);
    else out.push({ kind: "steps", steps: [item.step] });
  }
  return out;
}

/** The board's tool for a question (`mcp__ovra__ask`). */
const ASK = /(?:^|__)ask$/;

/**
 * Every question the conversation holds by its board id: the agent's own
 * asks (the tool's input has the words, its result the id) and questions
 * that came in board deliveries, with the part that asked.
 */
function questionsIn(messages: AgentMessage[]): Map<string, Asked> {
  const out = new Map<string, Asked>();
  const asks = new Map<string, Asked>();
  for (const message of messages) {
    if (message.kind === "tool_use" && ASK.test(message.name)) {
      const input = message.input as { question?: unknown; options?: unknown; multiple?: unknown } | null;
      const options = Array.isArray(input?.options) ? input.options.filter((o) => typeof o === "string") : [];
      if (typeof input?.question === "string")
        asks.set(message.id, {
          text: input.question,
          asker: null,
          several: input.multiple === true && options.length > 0 ? options : null,
        });
    } else if (message.kind === "tool_result" && asks.has(message.tool_use_id) && !message.is_error) {
      const id = /"question_id"\s*:\s*"([^"]+)"/.exec(message.output)?.[1];
      const ask = asks.get(message.tool_use_id);
      if (id && ask) out.set(id, ask);
    } else if (message.kind === "user_text" && message.from === "ovra" && message.text.includes("<board-entry ")) {
      for (const entry of boardEntries(message.text))
        if (entry.kind === "question")
          out.set(entry.id, {
            text: questionWords(entry.body),
            asker: partOf(entry.author),
            several: severalIn(entry.body),
          });
    }
  }
  return out;
}

/**
 * `next` with each entry that shows the same messages as `previous`'s at its
 * place replaced by that earlier object. A transcript gets new entries for
 * every message; the rows of unchanged ones then need no update at all,
 * which keeps a new message cheap in a long transcript.
 */
export function keepSame(previous: readonly Entry[], next: Entry[]): Entry[] {
  return next.map((entry, i) => {
    const old = previous[i];
    return old && same(old, entry) ? old : entry;
  });
}

function same(a: Entry, b: Entry): boolean {
  if (a.kind === "message" && b.kind === "message") return a.message === b.message;
  if (a.kind === "steps" && b.kind === "steps")
    return (
      a.steps.length === b.steps.length &&
      a.steps.every((step, i) => step.use === b.steps[i]?.use && step.result === b.steps[i]?.result)
    );
  if (a.kind === "answer" && b.kind === "answer") return a.first === b.first && a.text === b.text;
  if (a.kind === "notes" && b.kind === "notes")
    return (
      a.first === b.first &&
      a.notes.length === b.notes.length &&
      a.notes.every((n, i) => n.line === b.notes[i]?.line && n.rest === b.notes[i]?.rest)
    );
  return false;
}

/** `Read 6 files, searched 2 times`, for a fold of reads and searches; `Edited 3 files` for one of edits. */
export function foldLabel(steps: Step[]): string {
  if (steps.every((s) => kindOf(s) === "edit")) {
    const files = new Set(steps.map((s) => s.use?.call?.paths?.[0] ?? s.use?.id)).size;
    return `Edited ${files} ${files === 1 ? "file" : "files"}`;
  }
  const reads = steps.filter((s) => kindOf(s) === "read").length;
  const searches = steps.length - reads;
  const parts = [
    reads > 0 ? `read ${reads} ${reads === 1 ? "file" : "files"}` : "",
    searches > 0 ? `searched ${searches === 1 ? "once" : `${searches} times`}` : "",
  ].filter(Boolean);
  const text = parts.join(", ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/**
 * A step's label as a verb and the thing it acted on (`Ran` + `npm test`).
 * `object` is its call's (`describeTool`); empty for calls that act on no
 * code or path.
 */
export function verbAndObject(label: string, object: string): { verb: string; object: string } {
  if (object === "" || !label.endsWith(` ${object}`)) return { verb: label, object: "" };
  return { verb: label.slice(0, label.length - object.length - 1), object };
}

/** Lines in a text as a diff counts them: a final newline ends the last line, it starts none. */
const lineCount = (text: unknown): number => {
  if (typeof text !== "string" || text === "") return 0;
  const lines = text.split("\n").length;
  return text.endsWith("\n") ? lines - 1 : lines;
};

/** A step's numbers, right-aligned on its line: lines added and removed by an edit or a write. */
export function stepMeta(step: Step): string {
  if (kindOf(step) !== "edit") return "";
  const input = (step.use?.input ?? {}) as Record<string, unknown>;
  if (typeof input.new_string === "string" || typeof input.old_string === "string")
    return `+${lineCount(input.new_string)} −${lineCount(input.old_string)}`;
  // A whole file written.
  return typeof input.content === "string" ? `+${lineCount(input.content)}` : "";
}

/** How the claude CLI tells the model that a person denied or interrupted a tool call. */
const REJECTED = "The user doesn't want to proceed with this tool use";

/** Whether a person's answer said no to `use`, when the window knows (it watched the request). */
export type AnsweredNo = (use: ToolUse) => boolean;

/** Whether `step` did not run because the person denied it (or interrupted the turn). */
export function isDenied(step: Step, answeredNo: AnsweredNo = () => false): boolean {
  if (!step.result?.is_error) return false;
  return (step.use !== null && answeredNo(step.use)) || step.result.output.startsWith(REJECTED);
}

/**
 * A fold's numbers: the lines its edits added and removed together, empty for
 * reads and searches. An edit that failed or was denied changed nothing.
 */
export function foldMeta(steps: Step[]): string {
  let added = 0;
  let removed = 0;
  for (const step of steps) {
    // Failed, or not done yet (waiting for an answer): nothing changed.
    if (!step.result || step.result.is_error) continue;
    const match = /^\+(\d+)(?: −(\d+))?$/.exec(stepMeta(step));
    added += Number(match?.[1] ?? 0);
    removed += Number(match?.[2] ?? 0);
  }
  return added + removed > 0 ? `+${added} −${removed}` : "";
}

/** The first word of a tool's summary (`describeTool`), as done and while it runs. */
const VERB_FORMS: [string, string, string][] = [
  ["Run", "Ran", "Running:"],
  ["Edit", "Edited", "Editing"],
  ["Write", "Wrote", "Writing"],
  ["Read", "Read", "Reading"],
  ["Search", "Searched", "Searching"],
  ["Find", "Found", "Finding"],
  ["Fetch", "Fetched", "Fetching"],
  ["Start", "Started", "Starting"],
  ["Restart", "Restarted", "Restarting"],
  ["Message", "Messaged", "Messaging"],
  ["Stop", "Stopped", "Stopping"],
  ["List", "Listed", "Listing"],
  ["Ask", "Asked", "Asking"],
  ["Answer", "Answered", "Answering"],
  ["Mark", "Marked", "Marking"],
  ["Show", "Showed", "Showing"],
  ["Use", "Used", "Using"],
  ["Push", "Pushed", "Pushing"],
  ["Claim", "Claimed", "Claiming"],
  ["Release", "Released", "Releasing"],
  ["Post", "Posted", "Posting"],
  ["Open", "Opened", "Opening"],
  ["Go", "Went", "Going"],
  ["Reload", "Reloaded", "Reloading"],
  ["Click", "Clicked", "Clicking"],
  ["Type", "Typed", "Typing"],
  ["Press", "Pressed", "Pressing"],
  ["Wait", "Waited", "Waiting"],
  ["Close", "Closed", "Closing"],
  ["Take", "Took", "Taking"],
  ["Inspect", "Inspected", "Inspecting"],
  ["Hover", "Hovered", "Hovering"],
  ["Tap", "Tapped", "Tapping"],
  ["Scroll", "Scrolled", "Scrolling"],
  ["Drag", "Dragged", "Dragging"],
  ["Choose", "Chose", "Choosing"],
  ["Point", "Pointed", "Pointing"],
  ["Resize", "Resized", "Resizing"],
  ["Measure", "Measured", "Measuring"],
  ["Compare", "Compared", "Comparing"],
  ["Check", "Checked", "Checking"],
  ["Evaluate", "Evaluated", "Evaluating"],
  ["Swipe", "Swiped", "Swiping"],
  ["Update", "Updated", "Updating"],
  ["Install", "Installed", "Installing"],
  ["Settle", "Settled", "Settling"],
  ["Change", "Changed", "Changing"],
  ["Restore", "Restored", "Restoring"],
];
const PAST = Object.fromEntries(VERB_FORMS.map(([verb, past]) => [verb, past]));
const NOW = Object.fromEntries(VERB_FORMS.map(([verb, , now]) => [verb, now]));

/** A step's summary without what follows a colon (a worker's task, a review summary). */
function short(kind: ToolKind, action: string): string {
  const colon = action.indexOf(": ");
  return colon < 0 || kind === "execute" ? action : action.slice(0, colon);
}

function reword(action: string, words: Record<string, string>): string {
  const space = action.indexOf(" ");
  const first = space < 0 ? action : action.slice(0, space);
  const word = words[first];
  return word ? `${word}${action.slice(first.length)}` : action;
}

/**
 * A step in a few words: `Ran npm test`, `Started part docs`. `action` is
 * its call's summary (`describeTool`).
 */
export function stepLabel(step: Step, action: string): string {
  if (!step.use) return step.result?.is_error ? "Tool failed" : "Tool finished";
  const few = short(kindOf(step), action);
  // A call that failed did not do what it says: no past tense.
  if (!step.result || step.result.is_error) return few;
  // A command sent to the background has only started: "Started npm run dev", not "Ran".
  const input = step.use.input as { run_in_background?: unknown } | null;
  if (kindOf(step) === "execute" && input?.run_in_background === true) return few.replace(/^Run\b/, "Started");
  return reword(few, PAST);
}

export function stepIcon(step: Step): IconName {
  switch (kindOf(step)) {
    case "execute":
      return "terminal";
    case "edit":
    case "read":
      return "file";
    case "search":
      return "search";
    case "subagent":
      return "agent";
    default:
      if (step.use?.name.startsWith("mcp__ovra__browser_")) return "globe";
      return step.use?.name.startsWith("mcp__ovra__") ? "agent" : "more";
  }
}

/**
 * What a session that works does right now: the tool it runs, writing,
 * thinking or starting; `null` when it waits for someone.
 */
export function liveStep(
  status: AgentStatus,
  messages: AgentMessage[],
  writing: boolean,
  root: string | null = null,
): string | null {
  if (status.state === "starting") return "Starting";
  if (status.state !== "working") return null;
  // Only this turn's calls: one an interrupt cut off never gets a result.
  const done = new Set<string>();
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i];
    if (!m || m.kind === "turn_end" || m.kind === "user_text") break;
    if (m.kind === "tool_result") done.add(m.tool_use_id);
    else if (m.kind === "tool_use" && !done.has(m.id))
      return reword(short(m.call?.kind ?? "other", describeTool(m.name, m.input, inFolder(m.call, root)).action), NOW);
  }
  return writing ? "Writing" : "Thinking";
}

/**
 * A tool call with the files it names relative to `root`, the session's
 * folder (the project, or a worker's copy): agents send absolute paths,
 * whose start says nothing and pushes the file name out of sight.
 */
export function inFolder(call: ToolCall | undefined, root: string | null): ToolCall | undefined {
  if (!root || !call?.paths) return call;
  const base = root.endsWith("/") ? root : `${root}/`;
  const paths = call.paths.map((path) =>
    path.startsWith(base) && path.length > base.length ? path.slice(base.length) : path,
  );
  return { ...call, paths };
}

/**
 * What the agent did between two messages: its steps and what Ovra told it
 * meanwhile (the board's news, parts' reviews), drawn as one fold in the
 * task sheet. `first`: the first message in it, for its turn.
 */
export type Burst = { kind: "burst"; steps: Step[]; notes: Note[]; first: AgentMessage };

/** The first message of a run of steps or notes. */
function firstOf(entry: Extract<Entry, { kind: "steps" | "notes" }>): AgentMessage | undefined {
  return entry.kind === "notes" ? entry.first : (entry.steps[0]?.use ?? entry.steps[0]?.result ?? undefined);
}

/** A note the person reads as their own message's part (what they added, their commands' output): never folded away. */
const own = (entry: Entry) =>
  entry.kind === "notes" &&
  entry.notes.some(
    (n) => n.line === "Context sent" || n.line.startsWith("Your command") || n.line.startsWith("Output of your"),
  );

/**
 * Entries with every run of steps and Ovra's notes between two messages
 * joined into one burst (redesign plan, T2: "one fold per burst of work";
 * owner, 2026-12-06: one quiet line between two messages, not three). A run
 * of one step stays as it is: one line already.
 */
export function bursts(list: readonly Entry[]): (Entry | Burst)[] {
  const out: (Entry | Burst)[] = [];
  for (const entry of list) {
    const last = out.at(-1);
    const joins = (entry.kind === "steps" || entry.kind === "notes") && !own(entry);
    if (!joins) {
      out.push(entry);
      continue;
    }
    const steps = entry.kind === "steps" ? entry.steps : [];
    const notes = entry.kind === "notes" ? entry.notes : [];
    if (last?.kind === "burst") {
      last.steps.push(...steps);
      last.notes.push(...notes);
    } else if ((last?.kind === "steps" || last?.kind === "notes") && !own(last)) {
      const first = firstOf(last) ?? (firstOf(entry) as AgentMessage);
      out[out.length - 1] = {
        kind: "burst",
        steps: [...(last.kind === "steps" ? last.steps : []), ...steps],
        notes: [...(last.kind === "notes" ? last.notes : []), ...notes],
        first,
      };
    } else out.push(entry);
  }
  return out;
}

const DID: [ToolKind, (n: number, steps: Step[]) => string][] = [
  ["edit", (_, steps) => count(new Set(steps.map((s) => s.use?.call?.paths?.[0] ?? s.use?.id)).size, "edited", "file")],
  ["delete", (n) => count(n, "deleted", "file")],
  ["move", (n) => count(n, "moved", "file")],
  ["execute", (n) => count(n, "ran", "command")],
  ["read", (n) => count(n, "read", "file")],
  ["search", (n) => `searched ${n === 1 ? "once" : `${n} times`}`],
  ["fetch", (n) => count(n, "opened", "page")],
  ["subagent", (n) => count(n, "asked", "helper agent")],
  ["other", (n, steps) => toolsUsed(n, steps)],
];

/** `input` without a session id as `agent_id` ("s9"): a summary has no names to put in its place, and the person never sees ids. */
function withoutSession(input: unknown): unknown {
  if (typeof input !== "object" || input === null) return input;
  const { agent_id, ...rest } = input as Record<string, unknown>;
  return typeof agent_id === "string" && /^s\d+$/.test(agent_id) ? rest : input;
}

/** Tools of no shared kind by what they did ("read the board twice"), or "used 5 tools" when that is more than three things. */
function toolsUsed(n: number, steps: Step[]): string {
  const said = new Map<string, number>();
  for (const step of steps) {
    const use = step.use;
    const label = use ? stepLabel(step, describeTool(use.name, withoutSession(use.input), use.call).action) : "";
    said.set(label, (said.get(label) ?? 0) + 1);
  }
  if (said.size > 3 || said.has("")) return count(n, "used", "tool");
  return [...said]
    .map(([label, times]) => {
      const lower = label.charAt(0).toLowerCase() + label.slice(1);
      return times === 1 ? lower : `${lower} ${times === 2 ? "twice" : `${times} times`}`;
    })
    .join(", ");
}

function count(n: number, verb: string, noun: string): string {
  return `${verb} ${n} ${n === 1 ? noun : `${noun}s`}`;
}

const IMAGE = /\.(?:png|jpe?g|gif|webp|heic)$/i;

/** A command that worked, then a read of the image it wrote: one screenshot. */
function shotPair(command: Step, read: Step | undefined): boolean {
  const path = read?.use?.call?.paths?.[0];
  if (!read || !path || !IMAGE.test(path) || kindOf(read) !== "read" || read.result?.is_error) return false;
  const name = path.slice(path.lastIndexOf("/") + 1);
  return (
    kindOf(command) === "execute" &&
    command.result !== null &&
    !command.result.is_error &&
    JSON.stringify(command.use?.input ?? "").includes(name)
  );
}

/** A burst's steps with each run of "command, then read its screenshot" as one item (owner, 2026-12-04). */
export type Run =
  | { kind: "step"; step: Step }
  | { kind: "shots"; steps: Step[] }
  | { kind: "same"; steps: Step[]; label: string };

export function shotRuns(steps: Step[]): Run[] {
  const out: Run[] = [];
  for (let i = 0; i < steps.length; i++) {
    const step = steps[i] as Step;
    const next = steps[i + 1];
    if (next && shotPair(step, next)) {
      const last = out.at(-1);
      if (last?.kind === "shots") last.steps.push(step, next);
      else out.push({ kind: "shots", steps: [step, next] });
      i++;
    } else out.push({ kind: "step", step });
  }
  return out;
}

/** Kinds whose steps differ only in what they act on: a run of them is one line ("Ran 8 commands"). */
const ALIKE = new Set<ToolKind>(["execute", "read", "search", "edit"]);

/** A step that worked, put in a person's words without names (`toolsUsed`); null when it failed, waits, or shows a picture. */
function doneLabel(step: Step): string | null {
  const use = step.use;
  if (!use || !step.result || step.result.is_error || shotIds(use.name, step.result.output).length > 0) return null;
  return stepLabel(step, describeTool(use.name, withoutSession(use.input), use.call).action);
}

/**
 * A burst's steps as the person reads them (owner, 2026-12-08): runs of
 * "command, then read its screenshot" (`shotRuns`), the same step again and
 * again as one line ("Swiped on the simulator 3 times"), and three or more
 * commands, reads, searches or edits in a row as one ("Ran 8 commands").
 * Only steps that worked join: a failure, a step still running and one with
 * a picture stay in sight.
 */
export function stepRuns(steps: Step[]): Run[] {
  const out: Run[] = [];
  const runs = shotRuns(steps);
  const labels = runs.map((run) => (run.kind === "step" ? doneLabel(run.step) : null));
  // A helper agent's steps never join the agent's own.
  const keyOf = (step: Step, label: string) => {
    const kind = kindOf(step);
    return `${step.use?.parent ?? ""}\n${ALIKE.has(kind) ? kind : `${step.use?.name}\n${label}`}`;
  };
  for (let i = 0; i < runs.length; ) {
    const run = runs[i] as Run;
    const label = labels[i];
    if (run.kind !== "step" || label == null) {
      out.push(run);
      i++;
      continue;
    }
    const key = keyOf(run.step, label);
    const group: Step[] = [run.step];
    const said = new Set([label]);
    let j = i + 1;
    for (; j < runs.length; j++) {
      const next = runs[j] as Run;
      const nextLabel = labels[j];
      if (next.kind !== "step" || nextLabel == null || keyOf(next.step, nextLabel) !== key) break;
      group.push(next.step);
      said.add(nextLabel);
    }
    const sub = run.step.use?.parent ? "Subagent: " : "";
    if (said.size === 1 && group.length > 1) {
      const times = group.length === 2 ? "twice" : `${group.length} times`;
      out.push({ kind: "same", steps: group, label: `${sub}${label} ${times}` });
    } else if (group.length >= 3) {
      const kind = kindOf(run.step);
      const line = kind === "execute" ? count(group.length, "Ran", "command") : foldLabel(group);
      out.push({ kind: "same", steps: group, label: `${sub}${line}` });
    } else {
      out.push(...group.map((step): Run => ({ kind: "step", step })));
    }
    i = j;
  }
  return out;
}

/** How many steps some runs hold: a folded run counts each of its steps. */
export function stepsIn(runs: Run[]): number {
  return runs.reduce((n, run) => n + (run.kind === "step" ? 1 : run.steps.length), 0);
}

/** A run of screenshots in one line: "Took 6 screenshots". */
export function shotsLabel(steps: Step[]): string {
  const n = steps.length / 2;
  return n === 1 ? "Took a screenshot" : `Took ${n} screenshots`;
}

/**
 * A burst in one line, in the order of what matters: "Edited 9 files, ran 4
 * commands, 1 failed". A step the person denied did not happen: it is
 * counted as denied, not as an edit or a command, nor as a failure.
 */
export function burstLabel(all: Step[], answeredNo?: AnsweredNo): string {
  const parts: string[] = [];
  const pairs = shotRuns(all).flatMap((run) => (run.kind === "shots" ? [run.steps] : []));
  const shots = pairs.reduce((n, steps) => n + steps.length / 2, 0);
  if (shots > 0) parts.push(shots === 1 ? "took a screenshot" : `took ${shots} screenshots`);
  const paired = new Set(pairs.flat());
  const steps = all.filter((s) => !paired.has(s));
  const denied = steps.filter((s) => isDenied(s, answeredNo));
  // A step still waiting for its answer, or still running, has not happened yet: no past tense for it.
  const open = steps.filter((s) => s.use !== null && s.result === null && !denied.includes(s));
  const done = steps.filter((s) => !denied.includes(s) && !open.includes(s));
  // A tool of no shared kind that failed did not do what its words say ("Answer a question"): only "1 failed" counts it.
  for (const [kind, say] of DID) {
    const of = done.filter((s) => kindOf(s) === kind && !(kind === "other" && s.result?.is_error));
    if (of.length > 0) parts.push(say(of.length, of));
  }
  const failed = done.filter((s) => s.result?.is_error).length;
  if (failed > 0) parts.push(`${failed} failed`);
  if (denied.length > 0) parts.push(`${denied.length} denied`);
  if (open.length > 0) parts.push(`${open.length} not done yet`);
  const text = parts.join(", ") || "Thought it over";
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** A burst in one line: what the agent did, then what came in meanwhile ("Started 2 parts · Part docs asked you"). */
export function burstLine(burst: Burst, answeredNo?: AnsweredNo, title?: Title): string {
  const did = burst.steps.length > 0 ? burstLabel(burst.steps, answeredNo) : "";
  const came = burst.notes.length > 0 ? notesLabel(burst.notes, title) : "";
  return [did, came].filter(Boolean).join(" · ");
}

/**
 * What a working session does now, in a few words with "-ing": the core's
 * `activity` when it said, else read from the transcript (`liveStep`).
 */
export function nowLine(
  status: AgentStatus,
  activity: Activity | undefined,
  messages: AgentMessage[],
  writing: boolean,
  root: string | null = null,
): string | null {
  if (status.state === "working" && activity)
    return reword(
      short(activity.call.kind, describeTool(activity.name, {}, inFolder(activity.call, root)).action),
      NOW,
    );
  return liveStep(status, messages, writing, root);
}

/**
 * A turn that has shown nothing yet: the agent works, writes no text and
 * runs nothing, and has said or done nothing since the person's last
 * message. The conversation itself then says "Thinking", as the
 * Coordinator's does; the line above the reply box takes over once a step runs.
 */
export function thinkingFirst(
  status: AgentStatus,
  activity: Activity | undefined,
  messages: AgentMessage[],
  writing: boolean,
): boolean {
  if (nowLine(status, activity, messages, writing) !== "Thinking") return false;
  for (let i = messages.length - 1; i >= 0; i--) {
    const kind = messages[i]?.kind;
    if (kind === "user_text") return true;
    if (kind === "assistant_text" || kind === "tool_use" || kind === "tool_result") return false;
  }
  return true;
}
