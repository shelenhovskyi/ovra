import { expect, it } from "vitest";
import type { AuditEvent } from "../lib/protocol";
import { logFileName, logMarkdown, wholeLog } from "./export";
import { bash, entry, FakeAuditCore } from "./fake-audit";

it("reads every page of the log, oldest first", async () => {
  const core = new FakeAuditCore();
  core.entries = Array.from({ length: 1001 }, (_, i) => entry(i + 1, bash(true)));
  const all = await wholeLog(core, "p1");
  expect(all.map((e) => e.seq)).toEqual(core.entries.map((e) => e.seq));
  expect(core.calls).toHaveLength(3);
});

it("writes each entry with when, who, what and why, and a fence its text cannot close", () => {
  const refused = entry(
    2,
    { ...bash(false), by: { kind: "person" }, level: "edit_files", note: "Not without legal review" } as AuditEvent,
    { session: "s1" },
  );
  const odd = entry(3, { ...bash(true), input: { kind: "json", text: '{"command":"echo ```"}' } } as AuditEvent, {
    session: null,
  });
  const at = new Date(2026, 11, 2, 23, 40, 5);
  const text = logMarkdown("demo  app", [refused, odd], (s) => (s === "s1" ? "Fix the typo" : s), at);
  expect(text.split("\n").slice(0, 3)).toEqual([
    "# Activity log: demo app",
    "",
    "_Saved from Ovra 2026-12-02 23:40:05: all 2 entries, oldest first. Times are local. Ovra's own log only grows; this file is a copy._",
  ]);
  expect(text).toContain(
    "· Fix the typo · Refused Bash\n\nRefused by a person, at Access: Edit files. Their reason: “Not without legal review”",
  );
  expect(text).toContain("· Project · Allowed Bash");
  expect(text).toContain("````\necho ```\n````");
  expect(logFileName(at)).toBe("activity-log-2026-12-02.md");
});
