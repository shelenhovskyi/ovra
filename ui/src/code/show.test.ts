import { expect, it } from "vitest";
import { Workspace } from "../shell/workspace.svelte";
import { showCode } from "./show";

it("shows the project's Code with the asked pane, once, and nothing without a project", () => {
  const workspace = new Workspace();
  showCode(workspace, "search");
  expect(workspace.place.sheet).toBeNull();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  showCode(workspace, "git");
  expect([workspace.place.sheet?.kind, workspace.sidebar]).toEqual(["code", "git"]);
  showCode(workspace);
  expect([workspace.place.sheet?.kind, workspace.sidebar]).toEqual(["code", "git"]);
});
