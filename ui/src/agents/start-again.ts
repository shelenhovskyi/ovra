// "Start again" on a finished, failed or discarded task: the new-task box
// opens with what the person first asked, what they attached to it with @
// and how it ran (agent, account, model, effort, the way it runs). They
// edit it and press Start; the old task stays as it is.

import { coordinatorThread } from "../coordinator/thread.svelte";
import { type HandOff, handOff } from "../home/hand-off.svelte";
import type { AgentMessage, CoordinatorEntry, SessionId, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { showProject } from "../shell/open-projects.svelte";
import type { Workspace } from "../shell/workspace.svelte";
import { agentSessions } from "./sessions.svelte";

/** Whether its work is over: Start again is offered. */
export function canStartAgain(info: SessionInfo, discarded: boolean): boolean {
  const state = info.status.state;
  return discarded || state === "stopped" || state === "failed" || state === "idle";
}

/**
 * What the box opens with. `role`: the task's lead is a Coordinator's;
 * `messages`: its conversation, when loaded; `entries`: its project's
 * Coordinator conversation, where a task it started has its first ask and chips.
 */
export function startAgain(
  info: SessionInfo,
  role: "coordinator" | "worker" | null,
  messages: readonly AgentMessage[] | undefined,
  entries: readonly CoordinatorEntry[],
): HandOff {
  const started = entries.find((e) => e.kind === "started" && e.session === info.id);
  const asked = started?.kind === "started" ? entries.find((e) => e.id === started.reply_to) : undefined;
  const first = messages?.find((m) => m.kind === "user_text" && m.from === "person");
  const text = asked?.kind === "you" ? asked.text : first?.kind === "user_text" ? first.text : info.title;
  return {
    text,
    how:
      role === "coordinator"
        ? "coordinator"
        : info.mode === "research"
          ? "research"
          : info.mode === "direct"
            ? "folder"
            : "solo",
    agent: info.agent,
    ...(info.account ? { account: info.account } : {}),
    model: info.model ?? null,
    effort: info.effort ?? null,
    context: asked?.kind === "you" ? (asked.context ?? []) : [],
  };
}

/**
 * Opens the new-task box for task `id` started again, in its project: its
 * first ask is read first when not loaded; its project's Coordinator
 * conversation is the one its block in the list follows.
 */
export async function startAgainFrom(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  id: SessionId,
): Promise<void> {
  const sessions = agentSessions(transport);
  const info = sessions.byId.get(id);
  if (!info) return;
  const threads = coordinatorThread(transport);
  threads.watch(info.project);
  if (!sessions.transcripts.has(id)) await sessions.loadTranscript(id).catch(() => {});
  if (workspace.project?.id !== info.project) await showProject(transport, workspace, info.project);
  const kind = sessions.roles.get(id)?.kind ?? null;
  handOff(startAgain(info, kind, sessions.transcripts.get(id), threads.entries(info.project)));
}
