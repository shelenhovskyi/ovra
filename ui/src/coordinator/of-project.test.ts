import { expect, it } from "vitest";
import type { SessionRole } from "../agents/sessions.svelte";
import type { SessionInfo } from "../lib/protocol";
import { ofProject } from "./of-project";

it("counts a project's tasks and those started elsewhere for them", () => {
  const info = (project: string) => ({ project }) as unknown as SessionInfo;
  const serving = { kind: "worker", serves: { project: "ios", task: "t1" } } as unknown as SessionRole;
  expect(ofProject("ios", info("ios"), undefined)).toBe(true);
  expect(ofProject("ios", info("backend"), serving)).toBe(true);
  expect(ofProject("android", info("backend"), serving)).toBe(false);
  expect(ofProject("ios", info("backend"), undefined)).toBe(false);
  expect(ofProject(undefined, info("ios"), undefined)).toBe(false);
});
