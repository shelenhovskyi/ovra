// Which task of this Ovra wrote a commit, for the line numbers' hover
// (task-tip.ts). Without CodeMirror, so the eager editor code can make one.

import type { ProjectId, SessionId, SessionInfo } from "../../lib/protocol";

/** The task (its session) that committed at `time` (seconds), as this Ovra knows it; null when it does not. */
export type TaskOf = (session: SessionId, time: number) => { title: string; open: () => void } | null;

/**
 * The `TaskOf` of `project` over the sessions this Ovra knows. Session ids are short, so a trailer from another
 * computer's task could name one here: only a task of this project started before that commit counts.
 */
export function knownTask(
  sessions: ReadonlyMap<SessionId, Pick<SessionInfo, "project" | "title" | "started_ms">>,
  project: ProjectId,
  open: (session: SessionId) => void,
): TaskOf {
  return (session, time) => {
    const info = sessions.get(session);
    if (!info || info.project !== project) return null;
    if (info.started_ms != null && info.started_ms > time * 1000) return null;
    return { title: info.title, open: () => open(session) };
  };
}
