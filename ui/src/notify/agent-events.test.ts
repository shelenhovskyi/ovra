import { expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import type { ReviewItem } from "../lib/protocol";
import { watchAgents } from "./agent-events";
import { Notifier } from "./notifier.svelte";
import type { SystemNotifications } from "./system.svelte";

const quiet: SystemNotifications = {
  permission: () => "denied",
  request: async () => "denied",
  show: () => {},
  close: () => {},
  inForeground: () => true,
};

it("opens what an agent changed where the shell asks", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "working" });
  core.reviews = [
    { id: "r1", project: "p1", session: "s1", state: "open", files: [{ path: "a", by: "agent" }], git_changes: [] },
  ] as unknown as ReviewItem[];
  await agentSessions(core).show("p1");
  const notifier = new Notifier(quiet);
  const openReview = vi.fn();
  const stop = watchAgents(core, notifier, () => {}, openReview);
  core.status("s1", { state: "working" });
  core.status("s1", { state: "idle" });
  await vi.waitFor(() =>
    expect(notifier.toasts.map((t) => t.text)).toEqual(["Fix the typo is ready for review: 1 file changed."]),
  );
  notifier.toasts[0]?.action?.run();
  expect(openReview).toHaveBeenCalledWith("s1");
  stop();
});

it("says nothing when the person stopped the turn: it did not finish", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Stream the logs", { state: "working" });
  core.addSession("p1", "Fix the typo", { state: "working" });
  const sessions = agentSessions(core);
  await sessions.show("p1");
  const notifier = new Notifier(quiet);
  const stop = watchAgents(core, notifier, () => {}, vi.fn());
  core.status("s1", { state: "working" });
  core.status("s2", { state: "working" });
  core.message("s1", { kind: "interrupted" });
  core.status("s1", { state: "idle" });
  core.status("s2", { state: "idle" });
  await vi.waitFor(() => expect(notifier.toasts.map((t) => t.text)).toEqual(["Fix the typo is done."]), {
    timeout: 300,
  });
  expect(sessions.byId.get("s1")?.turn_stopped).toBe(true);
  // A new message clears the mark.
  core.message("s1", { kind: "user_text", text: "go on", from: "person" });
  expect(sessions.byId.get("s1")?.turn_stopped).toBe(false);
  stop();
});
