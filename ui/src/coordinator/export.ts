// The Coordinator conversation as Markdown blocks (agents/export.ts makes the
// document): the person's messages, its answers, the tasks it started and
// its reports on them, as the page shows them: a report keeps only the rows
// the page shows (`shownReports`), and one left with none is not written.

import type { Said } from "../agents/export";
import { WORD } from "../kit/status";
import type { CoordinatorEntry, ReportItem, SessionId } from "../lib/protocol";
import { keptWords, reportView, shownReports } from "./report";
import { settingWords } from "./setup/words";

export function coordinatorBlocks(entries: readonly CoordinatorEntry[], title: (session: SessionId) => string): Said[] {
  return coordinatorRows(entries, title).map((row) => row.said);
}

/** [`coordinatorBlocks`], each with the line it shows (the phone draws some lines its own way). */
export function coordinatorRows(
  entries: readonly CoordinatorEntry[],
  title: (session: SessionId) => string,
): { entry: CoordinatorEntry; said: Said }[] {
  const shown = shownReports(entries);
  return entries.flatMap((entry): { entry: CoordinatorEntry; said: Said }[] => {
    // An edit shows only as "edited" on the line it changed; presses add no words to their reply.
    if (entry.kind === "edited" || entry.kind === "needs_acts") return [];
    if (entry.kind !== "report") return [{ entry, said: blockOf(entry, title, []) }];
    const items = shown.get(entry.id);
    return items ? [{ entry, said: blockOf(entry, title, items) }] : [];
  });
}

function blockOf(
  entry: Exclude<CoordinatorEntry, { kind: "edited" | "needs_acts" }>,
  title: (session: SessionId) => string,
  items: ReportItem[],
): Said {
  switch (entry.kind) {
    case "fresh":
      return { who: "You", text: "_Started a new conversation._" };
    case "check_in":
      return { who: "Coordinator", text: `Still on "${title(entry.session)}" after ${entry.hours} h. Keep going?` };
    case "step":
      return {
        who: "Coordinator",
        text: `"${title(entry.session)}" finished step ${entry.done} of ${entry.of}: ${entry.step}`,
      };
    case "settings":
      return { who: "Coordinator", text: entry.changes.map(settingWords).join("; ") };
    case "skill":
      return {
        who: "Coordinator",
        text: `Skill ${entry.name} for all your projects:\n\n\`\`\`markdown\n${entry.text}\n\`\`\``,
      };
    case "applied":
      return { who: "You", text: "_Applied the changes._" };
    case "digest":
      return { who: "Coordinator", text: digestText(entry.settled, entry.waiting) };
    case "next":
      return { who: "Coordinator", text: entry.steps.map((s) => `- ${s}`).join("\n") };
    case "planned":
      return { who: "Coordinator", text: `_Plan: ${entry.text}_` };
    case "remembered":
      return { who: "Coordinator", text: `_Remembered: ${entry.text}_` };
    case "lesson":
      return { who: "Coordinator", text: `_Lesson to keep: ${entry.text}_` };
    case "you":
      return { who: "You", text: entry.text };
    case "reacted":
      return { who: "You", text: entry.emoji };
    case "reply":
      return { who: "Coordinator", text: entry.text };
    case "started":
      return { who: "Coordinator", text: `Started "${title(entry.session)}".` };
    case "resumed": {
      const went = (entry.sessions ?? []).map((s) => `Continued "${title(s)}".`);
      const left = (entry.not_resumed ?? []).map((m) => `Could not continue "${title(m.session)}": ${m.reason}`);
      return { who: "Coordinator", text: [...went, ...left].join("\n\n") };
    }
    case "closed": {
      const word = entry.archived ? "Archived" : "Stopped";
      return { who: "Coordinator", text: entry.sessions.map((s) => `${word} "${title(s)}".`).join("\n\n") };
    }
    case "answered": {
      const sent = (entry.answers ?? []).map((a) => `Answered "${a.question}": ${a.answer}.`);
      const left = (entry.left ?? []).map((a) => `Left "${a.question}" for you: ${a.answer}.`);
      return { who: "Coordinator", text: [...sent, ...left].join("\n\n") };
    }
    case "decided":
      return {
        who: "Coordinator",
        text: `Answered "${entry.question}" in "${title(entry.session)}": ${entry.answer}. By your rule: "${entry.rule}"`,
      };
    case "forwarded":
      return { who: "Coordinator", text: `Passed on to "${title(entry.session)}".` };
    case "handed":
      return { who: `${entry.name} Coordinator`, text: entry.text };
    case "handed_to":
      return { who: "Coordinator", text: `Handed on: ${entry.text}` };
    case "not_started":
      return { who: "Coordinator", text: `Could not start it: ${entry.message}` };
    case "proposed":
      return { who: "Coordinator", text: "This needs a task. Shall I start it?" };
    case "report": {
      const view = reportView(items, entry.working ?? [], title);
      const rows = view.rows.map(({ item, key }) => {
        const text = item.text ?? (item.outcome.state === "failed" ? item.outcome.message : "");
        const kept = keptWords(item.kept);
        const row = `- ${WORD[key]}: "${title(item.session)}"${text ? `. ${text.replace(/\s+/g, " ").trim()}` : ""}${kept ? ` ${kept}` : ""}`;
        // A question's answer reads whole, as on the page.
        return item.answer ? `${row}\n\n${item.answer}\n` : row;
      });
      const working =
        view.working.length > 0 ? `\n\nStill working: ${view.working.map((s) => `"${title(s)}"`).join(", ")}.` : "";
      // One row is its own lead, as on the page.
      const lead = view.rows.length > 1 ? `${view.lead}\n\n` : "";
      return { who: "Coordinator", text: `${lead}${rows.join("\n")}${working}` };
    }
  }
}

/** The digest line: how many tasks settled quietly, and how many of them wait. */
function digestText(settled: number, waiting: number): string {
  const tasks = settled === 1 ? "1 task settled" : `${settled} tasks settled`;
  const wait = waiting === 1 ? "1 waits for you" : `${waiting} wait for you`;
  return waiting === 0 ? `Since my last word, ${tasks}.` : `Since my last word, ${tasks}; ${wait}.`;
}
