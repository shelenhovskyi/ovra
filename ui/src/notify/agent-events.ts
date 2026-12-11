// Turns agent events into notifications: permission requests need the
// person (one toast for all of them, with a count), a finished turn waits
// for them, a failure is an error. A task's
// sessions (its coordinator and workers) finish together: one notification
// when none of them works any more, never one per session while others run.
// A turn that ended while its agent's work runs in the background (a long run,
// a test run) is not the end either: the agent goes on once that work ends.

import { failedLabel } from "../agents/errors";
import { agentPrefs } from "../agents/prefs.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { describeTool } from "../approvals/describe";
import { plainError } from "../kit/plain-error";
import { atWork, worksInBackground } from "../kit/status";
import type { AgentStatus, PermissionId, PermissionRequest, ProjectId, SessionId, Task, TaskId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { Notifier } from "./notifier.svelte";
import { doneSound } from "./sound";

/** How long a turn that waited for background work waits for its agent to go on (the core's `SETTLE`). */
export const SETTLE_MS = 5000;

/** The key of the one toast for all waiting approvals. */
export const APPROVALS_KEY = "permissions";

/**
 * Listens until the returned function is called. `review` shows one pending request; `openReview`
 * shows what a task changed: `lead` is the session it opens on.
 */
export function watchAgents(
  transport: Transport,
  notifier: Notifier,
  review: (id: PermissionId) => void,
  openReview: (lead: SessionId) => void,
): () => void {
  const sessions = agentSessions(transport);
  const last = new Map<SessionId, AgentStatus["state"]>();
  const name = (id: SessionId) => sessions.name(id);
  const state = (id: SessionId) => last.get(id) ?? sessions.byId.get(id)?.status.state;
  /** The session of the list row that shows `id`: its task's, for a part. */
  const lead = (id: SessionId): SessionId => {
    const role = sessions.roles.get(id);
    return role?.kind === "worker" && role.coordinator !== null ? role.coordinator : id;
  };
  /** What a toast about `id` names and which row shows it. */
  const of = (id: SessionId) => ({ subject: name(id), about: [lead(id)] });
  const busy = (id: SessionId) => ["starting", "working", "waiting_for_approval"].includes(state(id) ?? "");
  /** Its turn ended, but work it left in the background still runs: it goes on after that work. */
  const behind = (id: SessionId) => {
    const info = sessions.byId.get(id);
    return state(id) === "idle" && info !== undefined && worksInBackground(info);
  };
  /** Sessions whose background work ended while idle, and when to look at them (the core's settle). */
  const settling = new Map<SessionId, ReturnType<typeof setTimeout>>();
  /** Sessions with work in the background, as their last list said. */
  const working = new Set([...sessions.byId.values()].filter(worksInBackground).map((s) => s.id));
  const unsettle = (id: SessionId) => {
    clearTimeout(settling.get(id));
    settling.delete(id);
  };
  /** The coordinator behind each task's "to review" toast, to see when nothing waits any more. */
  const taskToasts = new Map<string, SessionId>();
  /** A task is done: the chime, when the person turned it on. */
  const chime = () => {
    if (agentPrefs.doneSound) doneSound.play();
  };

  /**
   * The task `session` belongs to, asked of the core: the roles known here may lag behind a spawn.
   * One agent in its own copy has no coordinator and is told about like any one session.
   */
  async function taskOf(
    project: ProjectId,
    session: SessionId,
  ): Promise<(Task & { coordinator: SessionId }) | undefined> {
    try {
      const { data } = await transport.call({ method: "orchestration.list", params: { project } });
      return data.find(
        (t): t is Task & { coordinator: SessionId } =>
          t.coordinator !== null && (t.coordinator === session || t.workers.some((w) => w.session === session)),
      );
    } catch {
      return undefined; // A front end without tasks.
    }
  }

  async function finished(project: ProjectId, session: SessionId): Promise<void> {
    const task = await taskOf(project, session);
    if (!task) {
      if (state(session) !== "idle" || behind(session)) return;
      // Its title may come with the list; what it changed, with its review.
      await sessions.named(project, session);
      await sessions.loadReviews(project);
      if (!sessions.transcripts.has(session)) await sessions.loadTranscript(session).catch(() => {});
      // It may have started again, or failed, meanwhile.
      if (state(session) !== "idle" || behind(session)) return;
      // A turn that ended in an error is not done, though claude ends it like any other.
      const info = sessions.byId.get(session);
      const transcript = sessions.transcripts.get(session);
      if (info && failedLabel(info.status, transcript) !== null) {
        const error = [...(transcript ?? [])].reverse().find((m) => m.kind === "error");
        notifier.notify(
          {
            key: `session:${session}`,
            level: "error",
            ...of(session),
            text: `${name(session)} failed.${error?.kind === "error" ? ` ${plainError(error.message)}` : ""}`,
          },
          "Agent stopped",
        );
        return;
      }
      // The person stopped it: they know, and it did not finish.
      if (info?.turn_stopped) return;
      const changed = sessions.changes(session).length;
      notifier.notify({
        key: `session:${session}`,
        level: "info",
        ...of(session),
        ...(changed > 0
          ? {
              text: `${name(session)} is ready for review: ${changed === 1 ? "1 file" : `${changed} files`} changed.`,
              action: { label: "Review", run: () => openReview(session) },
              review: true,
            }
          : { text: `${name(session)} is done.` }),
      });
      chime();
      return;
    }
    const members = [task.coordinator, ...task.workers.map((w) => w.session)];
    // A worker whose setup failed waits for Retry or Start anyway: the task waits on the person.
    const setupFailed = task.workers.filter((w) => state(w.session) === "preparing" && w.setup?.failed);
    const stuck = new Set(setupFailed.map((w) => w.session));
    // A worker waiting for a free agent, or being prepared, has not started: the task is not done.
    const unfinished = (id: SessionId) => {
      const info = sessions.byId.get(id);
      return info !== undefined && atWork(info, stuck.has(id));
    };
    if (members.some(unfinished)) return;
    await sessions.loadReviews(project);
    if (members.some(unfinished)) return;
    const title = sessions.byId.get(task.coordinator)?.title || "A task";
    if (setupFailed.length > 0) {
      const which = setupFailed.length === 1 ? (setupFailed[0]?.name ?? "") : `${setupFailed.length} agents`;
      notifier.notify(
        {
          key: `task:${task.id}`,
          level: "attention",
          subject: title,
          about: [task.coordinator],
          text: setupFailed.every((w) => w.setup?.allow)
            ? `${title}: setup steps wait for your approval for ${which}`
            : `${title}: setup failed for ${which}`,
        },
        "Setup failed",
      );
      return;
    }
    const waiting = sessions.waitingInTask(task.coordinator);
    // Its lead waits for the person's answer and goes on after it: nothing is ready to review or done yet,
    // and Needs you says what waits.
    if (await asksPerson(task.id)) return;
    if (members.some(unfinished)) return;
    if (waiting > 0) taskToasts.set(`task:${task.id}`, task.coordinator);
    notifier.notify({
      key: `task:${task.id}`,
      level: "info",
      about: [task.coordinator],
      subject: waiting > 0 ? title : name(task.coordinator),
      ...(waiting > 0
        ? {
            text: `${title}: ${waiting === 1 ? "1 change" : `${waiting} changes`} to review`,
            action: {
              label: "Review",
              run: () => openReview(task.coordinator),
            },
            review: true,
          }
        : { text: `${name(task.coordinator)} is done.` }),
    });
    chime();
  }

  /** Whether `task`'s board holds a question to the person nobody answered yet. */
  async function asksPerson(task: TaskId): Promise<boolean> {
    try {
      const { data } = await transport.call({ method: "board.list", params: { task } });
      const answered = new Set(data.entries.flatMap((e) => (e.body.kind === "answer" ? [e.body.question] : [])));
      return data.entries.some((e) => e.body.kind === "question" && e.body.to.kind === "person" && !answered.has(e.id));
    } catch {
      return false; // A core without boards.
    }
  }

  /** Requests still waiting, oldest first: one answered while its name loads gets no toast. */
  const pending = new Map<PermissionId, PermissionRequest>();

  /** Who asks and what, as the toast and its stand-in say it. */
  const asks = (request: PermissionRequest) =>
    `${name(request.session)} needs you: ${describeTool(request.tool, request.input, request.call).action}`;

  /**
   * The one approvals toast: the request itself while it is alone, else how many wait. The
   * system notifications for requests are one per task (`need-notices.ts`), not this one.
   */
  function approvalsToast(): void {
    const [first] = pending.values();
    if (!first) {
      notifier.dismissKey(APPROVALS_KEY);
      return;
    }
    const text = pending.size === 1 ? asks(first) : `${pending.size} requests need you`;
    const about = [...new Set([...pending.values()].map((r) => lead(r.session)))];
    notifier.notify(
      {
        key: APPROVALS_KEY,
        level: "attention",
        text,
        ...(pending.size === 1 ? { subject: name(first.session) } : {}),
        about,
        action: { label: "Show", run: () => review(first.id) },
      },
      "Approval needed",
      false,
    );
  }

  /**
   * A review was decided (Keep, Discard, sent back), here or on another
   * screen: a "done, Review" toast whose changes no longer wait goes.
   */
  async function decided(project: ProjectId): Promise<void> {
    await sessions.loadReviews(project);
    for (const toast of notifier.toasts) {
      if (!toast.review) continue;
      const session = toast.key?.startsWith("session:") ? toast.key.slice("session:".length) : null;
      const coordinator = toast.key ? taskToasts.get(toast.key) : undefined;
      const stale =
        (session !== null && !sessions.waitsForReview(session)) ||
        (coordinator !== undefined && sessions.waitingInTask(coordinator) === 0);
      if (stale && toast.key) {
        notifier.dismissKey(toast.key);
        taskToasts.delete(toast.key);
      }
    }
  }

  async function requested(request: PermissionRequest): Promise<void> {
    pending.set(request.id, request);
    // A session that just started may not have its title or task yet.
    await sessions.named(request.project, request.session);
    if (!pending.has(request.id)) return;
    approvalsToast();
    notifier.asked = { id: request.id, text: asks(request) };
  }

  const unlisten = transport.onEvent((event) => {
    switch (event.type) {
      case "permissions.requested":
        void requested(event.data);
        break;
      case "review.changed":
        void decided(event.data.project);
        break;
      case "permissions.resolved":
        if (pending.delete(event.data.id)) approvalsToast();
        break;
      case "agents.background": {
        const { session } = event.data;
        const info = sessions.byId.get(session);
        const works = worksInBackground({ background: event.data.jobs });
        const worked = working.has(session);
        if (works) working.add(session);
        else working.delete(session);
        unsettle(session);
        // Its turn waited for this work, which is all gone: unless the agent goes on by itself (a
        // long run's end wakes it), its turn is over after the moment the core waits too.
        if (worked && !works && info && state(session) === "idle") {
          settling.set(
            session,
            setTimeout(() => {
              settling.delete(session);
              if (state(session) === "idle") void finished(info.project, session);
            }, SETTLE_MS),
          );
        }
        break;
      }
      case "agents.status": {
        const { session, project, status } = event.data;
        unsettle(session);
        const before = last.get(session);
        last.set(session, status.state);
        const task = sessions.roles.get(session)?.task;
        // Work again (or ask again): an earlier "done" or "stopped" is no longer true.
        if (busy(session)) {
          notifier.dismissKey(`session:${session}`);
          if (task) notifier.dismissKey(`task:${task}`);
        }
        if (status.state === "idle" && (before === "working" || before === "waiting_for_approval")) {
          void finished(project, session);
        } else if (status.state === "failed") {
          notifier.notify(
            {
              key: `session:${session}`,
              level: "error",
              ...of(session),
              text: `${name(session)} failed. ${plainError(status.message)}`,
            },
            "Agent failed",
          );
        }
        break;
      }
    }
  });
  return () => {
    unlisten();
    for (const timer of settling.values()) clearTimeout(timer);
    settling.clear();
  };
}
