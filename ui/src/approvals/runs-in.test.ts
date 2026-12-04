import { expect, it } from "vitest";
import type { PermissionRequest, Project } from "../lib/protocol";
import { leaves, runsAway, runsIn } from "./runs-in";

const COPY = "/Users/me/spark-ios/.ovra/worktrees/t1";

it("finds the folder a command moves to outside its own", () => {
  expect(leaves("cd /Users/me/aidd-desk/.claude/worktrees/chat-copy && cat src/a.ts", COPY)).toBe(
    "/Users/me/aidd-desk/.claude/worktrees/chat-copy",
  );
  expect(leaves('ls; cd "/tmp/x y" || true', COPY)).toBe("/tmp/x y");
  expect(leaves("git -C ../../.. status", COPY)).toBe("/Users/me/spark-ios");
  expect(leaves("FOO=1 pushd ~/elsewhere", COPY)).toBe("~/elsewhere");
  expect(leaves("cd", COPY)).toBe("~");
  expect(leaves("cd -", COPY)).toBe("the folder it was in before");
});

it("stays quiet for a command that stays in its folder", () => {
  expect(leaves("cd src && cargo test 2>&1 | tail", COPY)).toBeNull();
  expect(leaves(`cd ${COPY} && ls`, COPY)).toBeNull();
  expect(leaves("echo cd /etc && git status", COPY)).toBeNull();
  expect(leaves("cd sub/../other", COPY)).toBeNull();
});

const project = { id: "p1", name: "spark-ios" } as Project;
const request = (command: string, over: Partial<PermissionRequest> = {}): PermissionRequest => ({
  id: "q1",
  session: "s1",
  project: "p1",
  cwd: COPY,
  tool: "Bash",
  input: { command },
  title: null,
  ...over,
});

it("says where a request runs, naming a folder it leaves for", () => {
  expect(runsIn(request("ls"), "isolated", project)).toBe("its copy of spark-ios");
  expect(runsIn(request("cd /Users/me/aidd-desk && git worktree add x"), "isolated", project)).toBe(
    "/Users/me/aidd-desk, outside its copy of spark-ios",
  );
  expect(runsIn(request("ls", { project: "p2" }), "direct", project)).toBe("your folder another project");
  expect(runsIn(request("cd /x"), undefined, project)).toBe("/x, outside its folder");
});

it("tells the Needs you list only what is not the usual place", () => {
  expect(runsAway(request("ls"), "isolated", project)).toBe("");
  expect(runsAway(request("cd /x && ls"), "isolated", project)).toBe("/x, outside its copy of spark-ios");
  expect(runsAway(request("ls", { project: "p2" }), "isolated", project)).toBe("its copy of another project");
});
