import { expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import type { ReviewItem } from "../lib/protocol";
import { watchAgents } from "./agent-events";
import { Notifier, type SystemNotifications } from "./notifier.svelte";

const quiet: SystemNotifications = {
  permission: () => "denied",
  request: async () => "denied",
  show: () => {},
  close: () => {},
  inForeground: () => true,
};

it("opens what an agent changed where the shell asks: the board opens the task's sheet", async () => {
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
  await vi.waitFor(() => expect(notifier.toasts.map((t) => t.text)).toEqual(["Fix the typo is done: 1 file changed."]));
  notifier.toasts[0]?.action?.run();
  expect(openReview).toHaveBeenCalledWith("s1", ["s1"]);
  stop();
});
