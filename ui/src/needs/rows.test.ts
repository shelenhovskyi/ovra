import { expect, it } from "vitest";
import type { ReviewItem } from "../lib/protocol";
import type { Need } from "./queue";
import { askLine, manyLine, rowText, waited } from "./rows";

const need = (what: Partial<Need> & Pick<Need, "kind" | "what">): Need =>
  ({ key: "k", lead: "s1", session: "s1", task: null, since: null, ...what }) as Need;

it("says what waits in one line, with the task's word", () => {
  expect(
    rowText(need({ kind: "approval", what: "site", ask: { page: "p", session: "s1", origin: "https://a.test" } })),
  ).toEqual({
    word: "wants-approval",
    line: "Wants to open https://a.test",
  });
  expect(rowText(need({ kind: "question", what: "plan" }))).toEqual({
    word: "asks-you",
    line: "Its plan waits for your approval",
  });
  const entry = {
    id: "b1",
    author: { kind: "worker", name: "run" },
    body: { kind: "question", to: { kind: "person" }, text: "Sign in as test2. It signs the other out." },
  };
  expect(rowText(need({ kind: "question", what: "question", entry } as Partial<Need> as Need)).line).toBe(
    "Asks: Sign in as test2.",
  );
  expect(rowText(need({ kind: "failed", what: "setup", message: "exit 1", allow: false })).word).toBe("setup-failed");
  // Steps new to the project wait for an Allow: an approval, never a failure.
  expect(rowText(need({ kind: "approval", what: "setup", message: "were never allowed", allow: true }))).toEqual({
    word: "wants-approval",
    line: "Its copy's setup steps wait for your approval",
  });
  expect(rowText(need({ kind: "failed", what: "failed", message: "exit 1" })).word).toBe("failed");
  const review = { files: [], check: { state: "failed", command: "just check" } } as unknown as ReviewItem;
  expect(rowText(need({ kind: "failed", what: "check", review }))).toEqual({
    word: "check-failed",
    line: "The check failed: just check",
  });
});

it("says for how long it waits once it is an hour or more, in the largest whole unit", () => {
  const now = 10 * 24 * 3600_000;
  expect(
    [0, 59_000, 12 * 60_000, 3 * 3600_000, 26 * 3600_000, 3 * 24 * 3600_000].map((ago) => waited(now - ago, now)),
  ).toEqual(["", "", "", "waiting 3 h", "waiting 1 day", "waiting 3 days"]);
  expect(waited(null, now)).toBe("");
});

it("says what an approval asks in a few words: the agent's own for a command, else the call's summary", () => {
  const request = (input: object) =>
    ({
      id: "q",
      session: "s1",
      project: "p1",
      tool: "Bash",
      input,
      title: null,
      call: { kind: "execute", command: "cd /w && uv run pytest" },
    }) as unknown as Extract<Need, { what: "tool" }>["request"];
  const tool = (input: object) => need({ kind: "approval", what: "tool", request: request(input) });
  expect(askLine(tool({ command: "cd /w && uv run pytest", description: "Run the tests via uv" }))).toEqual({
    line: "Run the tests via uv",
    whole: "cd /w && uv run pytest",
  });
  expect(askLine(tool({ command: "cd /w && uv run pytest" })).line).toBe("Run cd /w && uv run pytest");
  expect(
    askLine(need({ kind: "approval", what: "site", ask: { page: "p", session: "s1", origin: "https://a.test" } })),
  ).toEqual({ line: "Open https://a.test", whole: "https://a.test" });
});

it("says how many things of each kind wait when a task's row holds several", () => {
  const tool = need({ kind: "approval", what: "plan" } as unknown as Need);
  expect(manyLine([tool, tool, tool])).toBe("3 approvals");
  expect(manyLine([tool, need({ kind: "question", what: "plan" })])).toBe("1 approval, 1 question");
});
