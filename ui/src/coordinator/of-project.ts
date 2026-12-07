// Which tasks a project's Coordinator page counts as its own: its project's,
// and those an agent started in another project for one of its tasks
// (`start_task`, docs/specs/tasks-in-other-projects.md), whose asks show here
// too.

import type { SessionRole } from "../agents/sessions.svelte";
import type { ProjectId, SessionInfo } from "../lib/protocol";

/** Whether the task led by the session `info` (with `role`) belongs on `project`'s Coordinator page. */
export function ofProject(
  project: ProjectId | undefined,
  info: SessionInfo | undefined,
  role: SessionRole | undefined,
): boolean {
  if (project === undefined) return false;
  if (info?.project === project) return true;
  return role?.kind === "worker" && role.serves?.project === project;
}
