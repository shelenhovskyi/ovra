// The Coordinator conversation as Markdown blocks (agents/export.ts makes the
// document): the person's messages, its answers, the tasks it started and
// its reports on them, as the page shows them.

import type { Said } from "../agents/export";
import { WORD } from "../kit/status";
import type { CoordinatorEntry, SessionId } from "../lib/protocol";
import { keptWords, reportView } from "./report";

export function coordinatorBlocks(entries: readonly CoordinatorEntry[], title: (session: SessionId) => string): Said[] {
  return entries.map((entry) => blockOf(entry, title));
}

function blockOf(entry: CoordinatorEntry, title: (session: SessionId) => string): Said {
  switch (entry.kind) {
    case "fresh":
      return { who: "You", text: "_Started a new conversation._" };
    case "you":
      return { who: "You", text: entry.text };
    case "reply":
      return { who: "Coordinator", text: entry.text };
    case "started":
      return { who: "Coordinator", text: `Started "${title(entry.session)}".` };
    case "resumed": {
      const went = (entry.sessions ?? []).map((s) => `Continued "${title(s)}".`);
      const left = (entry.not_resumed ?? []).map((m) => `Could not continue "${title(m.session)}": ${m.reason}`);
      return { who: "Coordinator", text: [...went, ...left].join("\n\n") };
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
    case "not_started":
      return { who: "Coordinator", text: `Could not start it: ${entry.message}` };
    case "report": {
      const view = reportView(entry.items, entry.working ?? [], title);
      const rows = view.rows.map(({ item, key }) => {
        const text = item.text ?? (item.outcome.state === "failed" ? item.outcome.message : "");
        const kept = keptWords(item.kept);
        return `- ${WORD[key]}: "${title(item.session)}"${text ? `. ${text.replace(/\s+/g, " ").trim()}` : ""}${kept ? ` ${kept}` : ""}`;
      });
      const working =
        view.working.length > 0 ? `\n\nStill working: ${view.working.map((s) => `"${title(s)}"`).join(", ")}.` : "";
      return { who: "Coordinator", text: `${view.lead}\n\n${rows.join("\n")}${working}` };
    }
  }
}
