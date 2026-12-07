// What a task said, for the phone: each run of steps on one line, and
// Ovra's notes to the agent on one quiet line as on the desktop, never as
// the person's own words.

import { ovraNotesLabel } from "../agents/steps";
import { describeTool, verbAndObject } from "../approvals/describe";
import type { AgentMessage } from "../lib/protocol";

/** A run of steps names this many, then counts the rest. */
const NAMED_STEPS = 2;

const REACT = "mcp__ovra__react";

type Step = { verb: string; object: string };
export type Line =
  | { key: string; kind: "error" | "note"; text: string }
  /** `message`: what the line shows, for its reactions. */
  | { key: string; kind: "you" | "agent"; text: string; message: AgentMessage }
  /** `open`: one of its steps has no result yet (it waits for Allow, or runs). */
  | { key: string; kind: "steps"; steps: Step[]; more: number; open: boolean };

/**
 * "Run ls -la, Edit README.md, 3 more" for each run of steps. `live`: the
 * session still runs (an ended one runs nothing, so a call it never answered
 * is not "still running"). `offset`: where `list` starts in the whole log,
 * for stable keys.
 */
export function lines(list: AgentMessage[], live: boolean, offset = 0): Line[] {
  const out: Line[] = [];
  let steps: Step[] = [];
  let open = false;
  let notes: string[] = [];
  const answered = new Set(list.flatMap((m) => (m.kind === "tool_result" ? [m.tool_use_id] : [])));
  const flush = (key: string) => {
    if (notes.length > 0) out.push({ key: `n${key}`, kind: "note", text: ovraNotesLabel(notes) });
    notes = [];
    if (steps.length === 0) return;
    out.push({
      key: `s${key}`,
      kind: "steps",
      steps: steps.slice(0, NAMED_STEPS),
      more: steps.length - NAMED_STEPS,
      open,
    });
    steps = [];
    open = false;
  };
  list.forEach((m, i) => {
    const key = String(offset + i);
    if (m.kind === "user_text" && m.from === "ovra") {
      if (steps.length > 0) flush(key);
      notes.push(m.text);
      return;
    }
    if (notes.length > 0) flush(`${key}-`);
    // A reaction shows as its chip, not as a step.
    if (m.kind === "tool_use" && m.name === REACT) return;
    if (m.kind === "tool_use" && !m.parent) {
      steps.push(verbAndObject(describeTool(m.name, m.input, m.call)));
      if (live && !answered.has(m.id)) open = true;
    } else if (m.kind === "interrupted") steps.push({ verb: "Stopped by you", object: "" });
    else if (m.kind === "user_text") {
      flush(key);
      out.push({ key, kind: "you", text: m.text, message: m });
    } else if (m.kind === "assistant_text" && !m.parent) {
      flush(key);
      out.push({ key, kind: "agent", text: m.text, message: m });
    } else if (m.kind === "error") {
      flush(key);
      out.push({ key, kind: "error", text: m.message });
    }
  });
  flush("end");
  return out;
}
