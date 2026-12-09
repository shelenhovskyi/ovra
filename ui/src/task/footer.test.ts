import { describe, expect, it } from "vitest";
import { review } from "../inbox/fake-review";
import type { PermissionRequest } from "../lib/protocol/permissions";
import { askedInAnswer, type FooterKind, type FooterState, footerBox, RESULT_MS } from "./footer";

const request: PermissionRequest = { id: "q1", session: "s1", project: "p1", tool: "Bash", input: {}, title: null };
const site = { page: "pg1", session: "s1", origin: "https://www.example.com" };
const question = {
  id: "b1",
  author: { kind: "coordinator" as const },
  body: { kind: "question" as const, to: { kind: "person" as const }, text: "Which?" },
};

function state(change: Partial<FooterState> = {}): FooterState {
  return {
    status: { state: "working" },
    resumable: false,
    interrupted: false,
    approval: null,
    question: null,
    signedOut: null,
    setupFailed: false,
    planReady: false,
    decision: null,
    partsAsk: [],
    partsReview: [],
    turnFailed: false,
    planWait: null,
    report: false,
    answered: null,
    moved: false,
    now: 10_000,
    ...change,
  };
}

const kind = (change: Partial<FooterState>): FooterKind => footerBox(state(change)).kind;

describe("footer", () => {
  it("shows exactly one box for every state, the most pressing first", () => {
    const idle = { state: "idle" } as const;
    const rows: [Partial<FooterState>, FooterKind][] = [
      [{}, "composer"],
      [{ status: idle }, "composer"],
      [{ approval: request, question, signedOut: "Signed out" }, "approval"],
      [{ question, signedOut: "Signed out" }, "question"],
      // A site the task's browser waits to open is asked here with Allow and Deny, before its board's questions.
      [{ approval: request, site }, "approval"],
      [{ site, question }, "site"],
      // A part's request is answered in its own conversation: the task says which parts wait.
      [{ partsAsk: ["w1"], signedOut: "Signed out", decision: review("r1") }, "parts-ask"],
      [{ approval: request, partsAsk: ["w1"] }, "approval"],
      [{ signedOut: "Signed out", setupFailed: true }, "signed-out"],
      [{ setupFailed: true, decision: review("r1") }, "setup-failed"],
      [{ decision: review("r1"), partsReview: [review("r2")], status: idle, planReady: true }, "decision"],
      [{ partsReview: [review("r2")], status: idle, report: true }, "parts-review"],
      [{ status: { state: "stopped" }, resumable: true, interrupted: true }, "resume"],
      // Finished before Ovra quit: the usual reply box, which resumes it.
      [{ status: { state: "stopped" }, resumable: true, idleAtQuit: true }, "composer"],
      [{ status: { state: "stopped" }, resumable: true }, "resume"],
      [{ status: { state: "failed", message: "exited" } }, "ended"],
      [{ status: idle, planReady: true, report: true, turnFailed: true }, "plan"],
      // A plan that is not ready yet: the agent still writes it.
      [{ planReady: true }, "composer"],
      [{ status: idle, report: true, turnFailed: true }, "research"],
      [{ status: idle, turnFailed: true }, "error"],
      // The plan's limit: Ovra goes on by itself, and says when, rather than offering Retry.
      [{ status: idle, turnFailed: true, planWait: 50_000 }, "plan-wait"],
      [{ planWait: 50_000 }, "composer"],
      [{ status: idle, approval: request, planWait: 50_000 }, "approval"],
    ];
    expect(rows.map(([change]) => kind(change))).toEqual(rows.map(([, want]) => want));
  });

  it("keeps the result line where the buttons were until the task moves on or something else waits", () => {
    const answered = { text: "Allowed", at: 10_000 };
    expect(footerBox(state({ answered, now: 10_000 }))).toEqual({ kind: "result", text: "Allowed" });
    // Something new waits at once: the line stays for RESULT_MS first, so a double click lands on no button.
    expect(kind({ answered, approval: request, now: 10_000 + RESULT_MS - 1 })).toBe("result");
    expect(kind({ answered, approval: request, now: 10_000 + RESULT_MS })).toBe("approval");
    // Nothing else waits: the line stays until the task moves on.
    expect(kind({ answered, now: 99_000 })).toBe("result");
    expect(kind({ answered, moved: true, now: 99_000 })).toBe("composer");
  });
});

describe("askedInAnswer", () => {
  const report = "Done the parser.\n\n## Needs you\n\n1. Keep the old flag or drop it?\n\n## Checked\n\n- tests pass";
  const ask = (text: string, kind: "coordinator" | "ovra" = "coordinator") => ({
    ...question,
    author: { kind },
    body: { ...question.body, text },
  });

  it("is the lead's question its report's Needs you asks already", () => {
    expect(askedInAnswer(ask("Keep the old flag or drop it?"), report)).toBe(true);
  });

  it("is not another question, nor one without that report", () => {
    expect(askedInAnswer(ask("Which port?"), report)).toBe(false);
    expect(askedInAnswer(ask("Keep the old flag or drop it?"), null)).toBe(false);
    expect(askedInAnswer(ask("Keep the old flag or drop it?", "ovra"), report)).toBe(false);
    expect(askedInAnswer(ask("Keep the old flag or drop it?"), "Done.")).toBe(false);
  });

  it("is never a question with options: the answer leaves that card out, so the footer asks it", () => {
    const carded = ask("Keep the old flag or drop it?");
    const options = ["Keep", "Drop"];
    expect(askedInAnswer({ ...carded, body: { ...carded.body, options } }, report)).toBe(false);
  });
});
