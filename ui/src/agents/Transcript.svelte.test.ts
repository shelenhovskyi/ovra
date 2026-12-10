import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { claudeCall } from "../approvals/claude-calls";
import type { AgentMessage, AgentStatus } from "../lib/protocol";
import { peeking } from "../viewers/peek.svelte";
import { agentPrefs } from "./prefs.svelte";
import { take } from "./reactions";
import Transcript from "./Transcript.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

it("starts unfaded at the top", () => {
  app = mount(Transcript, { target: document.body, props: { messages: [] } });
  flushSync();
  expect(document.querySelector("[role=log]")?.parentElement?.classList.contains("faded")).toBe(false);
});

it("stops following once scrolled up, offers Jump to latest, and Retry on a turn's error", () => {
  const onretry = vi.fn();
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Fix it", from: "person" },
        { kind: "error", message: "Overloaded" },
      ],
      onretry,
    },
  });
  flushSync();
  const log = document.querySelector<HTMLElement>("[role=log]");
  expect(log?.getAttribute("aria-label")).toBe("Transcript");
  // jsdom lays nothing out: give the log a height. A scroll down keeps following; one up leaves.
  if (!log) throw new Error("no log");
  Object.defineProperty(log, "scrollHeight", { value: 1000 });
  Object.defineProperty(log, "clientHeight", { value: 200 });
  log.scrollTop = 760;
  log.dispatchEvent(new Event("scroll"));
  flushSync();
  const jump = () => document.querySelector<HTMLButtonElement>("[data-testid=jump-to-latest]");
  expect(jump()).toBeNull();
  // Scrolled: its top line fades out instead of being cut through its letters (a band over the log's frame).
  expect(log.parentElement?.classList.contains("faded")).toBe(true);
  log.dispatchEvent(new WheelEvent("wheel", { deltaY: -160 }));
  log.scrollTop = 600;
  log.dispatchEvent(new Event("scroll"));
  flushSync();
  expect(jump()?.getAttribute("aria-label")).toBe("Jump to latest");
  jump()?.click();
  flushSync();
  expect(log.scrollTop).toBe(1000);
  expect(jump()).toBeNull();
  // The button went away: focus is on the log it scrolled, not on the page.
  expect(document.activeElement).toBe(log);
  [...document.querySelectorAll("button")].find((b) => b.textContent === "Retry")?.click();
  expect(onretry).toHaveBeenCalledOnce();
});

it("counts new messages in words while scrolled up, and follows again once the person writes", () => {
  const props = $state<{ messages: AgentMessage[] }>({
    messages: [{ kind: "user_text", text: "Fix it", from: "person" }],
  });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const log = document.querySelector<HTMLElement>("[role=log]");
  if (!log) throw new Error("no log");
  Object.defineProperty(log, "scrollHeight", { value: 1000 });
  Object.defineProperty(log, "clientHeight", { value: 200 });
  log.scrollTop = 100;
  log.dispatchEvent(new WheelEvent("wheel", { deltaY: -100 }));
  log.dispatchEvent(new Event("scroll"));
  flushSync();
  props.messages = [...props.messages, { kind: "assistant_text", text: "Done." }];
  flushSync();
  const jump = () => document.querySelector<HTMLButtonElement>("[data-testid=jump-to-latest]");
  expect(jump()?.textContent).toBe("1 new");
  expect(log.scrollTop).toBe(100);
  props.messages = [...props.messages, { kind: "user_text", text: "Thanks, now the tests", from: "person" }];
  flushSync();
  expect(log.scrollTop).toBe(1000);
  expect(jump()).toBeNull();
});

const retries = () => [...document.querySelectorAll("button")].filter((b) => b.textContent === "Retry");

it("keeps Retry on a turn's error when only the turn's end follows it", () => {
  const usage = { input_tokens: 40_000, output_tokens: 3_600, cost_micro_usd: null };
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Fix it", from: "person" },
        { kind: "error", message: "The turn stopped: it reached its turn limit." },
        { kind: "turn_end", usage },
      ],
      onretry: () => {},
    },
  });
  flushSync();
  expect(retries()).toHaveLength(1);
});

it("says why a session failed when its transcript does not, in plain words, once", () => {
  const props = $state<{ messages: AgentMessage[]; status: AgentStatus }>({
    messages: [{ kind: "user_text", text: "Fix the build", from: "person" }],
    status: { state: "failed", message: "API Error: 529 Overloaded" },
  });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const failures = () => [...document.querySelectorAll("[data-testid=session-failure]")].map((e) => e.textContent);
  expect(failures()).toEqual(["Error Claude's servers are busy right now."]);
  // A transcript that ends with the error says it itself.
  props.messages = [...props.messages, { kind: "error", message: "API Error: 529 Overloaded" }];
  flushSync();
  expect(failures()).toEqual([]);
});

it("says the person stopped a turn, as no error and with no Retry", () => {
  const usage = { input_tokens: 40_000, output_tokens: 3_600, cost_micro_usd: null };
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Run the tests", from: "person" },
        { kind: "interrupted" },
        { kind: "turn_end", usage },
        { kind: "user_text", text: "And again", from: "person" },
        // Saved before interrupts had their own kind.
        { kind: "error", message: "Interrupted." },
        { kind: "turn_end", usage },
      ],
      onretry: () => {},
    },
  });
  flushSync();
  const stopped = [...document.querySelectorAll(".interrupted")].map((li) => li.textContent?.trim());
  expect(stopped).toEqual(["You interrupted this turn.", "You interrupted this turn."]);
  expect(document.querySelector(".error")).toBeNull();
  expect(retries()).toHaveLength(0);
});

it("names files relative to the session's folder, with the whole path on hover", () => {
  const file_path = "/tmp/ovra-ux/demo-app/docs/README.md";
  app = mount(Transcript, {
    target: document.body,
    props: {
      root: "/tmp/ovra-ux/demo-app",
      messages: [
        {
          kind: "tool_use",
          id: "t1",
          name: "Edit",
          input: { file_path, old_string: "teh", new_string: "the" },
          call: { kind: "edit", paths: [file_path] },
        },
        { kind: "tool_result", tool_use_id: "t1", output: "ok", is_error: false },
      ],
    },
  });
  flushSync();
  const summary = document.querySelector(".step > summary");
  expect(summary?.textContent?.replace(/\s+/g, " ").trim()).toBe("Edited docs/README.md +1 −1");
  expect(summary?.getAttribute("title")).toBe(file_path);
  expect(summary?.querySelector("code")?.classList.contains("path")).toBe(true);
});

it("opens a file a step wrote or read, in the task's folder or outside it, through onlink", () => {
  const onlink = vi.fn();
  const file_path = "/tmp/copy/out/plot.png";
  const step = (id: string, name: string, path: string, is_error = false): AgentMessage[] => [
    { kind: "tool_use", id, name, input: { file_path: path }, call: { kind: "edit", paths: [path] } },
    { kind: "tool_result", tool_use_id: id, output: "ok", is_error },
  ];
  app = mount(Transcript, {
    target: document.body,
    props: {
      root: "/tmp/copy",
      onlink,
      messages: [
        ...step("t1", "Write", file_path),
        ...step("t2", "Write", "b.txt", true),
        ...step("t3", "Read", "/etc/hosts"),
        ...step("t4", "Read", "https://x.test/a"),
      ],
    },
  });
  flushSync();
  const open = [...document.querySelectorAll<HTMLButtonElement>(".step .body button")].map((b) => b.textContent);
  // A failed write made no file and an address is no file; a file outside the task's folder opens too (the core refuses keys).
  expect(open).toEqual(["Open plot.png", "Open hosts"]);
  document.querySelector<HTMLButtonElement>(".step .body button")?.click();
  expect(onlink).toHaveBeenCalledWith(file_path);
});

it("folds Ovra's notes in a row into one quiet line, and a tool's raw answer behind its plain one", () => {
  const note = (name: string) => ({
    kind: "user_text" as const,
    text: `Ovra: Worker ${name} asked for review.\nFor the coordinator: its agent_id is s-${name}.`,
    from: "ovra" as const,
  });
  app = mount(Transcript, {
    target: document.body,
    props: {
      agent: "Claude beta",
      messages: [
        { kind: "tool_use", id: "t1", name: "mcp__ovra__spawn_agent", input: { name: "docs", task: "Write docs." } },
        {
          kind: "tool_result",
          tool_use_id: "t1",
          output: '{"agent_id":"s2","branch":"ovra/t1/docs","name":"docs","worktree":"/wt/docs"}',
          is_error: false,
        },
        note("docs"),
        note("tests"),
        note("lint"),
        { kind: "user_text", text: "Ovra: Worker lint had its work approved by the person.", from: "ovra" },
        { kind: "assistant_text", text: "All three are done." },
        { kind: "user_text", text: "Ovra: Worker docs stopped.", from: "ovra" },
        { kind: "user_text", text: "Ovra: Worker lint failed: claude exited.", from: "ovra" },
      ],
    },
  });
  flushSync();
  const items = [...document.querySelectorAll("[data-testid=transcript] > ol > li")];
  // No grey cards: one quiet line for each run of notes.
  expect(items.map((li) => li.className.split(" ")[0])).toEqual(["steps", "notes", "assistant_text", "notes"]);
  // In the person's words: what they did is "You".
  expect(items[1]?.querySelector("summary")?.textContent).toBe(
    "Agents docs, tests and lint asked for review · You kept lint",
  );
  expect([...(items[1]?.querySelectorAll(".cards > p:not(.detail)") ?? [])].map((p) => p.textContent)).toEqual([
    "Agent docs asked for review",
    "Agent tests asked for review",
    "Agent lint asked for review",
    "You kept lint",
  ]);
  expect(items[3]?.querySelector("summary")?.textContent).toBe("Agent docs stopped · Agent lint failed: claude exited");
  // Ovra's hints to the agent (ids, tool names) are never the person's to read, folded or not (owner, 2026-12-07).
  expect(items[1]?.textContent).not.toContain("agent_id");
  expect(document.body.textContent).not.toContain("Message sent to");
  expect(items[1]?.querySelector("details")?.hasAttribute("open")).toBe(false);
  // The spawn result's JSON is folded under its plain sentence.
  const body = items[0]?.querySelector(".body");
  expect(body?.querySelector("p:not(.detail)")?.textContent).toBe(
    "Agent docs started on a separate copy of the project (branch ovra/t1/docs)",
  );
  const raw = body?.querySelector("details");
  expect(raw?.querySelector("summary")?.textContent).toBe("What Claude beta got");
  expect(raw?.hasAttribute("open")).toBe(false);
});

it("says Not run for a refusal it only knows from the CLI's words, and not failed", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        {
          kind: "tool_use",
          id: "t1",
          name: "Bash",
          input: { command: "rm -rf build" },
          call: { kind: "execute", command: "rm -rf build" },
        },
        {
          kind: "tool_result",
          tool_use_id: "t1",
          output: "The user doesn't want to proceed with this tool use.",
          is_error: true,
        },
      ],
    },
  });
  flushSync();
  const step = document.querySelector(".step");
  expect(step?.querySelector("summary")?.textContent?.replace(/\s+/g, " ").trim()).toBe("Run rm -rf build Not run");
  expect(step?.classList.contains("failed")).toBe(false);
});

it("offers no Retry on an error that later messages answered", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "error", message: "Overloaded" },
        { kind: "user_text", text: "Go on", from: "person" },
      ],
      onretry: () => {},
    },
  });
  flushSync();
  expect(retries()).toHaveLength(0);
});

it("shows what the agent said as Markdown, and hands clicked links to onlink", () => {
  const onlink = vi.fn();
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [{ kind: "assistant_text", text: "Done:\n\n- fixed `main.rs`\n- see [docs](https://example.com)" }],
      onlink,
    },
  });
  flushSync();
  const text = document.querySelector("[data-testid=agent-text]");
  expect(text?.querySelectorAll("li").length).toBe(2);
  const file = text?.querySelector<HTMLElement>("a.file");
  expect(file?.textContent).toBe("main.rs");
  file?.click();
  expect(onlink).toHaveBeenCalledWith("main.rs");
  text?.querySelector<HTMLElement>("a:not(.file)")?.click();
  expect(onlink).toHaveBeenCalledWith("https://example.com");
});

it("marks where the agent compacted its context, and leaves the passport out of the log", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      agent: "Claude",
      messages: [
        { kind: "user_text", text: "Go on", from: "person" },
        { kind: "started", passport: { version: "2.1.331", model: "claude-opus-5-5" } },
        { kind: "compacted", trigger: "auto", tokens_before: 160_000 },
      ],
    },
  });
  flushSync();
  const line = document.querySelector<HTMLElement>("[data-testid=context-compacted]");
  expect(line?.textContent).toBe("Context compacted");
  expect(line?.title).toContain("Claude summarized the conversation");
  expect(document.querySelectorAll(".entries > li")).toHaveLength(2);
  expect(document.body.textContent).not.toContain("2.1.331");
});

it("says a reply's passage goes in full when the context was compacted or started over below it", () => {
  const onreply = vi.fn();
  app = mount(Transcript, {
    target: document.body,
    props: {
      onreply,
      messages: [
        { kind: "assistant_text", text: "Old **plan**" },
        { kind: "compacted", trigger: "auto" },
        { kind: "assistant_text", text: "New plan" },
      ],
    },
  });
  flushSync();
  const [old, now] = document.querySelectorAll<HTMLElement>("[data-testid=reply-message]");
  old?.click();
  now?.click();
  expect(onreply.mock.calls).toEqual([
    ["Old plan", "Old **plan**"],
    ["New plan", null],
  ]);
});

it("opens a long conversation at its last 60 entries and draws older ones on request, in the same conversation", () => {
  const said = (n: number): AgentMessage[] =>
    Array.from({ length: n }, (_, i) => ({ kind: "user_text", text: `Message ${i}`, from: "person" }) as AgentMessage);
  const props = $state<{ messages: AgentMessage[] }>({ messages: said(150) });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const texts = () => [...document.querySelectorAll("li.user_text p")].map((p) => p.textContent);
  const earlier = () => document.querySelector<HTMLButtonElement>("[data-testid=show-earlier]");
  expect(texts()).toHaveLength(60);
  expect(texts()[0]).toBe("Message 90");
  // New messages join below; the first drawn one stays.
  props.messages = [...props.messages, { kind: "user_text", text: "Message 150", from: "person" }];
  flushSync();
  expect(texts()).toHaveLength(61);
  expect(texts()[0]).toBe("Message 90");
  earlier()?.click();
  flushSync();
  expect(texts()[0]).toBe("Message 30");
  earlier()?.click();
  flushSync();
  expect(texts()).toHaveLength(151);
  expect(earlier()).toBeNull();
  // Another conversation opens at its own end again.
  props.messages = said(100).map((m, i) => ({ ...m, text: `Other ${i}` }) as AgentMessage);
  flushSync();
  expect(texts()[0]).toBe("Other 40");
});

it("opens a long conversation at a screen of entries and draws the rest of its last 60 a step after each frame", () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] });
  // jsdom lays nothing out: the log is taller than its box.
  const tall = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(5000);
  const box = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(500);
  try {
    const said = Array.from(
      { length: 150 },
      (_, i) => ({ kind: "user_text", text: `Message ${i}`, from: "person" }) as AgentMessage,
    );
    app = mount(Transcript, { target: document.body, props: { messages: said } });
    flushSync();
    const texts = () => [...document.querySelectorAll("li.user_text p")].map((p) => p.textContent);
    expect(texts()).toHaveLength(15);
    expect(texts()[0]).toBe("Message 135");
    vi.advanceTimersByTime(20);
    flushSync();
    expect(texts().length).toBeGreaterThan(15);
    vi.advanceTimersByTime(200);
    flushSync();
    expect(texts()).toHaveLength(60);
    expect(texts()[0]).toBe("Message 90");
  } finally {
    tall.mockRestore();
    box.mockRestore();
    vi.useRealTimers();
  }
});

/** `n` answers of the agent, all alike: Markdown renders one text once, and the test is about how many are drawn. */
const said = (n: number): AgentMessage[] =>
  Array.from({ length: n }, () => ({ kind: "assistant_text", text: "Done." }) as AgentMessage);
/** Where each drawn answer is in the conversation. */
const drawnAt = () =>
  [...document.querySelectorAll<HTMLElement>("li.assistant_text[data-copy-message]")].map((li) =>
    Number(li.dataset.copyMessage),
  );

// Each of these two draws over 120 answers, the least that shows the cap: one test drew them all
// twice over and went past its 1 s limit when the machine was busy.
it("drops the oldest drawn entries while it follows the end", () => {
  const props = $state<{ messages: AgentMessage[] }>({ messages: said(100) });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  expect(drawnAt()[0]).toBe(40);
  // Up to 120 drawn, new ones join below; one more and only the last 60 stay.
  props.messages = [...props.messages, ...said(60)];
  flushSync();
  expect(drawnAt()).toHaveLength(120);
  props.messages = [...props.messages, ...said(1)];
  flushSync();
  expect(drawnAt()).toHaveLength(60);
  expect(drawnAt()[0]).toBe(101);
  expect(document.querySelector("[data-testid=show-earlier]")).not.toBeNull();
});

it("never drops drawn entries while the person reads up", () => {
  const props = $state<{ messages: AgentMessage[] }>({ messages: said(100) });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const log = document.querySelector<HTMLElement>("[role=log]");
  if (!log) throw new Error("no log");
  Object.defineProperty(log, "scrollHeight", { value: 1000 });
  Object.defineProperty(log, "clientHeight", { value: 100 });
  log.scrollTop = 500;
  log.dispatchEvent(new WheelEvent("wheel", { deltaY: -100 }));
  log.dispatchEvent(new Event("scroll"));
  // Past the 120 that would drop the oldest while following.
  props.messages = [...props.messages, ...said(61)];
  flushSync();
  expect(drawnAt()).toHaveLength(121);
  expect(drawnAt()[0]).toBe(40);
});

it("follows the end on a new state, not on each new status object of the same state", () => {
  const props = $state<{ messages: AgentMessage[]; status: AgentStatus }>({
    messages: [{ kind: "user_text", text: "Fix it", from: "person" }],
    status: { state: "working" },
  });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const log = document.querySelector<HTMLElement>("[role=log]");
  if (!log) throw new Error("no log");
  Object.defineProperty(log, "scrollHeight", { value: 1000 });
  // Each step of the agent brings a new status object: reading the log's height each time costs a layout.
  log.scrollTop = 990;
  props.status = { state: "working" };
  flushSync();
  expect(log.scrollTop).toBe(990);
  props.status = { state: "idle" };
  flushSync();
  expect(log.scrollTop).toBe(1000);
});

it("marks where a new conversation started, and the agent forgot what came before", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Fix it", from: "person" },
        { kind: "user_text", text: "/clear", from: "person" },
        { kind: "cleared" },
      ],
      agent: "Claude",
    },
  });
  flushSync();
  const line = document.querySelector('[data-testid="conversation-cleared"]');
  expect(line?.textContent?.trim()).toBe("New conversation");
  expect(line?.getAttribute("title")).toBe("Claude remembers nothing from above this line");
});

it("says when Ovra stopped a program that waited for input nobody can give", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Fix it", from: "person" },
        { kind: "command_stopped", program: "vim", seconds: 20 },
      ],
      agent: "Claude",
    },
  });
  flushSync();
  const line = document.querySelector('[data-testid="command-stopped"]');
  expect(line?.textContent?.trim()).toBe("Ovra stopped vim after 20 s: it waited for input");
  expect(line?.getAttribute("title")).toContain("Claude got the reason");
});

it("draws no line for a turn's end, with usage on in Settings or off", () => {
  const usage = { input_tokens: 40_000, output_tokens: 3_600, cost_micro_usd: null };
  const messages: AgentMessage[] = [
    { kind: "user_text", text: "Fix it", from: "person" },
    { kind: "assistant_text", text: "Fixed." },
    { kind: "turn_end", usage },
    { kind: "user_text", text: "Thanks", from: "person" },
  ];
  agentPrefs.showResources = true;
  app = mount(Transcript, { target: document.body, props: { messages } });
  flushSync();
  expect(document.querySelector(".divider")).toBeNull();
  expect(document.body.textContent).not.toContain("Turn ended");
  agentPrefs.showResources = false;
});

it("folds a long brief to its first sentence until the person opens it", () => {
  const text = `Triage TestFlight feedback. Read-only task.\n\n${"Step one, then the next. ".repeat(30)}`;
  app = mount(Transcript, {
    target: document.body,
    props: { messages: [{ kind: "user_text", text, from: "coordinator" }] },
  });
  flushSync();
  // Folded, the rest stays in the page for find in the conversation, hidden.
  const rest = () => document.querySelector<HTMLElement>(".user_text [data-find-reveal]");
  expect(document.querySelector(".brief-title")?.textContent).toBe("Triage TestFlight feedback.");
  expect(rest()?.hidden).toBe(true);
  document.querySelector<HTMLButtonElement>("[data-testid=brief-more]")?.click();
  flushSync();
  expect(rest()?.hidden).toBe(false);
  expect(rest()?.textContent).toContain("Step one");
  expect(document.querySelector("[data-testid=brief-more]")?.getAttribute("aria-expanded")).toBe("true");
});

it("shows the person's own messages as bubbles without a visible name, others with their sender", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Triage the feedback", from: "coordinator" },
        { kind: "user_text", text: "What next?", from: "person" },
      ],
    },
  });
  flushSync();
  const [brief, mine] = [...document.querySelectorAll(".user_text")];
  expect(brief?.classList.contains("mine")).toBe(false);
  expect(brief?.querySelector(".who")?.classList.contains("visually-hidden")).toBe(false);
  expect(mine?.classList.contains("mine")).toBe(true);
  // Screen readers still hear who wrote it.
  expect(mine?.querySelector(".who.visually-hidden")?.textContent).toBe("You");
});

it("names only a subagent over agent text: the conversation is a dialog", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      agent: "Gemini",
      messages: [
        { kind: "assistant_text", text: "Read the code." },
        { kind: "assistant_text", text: "Checked the tests.", parent: "toolu_1" },
      ],
    },
  });
  flushSync();
  const [lead, sub] = [...document.querySelectorAll(".assistant_text .who")];
  // Screen readers still hear who said it.
  expect(lead?.classList.contains("visually-hidden")).toBe(true);
  expect(lead?.textContent).toBe("Gemini");
  expect(sub?.classList.contains("visually-hidden")).toBe(false);
  expect(sub?.textContent).toBe("Subagent Gemini");
});

it("shows a step's command in mono, where l and I differ, and its description in text", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        {
          kind: "tool_use",
          id: "t1",
          name: "Bash",
          input: { command: "ls -la", description: "List files" },
          call: { kind: "execute", command: "ls -la" },
        },
        { kind: "tool_result", tool_use_id: "t1", output: "README.md", is_error: false },
      ],
    },
  });
  flushSync();
  const details = [...document.querySelectorAll("[data-testid=tool-detail]")];
  expect(details.map((d) => d.querySelector("code.literal")?.textContent ?? null)).toEqual(["ls -la", null]);
});

it("keeps the end of a long output, where the error is, and leaves out the middle", () => {
  const output = `Traceback (most recent call last):\n${"  frame\n".repeat(400)}KeyError: 'price'\n`;
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "tool_use", id: "t1", name: "Bash", input: { command: "python clean.py" } },
        { kind: "tool_result", tool_use_id: "t1", output, is_error: true },
      ],
    },
  });
  flushSync();
  const shown = document.querySelector(".step pre")?.textContent ?? "";
  expect(shown.startsWith("Traceback")).toBe(true);
  expect(shown).toContain("characters left out");
  expect(shown.trimEnd().endsWith("KeyError: 'price'")).toBe(true);
});

it("shows a screenshot the agent took under its step, and nothing for one the core no longer keeps", async () => {
  const shot = vi.fn((id: number) => (id === 2 ? Promise.resolve("data:image/png;base64,AA==") : Promise.reject()));
  const took = (id: string, n: number): AgentMessage[] => [
    { kind: "tool_use", id, name: "mcp__ovra__browser_screenshot", input: { page_id: "p1" } },
    { kind: "tool_result", tool_use_id: id, output: `{"shot":${n}}\n[image]`, is_error: false },
  ];
  app = mount(Transcript, {
    target: document.body,
    props: { agent: "Claude", messages: [...took("t1", 1), ...took("t2", 2)], shot },
  });
  flushSync();
  await vi.waitFor(() => expect(document.querySelectorAll("[data-testid=step-shot]")).toHaveLength(1));
  expect(shot.mock.calls.map(([id]) => id)).toEqual([1, 2]);
  const img = document.querySelector<HTMLImageElement>("[data-testid=step-shot]");
  expect(img?.getAttribute("src")).toBe("data:image/png;base64,AA==");
  expect(img?.alt).toBe("Screenshot Claude took");
});

it("folds the same simulator step done again and again into one line, the steps inside", () => {
  const swipe = (id: string): AgentMessage[] => [
    { kind: "tool_use", id, name: "mcp__ovra__simulator_swipe", input: { from: [1, 2], to: [3, 4] } },
    { kind: "tool_result", tool_use_id: id, output: "ok", is_error: false },
  ];
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "tool_use", id: "b", name: "Bash", input: { command: "swift build" } },
        { kind: "tool_result", tool_use_id: "b", output: "ok", is_error: false },
        ...swipe("s1"),
        ...swipe("s2"),
        ...swipe("s3"),
        { kind: "assistant_text", text: "Swiped." },
      ],
      bursts: true,
    },
  });
  flushSync();
  const run = document.querySelector("[data-testid=same-run]");
  expect(run?.querySelector("summary")?.textContent).toBe("Swiped on the simulator 3 times");
  expect(run?.querySelectorAll(".step")).toHaveLength(3);
});

it("shows a burst that is one run alone as its steps, never its own line again inside", () => {
  const swipe = (id: string): AgentMessage[] => [
    { kind: "tool_use", id, name: "mcp__ovra__simulator_swipe", input: { from: [1, 2], to: [3, 4] } },
    { kind: "tool_result", tool_use_id: id, output: "ok", is_error: false },
  ];
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [...swipe("s1"), ...swipe("s2"), ...swipe("s3"), { kind: "assistant_text", text: "Swiped." }],
      bursts: true,
    },
  });
  flushSync();
  const burst = document.querySelector("[data-testid=burst]");
  expect(burst?.querySelector("[data-testid=same-run]")).toBeNull();
  expect(burst?.querySelectorAll(".step")).toHaveLength(3);
});

it("shows an open burst's latest steps, and counts the steps before them with their pictures in small", async () => {
  const ran = (id: string, command: string): AgentMessage[] => [
    { kind: "tool_use", id, name: "Bash", input: { command }, call: claudeCall("Bash", { command }) },
    { kind: "tool_result", tool_use_id: id, output: "ok", is_error: false },
  ];
  const read = (id: string, n: number): AgentMessage[] => [
    {
      kind: "tool_use",
      id,
      name: "Read",
      input: { file_path: `/tmp/s${n}.png` },
      call: claudeCall("Read", { file_path: `/tmp/s${n}.png` }),
    },
    { kind: "tool_result", tool_use_id: id, output: `{"shot":${n}}`, is_error: false },
  ];
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Go", from: "person" },
        ...ran("a", "ls"),
        ...ran("b", "pwd"),
        ...ran("c", "date"),
        ...read("r1", 1),
        ...read("r2", 2),
        ...read("r3", 3),
        ...read("r4", 4),
        ...ran("e", "make lint"),
        {
          kind: "tool_use",
          id: "d",
          name: "Bash",
          input: { command: "make" },
          call: claudeCall("Bash", { command: "make" }),
        },
      ],
      bursts: true,
      status: { state: "working" },
      shot: (id: number) => Promise.resolve(`data:image/png;base64,${id}`),
    },
  });
  flushSync();
  // Seven lines: the first three (3 commands as one, two reads) are 5 steps.
  const before = document.querySelector("[data-testid=earlier-steps] > summary");
  expect(before?.textContent).toBe("5 steps before");
  expect(document.querySelector("[data-testid=earlier-steps] [data-testid=same-run] > summary")?.textContent).toBe(
    "Ran 3 commands",
  );
  await vi.waitFor(() => expect(before?.querySelectorAll(".mini img")).toHaveLength(2));
  const shown = [...document.querySelectorAll("[data-testid=burst] > .cards > .step > summary")];
  expect(shown.map((s) => s.textContent?.trim().split(/\s+/)[0])).toEqual(["Read", "Read", "Ran", "Run"]);
});

it("shows every run of an open burst when one more would be the only one folded, and folds two of six", () => {
  const runs = (count: number): AgentMessage[] =>
    Array.from({ length: count }, (_, n): AgentMessage[] => {
      const name = ["Bash", "Read", "Grep"][n % 3] ?? "Bash";
      const input =
        name === "Bash" ? { command: `make ${n}` } : name === "Read" ? { file_path: `f${n}` } : { pattern: `p${n}` };
      return [
        { kind: "tool_use", id: `t${n}`, name, input, call: claudeCall(name, input) },
        { kind: "tool_result", tool_use_id: `t${n}`, output: "ok", is_error: false },
      ];
    }).flat();
  const opened = (count: number) => {
    app = mount(Transcript, {
      target: document.body,
      props: { messages: [...runs(count), { kind: "assistant_text", text: "Done." }], bursts: true },
    });
    flushSync();
    const burst = document.querySelector<HTMLDetailsElement>("[data-testid=burst]");
    if (!burst) throw new Error("no burst");
    // A finished burst opened by hand shows its latest runs too.
    burst.open = true;
    flushSync();
    return burst;
  };
  const five = opened(5);
  expect(five.querySelector("[data-testid=earlier-steps]")).toBeNull();
  expect(five.querySelectorAll(":scope > .cards > .step")).toHaveLength(5);
  if (app) unmount(app);
  const six = opened(6);
  expect(six.querySelector("[data-testid=earlier-steps] > summary")?.textContent).toBe("2 steps before");
  expect(six.querySelectorAll(":scope > .cards > .step")).toHaveLength(4);
});

it("brings a burst's line back into view when it is folded from far down its steps, but not while following the end", () => {
  const steps: AgentMessage[] = [{ kind: "user_text", text: "Go", from: "person" }];
  for (let n = 0; n < 8; n++) {
    const input = { command: `make ${n}` };
    steps.push(
      { kind: "tool_use", id: `t${n}`, name: "Bash", input, call: claudeCall("Bash", input) },
      { kind: "tool_result", tool_use_id: `t${n}`, output: "ok", is_error: false },
    );
  }
  app = mount(Transcript, {
    target: document.body,
    props: { messages: [...steps, { kind: "assistant_text", text: "Done." }], bursts: true },
  });
  flushSync();
  const log = document.querySelector<HTMLElement>("[role=log]");
  const burst = document.querySelector<HTMLDetailsElement>("[data-testid=burst]");
  const line = burst?.querySelector("summary");
  if (!log || !burst || !line) throw new Error("no burst");
  Object.defineProperty(log, "scrollHeight", { value: 3000 });
  Object.defineProperty(log, "clientHeight", { value: 400 });
  log.getBoundingClientRect = () => DOMRect.fromRect({ y: 100, height: 400 });
  line.getBoundingClientRect = () => DOMRect.fromRect({ y: -500, height: 30 });
  const fold = () => {
    burst.open = false;
    burst.dispatchEvent(new Event("toggle"));
    flushSync();
  };
  // Following the end, a fold (the turn ended) leaves the end in view.
  log.scrollTop = 2600;
  log.dispatchEvent(new Event("scroll"));
  fold();
  expect(log.scrollTop).toBe(2600);
  // The person reads up, far down the steps: the folded line comes back to the top of the log.
  burst.open = true;
  log.dispatchEvent(new WheelEvent("wheel", { deltaY: -100 }));
  log.scrollTop = 1200;
  log.dispatchEvent(new Event("scroll"));
  flushSync();
  fold();
  expect(log.scrollTop).toBe(600);
});

it("keeps what the agent looked at in sight on a folded burst's line, and opens a picture over the conversation", async () => {
  const shot = vi.fn((id: number) => Promise.resolve(`data:image/jpeg;base64,${id}AA`));
  const parts = vi.fn(async () => ({ size: 0, mime: "video/quicktime", base64: "" }));
  const video = vi.fn((path: string) => (path === "clips/demo.mov" ? parts : null));
  const read = (id: string, file_path: string, n: number): AgentMessage[] => [
    { kind: "tool_use", id, name: "Read", input: { file_path }, call: claudeCall("Read", { file_path }) },
    { kind: "tool_result", tool_use_id: id, output: `{"shot":${n}}`, is_error: false },
  ];
  const command = "ffmpeg -i clips/demo.mov -vf fps=1 /tmp/f%02d.png";
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "tool_use", id: "c", name: "Bash", input: { command }, call: claudeCall("Bash", { command }) },
        { kind: "tool_result", tool_use_id: "c", output: "", is_error: false },
        ...read("r1", "/tmp/f01.png", 1),
        ...read("r2", "/tmp/f02.png", 2),
        { kind: "assistant_text", text: "The menu jumps." },
      ],
      bursts: true,
      shot,
      video,
    },
  });
  flushSync();
  await vi.waitFor(() => expect(document.querySelectorAll("[data-testid=burst-seen] img")).toHaveLength(2));
  const seen = document.querySelector("[data-testid=burst-seen]");
  // Outside the folded burst, beside its line.
  expect(seen?.closest("details")).toBeNull();
  // A video plays over the conversation too, read in parts; ← and → page through all of them in order.
  seen?.querySelector<HTMLButtonElement>("[aria-label='Play video demo.mov']")?.click();
  expect([peeking.list.map((p) => p.path), peeking.at]).toEqual([["clips/demo.mov", "f01.png", "f02.png"], 0]);
  expect(peeking.shown?.video).toBe(parts);
  seen?.querySelector<HTMLButtonElement>("[aria-label='Look at f02.png']")?.click();
  const peek = peeking.shown;
  expect(peeking.at).toBe(2);
  peeking.close();
  expect(peek?.path).toBe("f02.png");
  expect(peek?.beside).toBeUndefined();
  expect((await peek?.read())?.body).toEqual({ kind: "binary", mime: "image/jpeg", base64: "2AA" });
});

it("names a file outside the task's folder by its name, and opens a step's picture over the conversation", async () => {
  const file_path = "/private/tmp/claude-501/0a00-53bf/scratchpad/fb/feedback8/screenshot_01.jpg";
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "tool_use", id: "r", name: "Read", input: { file_path }, call: claudeCall("Read", { file_path }) },
        { kind: "tool_result", tool_use_id: "r", output: '{"shot":4}', is_error: false },
      ],
      root: "/Users/me/app",
      shot: () => Promise.resolve("data:image/jpeg;base64,AA"),
    },
  });
  flushSync();
  expect(document.querySelector(".step .object")?.textContent).toBe("screenshot_01.jpg");
  expect(document.querySelector(".step > summary")?.getAttribute("title")).toBe(file_path);
  await vi.waitFor(() => expect(document.querySelector("[data-testid=step-shot]")).not.toBeNull());
  document.querySelector<HTMLButtonElement>("button.shot")?.click();
  const peek = peeking.shown;
  peeking.close();
  expect(peek?.path).toBe("screenshot_01.jpg");
});

it("shows every screenshot of browser_sizes under its one step", async () => {
  const shot = vi.fn((id: number) => Promise.resolve(`data:image/png;base64,${id}`));
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "tool_use", id: "t1", name: "mcp__ovra__browser_sizes", input: { page_id: "p1" } },
        {
          kind: "tool_result",
          tool_use_id: "t1",
          output: '{"device":"phone","shot":1}\n[image]\n{"device":"tablet","shot":2}\n[image]',
          is_error: false,
        },
      ],
      shot,
    },
  });
  flushSync();
  await vi.waitFor(() => expect(document.querySelectorAll("[data-testid=step-shot]")).toHaveLength(2));
  expect([...document.querySelectorAll("[data-testid=step-shot]")].map((i) => i.getAttribute("src"))).toEqual([
    "data:image/png;base64,1",
    "data:image/png;base64,2",
  ]);
});

it("shows the files the person put in a message as pills, by the context note after it", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Look at  Screenshot 10.33 and fix", from: "person" },
        {
          kind: "user_text",
          text: "The person added this context to the message. Read them.\n\nImage: `.ovra-attachments/Screenshot 2026-12-04 at 10.33.36.png`, attached to this message",
          from: "ovra",
        },
      ],
    },
  });
  flushSync();
  const pill = document.querySelector("[data-testid=sent-pill]");
  expect(pill?.textContent).toBe("Screenshot 10.33");
  expect(pill?.getAttribute("title")).toBe(".ovra-attachments/Screenshot 2026-12-04 at 10.33.36.png");
  expect(pill?.closest("p")?.textContent).toBe("Look at Screenshot 10.33 and fix");
});

it("opens the file of a sent message's pill as a link to it", () => {
  const onlink = vi.fn();
  app = mount(Transcript, {
    target: document.body,
    props: {
      onlink,
      messages: [
        { kind: "user_text", text: "Look at  Screenshot 10.33", from: "person" },
        {
          kind: "user_text",
          text: "The person added this context to the message. Read them.\n\nImage: `.ovra-attachments/Screenshot 2026-12-04 at 10.33.36.png`, attached to this message",
          from: "ovra",
        },
      ],
    },
  });
  flushSync();
  document.querySelector<HTMLButtonElement>("button[data-testid=sent-pill]")?.click();
  expect(onlink).toHaveBeenCalledWith(".ovra-attachments/Screenshot%202026-12-04%20at%2010.33.36.png");
});

it("shows someone else's words in a sent message as a quote pill that opens them", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        {
          kind: "user_text",
          text: 'Handle this\n<quote from="Tetiana Buian">\nThe tablet screen is off.\nBuild 25\n</quote>\nplease',
          from: "person",
        },
      ],
    },
  });
  flushSync();
  const pill = document.querySelector<HTMLButtonElement>("[data-testid=sent-quote-pill]");
  expect(pill?.textContent).toBe("Tetiana Buian · 2 lines");
  expect(document.querySelector("[data-testid=sent-quote-words]")).toBeNull();
  pill?.click();
  flushSync();
  expect(document.querySelector("[data-testid=sent-quote-words]")?.textContent).toBe(
    "The tablet screen is off.\nBuild 25",
  );
  expect(pill?.getAttribute("aria-expanded")).toBe("true");
});

it("shows many files sent at once as one pill that lists them", () => {
  const files = [1, 2, 3, 4].map((n) => `File: \`.ovra-attachments/feedback (${n}).zip\``).join("\n");
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Take \u20034\u00a0files please", from: "person" },
        {
          kind: "user_text",
          text: `The person added this context to the message. Read them.\n\n${files}`,
          from: "ovra",
        },
      ],
    },
  });
  flushSync();
  const pill = document.querySelector<HTMLButtonElement>("[data-testid=sent-group-pill]");
  expect(pill?.textContent).toBe("4 files");
  pill?.click();
  flushSync();
  expect(document.querySelector("[data-testid=sent-group-files]")?.textContent).toBe(
    "feedback (1).zip\nfeedback (2).zip\nfeedback (3).zip\nfeedback (4).zip",
  );
});

it("names a part in tool lines by its title", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "tool_use", id: "t1", name: "mcp__ovra__send_message", input: { agent_id: "s2", text: "Go on." } },
        { kind: "tool_result", tool_use_id: "t1", output: "Sent to s2.", is_error: false },
      ],
      workerName: (id: string) => (id === "s2" ? "Check the paywall" : undefined),
    },
  });
  flushSync();
  const text = document.querySelector("[data-testid=transcript]")?.textContent ?? "";
  expect(text).toContain("Messaged agent Check the paywall");
});

it("shows the person's answer on the board as their own words under the question, one line for the work between", () => {
  const board = (body: string): AgentMessage => ({
    kind: "user_text",
    from: "ovra",
    text: `Ovra: New on your task's board.\n${body}`,
  });
  app = mount(Transcript, {
    target: document.body,
    props: {
      bursts: true,
      partTitle: (name: string) => (name === "sim" ? "Check the simulator" : undefined),
      messages: [
        { kind: "assistant_text", text: "Started." },
        { kind: "tool_use", id: "r1", name: "Read", input: { file_path: "a.md" } },
        { kind: "tool_result", tool_use_id: "r1", output: "ok", is_error: false },
        board(
          '<board-entry id="b5" author="worker:sim" kind="question" to="person">\nTest account or yours?\n</board-entry>\n',
        ),
        { kind: "assistant_text", text: "Waiting." },
        board('<board-entry id="b6" author="person" kind="answer" question="b5">\nuse mine\n</board-entry>\n'),
      ],
    },
  });
  flushSync();
  const answer = document.querySelector("[data-testid=board-answer]");
  // The person's bubble, the question small over the answer (owner picked E, 2026-12-10).
  expect(answer?.querySelector(".asked")?.textContent?.trim()).toBe("Check the simulator: Test account or yours?");
  expect(answer?.querySelector(".said")?.textContent).toBe("use mine");
  const lines = [...document.querySelectorAll("[data-testid=burst] > summary .label")].map((l) => l.textContent);
  expect(lines).toEqual(["Used Read · Agent Check the simulator asked you"]);
});

it("shows a long question's first sentence over its answer, never the whole question with its options", () => {
  const board = (body: string): AgentMessage => ({
    kind: "user_text",
    from: "ovra",
    text: `Ovra: New on your task's board.\n${body}`,
  });
  app = mount(Transcript, {
    target: document.body,
    props: {
      bursts: true,
      messages: [
        board(
          '<board-entry id="b2" author="coordinator" kind="question" to="person">\nA copy takes 2.9 GB. Options: A) nothing, B) one shared package folder, C) prebuilt frameworks.\n</board-entry>\n',
        ),
        {
          kind: "user_text",
          from: "person",
          text: "My answer to your question b2: check what saves memory first, then tell me",
        },
      ],
    },
  });
  flushSync();
  const answer = document.querySelector("[data-testid=board-answer]");
  expect(answer?.querySelector(".asked")?.textContent?.trim()).toBe("A copy takes 2.9 GB.");
  expect(answer?.querySelector(".said")?.textContent).toBe("check what saves memory first, then tell me");
  expect(document.querySelectorAll("li.mine")).toHaveLength(0);
});

it("keeps a card's answer where the question was asked, and the lead's reply to it names the question", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      bursts: true,
      askedAt: (id: string) => (id === "b2" ? 1_500 : null),
      asked: (id: string) => (id === "b2" ? "What about managers who already have standard set?" : null),
      messages: [
        { kind: "assistant_text", text: "Estimate: a day for the script.", at_ms: 1_000 },
        { kind: "user_text", from: "person", text: "Solve it for everyone", at_ms: 2_000 },
        { kind: "assistant_text", text: "Running the check on the real model.", at_ms: 3_000 },
        {
          kind: "user_text",
          from: "person",
          text: "My answer to your question b2: nobody knows it exists",
          at_ms: 4_000,
        },
        { kind: "assistant_text", text: "Then I add a hint in the settings.", at_ms: 5_000 },
      ],
    },
  });
  flushSync();
  const order = [...document.querySelectorAll("[data-testid=transcript] .entries > li")].map((li) =>
    li.matches("[data-testid=board-answer]") ? "answer" : (li.textContent ?? "").replace(/\s+/g, " ").trim(),
  );
  // The answer stands right after the message it was asked under, never at the end, away from it (owner, 2026-12-10).
  expect(order.indexOf("answer")).toBe(1);
  expect(document.querySelectorAll("[data-testid=board-answer]")).toHaveLength(1);
  // The lead's next message opens with a line naming the question; a press brings the answer into view.
  const hooks = [...document.querySelectorAll<HTMLButtonElement>("[data-testid=answers-question]")];
  expect(hooks.map((h) => h.textContent)).toEqual(["Answers What about managers who already have standard set?"]);
  expect(hooks[0]?.closest("li")?.textContent).toContain("Then I add a hint");
  const card = document.querySelector<HTMLElement>("[data-testid=board-answer]");
  const shown = vi.fn();
  if (card) card.scrollIntoView = shown;
  hooks[0]?.click();
  expect(shown).toHaveBeenCalledOnce();
});

it("ticks each option picked on a question that takes several", () => {
  app = mount(Transcript, {
    target: document.body,
    props: {
      bursts: true,
      messages: [
        {
          kind: "user_text",
          from: "ovra",
          text: 'Ovra: New on your task\'s board.\n<board-entry id="b2" author="coordinator" kind="question" to="person">\nWhich sign-ins?\nThe person may pick several; their answer lists the picked options, separated by "; ".\nOption 1: Apple\nOption 2: Google\nOption 3: Email\n</board-entry>\n',
        },
        { kind: "user_text", from: "person", text: "My answer to your question b2: Apple; Email" },
      ],
    },
  });
  flushSync();
  const answer = document.querySelector("[data-testid=board-answer]");
  expect([...(answer?.querySelectorAll(".several li") ?? [])].map((c) => c.textContent)).toEqual(["Apple", "Email"]);
});

it("draws New above the first message the person had not seen, until they write after it", () => {
  const seen: AgentMessage[] = [
    { kind: "user_text", text: "Fix it", from: "person" },
    { kind: "assistant_text", text: "On it." },
  ];
  const news: AgentMessage[] = [{ kind: "assistant_text", text: "Fixed." }];
  const props = $state({ messages: [...seen, ...news], newFrom: 2 as number | null });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const line = () => document.querySelector("[data-testid=new-divider]");
  expect(line()?.nextElementSibling?.textContent).toContain("Fixed.");
  props.messages = [...props.messages, { kind: "user_text", text: "Thanks", from: "person" }];
  flushSync();
  expect(line()).toBeNull();
});

it("leaves the person reading up while the answer to their message streams in", () => {
  const props = $state<{ messages: AgentMessage[]; partial: string }>({
    messages: [{ kind: "user_text", text: "Fix it", from: "person" }],
    partial: "Reading",
  });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const log = document.querySelector<HTMLElement>("[role=log]");
  if (!log) throw new Error("no log");
  Object.defineProperty(log, "scrollHeight", { value: 1000 });
  Object.defineProperty(log, "clientHeight", { value: 200 });
  log.scrollTop = 780;
  log.dispatchEvent(new WheelEvent("wheel", { deltaY: -20 }));
  log.dispatchEvent(new Event("scroll"));
  props.partial = "Reading the code first";
  flushSync();
  expect(log.scrollTop).toBe(780);
});

it("leaves the person reading up when the same messages come again", () => {
  const props = $state<{ messages: AgentMessage[] }>({
    messages: [{ kind: "user_text", text: "Fix it", from: "person" }],
  });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const log = document.querySelector<HTMLElement>("[role=log]");
  if (!log) throw new Error("no log");
  Object.defineProperty(log, "scrollHeight", { value: 1000 });
  Object.defineProperty(log, "clientHeight", { value: 200 });
  log.scrollTop = 500;
  log.dispatchEvent(new WheelEvent("wheel", { deltaY: -20 }));
  log.dispatchEvent(new Event("scroll"));
  props.messages = [...props.messages];
  flushSync();
  expect(log.scrollTop).toBe(500);
});

it("shows reactions as chips under both sides, picks one from React and takes the person's back on a press", () => {
  const onreact = vi.fn();
  const asked: AgentMessage = {
    kind: "user_text",
    text: "Fix it",
    from: "person",
  };
  const answer: AgentMessage = { kind: "assistant_text", text: "Fixed." };
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [asked, answer],
      reactionsOf: (m: AgentMessage) =>
        m === asked ? [{ emoji: "👀", by: "agent" as const }] : [{ emoji: "👍", by: "person" as const }],
      onreact,
    },
  });
  flushSync();
  const chips = [...document.querySelectorAll("[data-testid=reactions]")].map((r) => r.textContent?.trim());
  expect(chips).toEqual(["👀", "👍"]);
  document.querySelector<HTMLButtonElement>("[aria-pressed=true]")?.click();
  expect(onreact).toHaveBeenLastCalledWith(answer, "👍", false);
  document.querySelector<HTMLButtonElement>("[data-testid=react-message]")?.click();
  flushSync();
  document.querySelector<HTMLButtonElement>("[data-testid=react-picker] [aria-label=Done]")?.click();
  expect(onreact).toHaveBeenLastCalledWith(answer, "✅", true);
});

it("takes the person's own words after an answer as its first waiting card's answer, also once it folds", () => {
  const messages: AgentMessage[] = [
    { kind: "assistant_text", text: "Built.\n\n## Needs you\n- How to prove the cause?\n- Ship today?" },
    { kind: "user_text", text: "Build it with Xcode 26", from: "person" },
    { kind: "assistant_text", text: "Building with 26." },
  ];
  app = mount(Transcript, { target: document.body, props: { messages, onsendanswers: vi.fn() } });
  flushSync();
  const chips = [...document.querySelectorAll("[data-testid=needs-answered]")];
  expect(chips.map((c) => c.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "1 How to prove the cause? Build it with Xcode 26",
  ]);
});

// Owner 2026-12-08: "Ovra: the person pressed Done." under the card's quote repeated the card's own chip.
it("shows answers given on a report's cards on the cards only, never again as the person's message", () => {
  const messages: AgentMessage[] = [
    { kind: "assistant_text", text: "Checked.\n\n## Needs you\n- todo: Sign in on the simulator.\n- Ship today?" },
    {
      kind: "user_text",
      text: "> Sign in on the simulator.\n\nOvra: the person pressed Done.\n\n> Ship today?\n\nYes",
      from: "person",
    },
    { kind: "assistant_text", text: "Signed in, shipping." },
    { kind: "user_text", text: "> Signed in, shipping.\n\nWhich build?", from: "person" },
  ];
  app = mount(Transcript, { target: document.body, props: { messages, onsendanswers: vi.fn() } });
  flushSync();
  const chips = [...document.querySelectorAll("[data-testid=needs-answered]")];
  expect(chips.map((c) => c.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "1 Sign in on the simulator. Done",
    "2 Ship today? Yes",
  ]);
  // Only the reply to a passage stays the person's message.
  const mine = [...document.querySelectorAll("li.mine")];
  expect(mine).toHaveLength(1);
  expect(mine[0]?.textContent).toContain("Which build?");
});

it("lets only the latest answer's Needs you wait; an earlier one folds read only", () => {
  const ask = (q: string) => `Measured.\n\n## Needs you\n- ${q}\n  - Yes (recommended)\n  - No`;
  const messages: AgentMessage[] = [
    { kind: "assistant_text", text: ask("Ship option 2?") },
    { kind: "user_text", text: "> Ship option 2?\n\nYes", from: "person" },
    { kind: "assistant_text", text: ask("Also Firebase 13?") },
    // The person's messages after it keep it the latest answer; a reply to another passage answers no card.
    { kind: "user_text", text: "> Measured.\n\nHow long did it take?", from: "person" },
  ];
  const props = $state({ messages, onsendanswers: vi.fn(), settled: false });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const heads = () =>
    [...document.querySelectorAll("[data-testid=report-sections] h5")].map((h) =>
      h.textContent?.replace(/\s+/g, " ").trim(),
    );
  expect(heads()).toEqual(["Asked 1 question", "Needs you 1 question"]);
  expect(document.querySelectorAll("[data-testid=needs-option]")).toHaveLength(2);
  // A part its lead stopped: nothing waits for the person.
  props.settled = true;
  flushSync();
  expect(heads()).toEqual(["Asked 1 question", "Asked 1 question"]);
  expect(document.querySelector("[data-testid=needs-option]")).toBeNull();
});

it("hangs each agent a spawn started under the steps that started it, when asked to", () => {
  const started = createRawSnippet((id: () => string) => ({ render: () => `<span>${id()}</span>` }));
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "assistant_text", text: "Splitting it in two." },
        { kind: "tool_use", id: "t1", name: "mcp__ovra__spawn_agent", input: { name: "docs", task: "Write docs." } },
        { kind: "tool_result", tool_use_id: "t1", output: '{"agent_id":"s2","name":"docs"}', is_error: false },
        { kind: "tool_use", id: "t2", name: "mcp__ovra__spawn_agent", input: { name: "tests", task: "Test." } },
        { kind: "tool_result", tool_use_id: "t2", output: "No more agents.", is_error: true },
      ],
      agentLine: started,
    },
  });
  flushSync();
  const block = document.querySelector("[data-testid=started-agents]");
  // The failed spawn started nothing: only the agent that started hangs there.
  expect(block?.textContent?.trim()).toBe("s2");
});

it("says when each message came or was sent, under it, and gives each answer its toolbar", () => {
  const at = new Date(2026, 11, 8, 16, 48).getTime();
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "user_text", text: "Fix it", from: "person", at_ms: at - 60_000 },
        { kind: "assistant_text", text: "Fixed.", at_ms: at },
        // Kept before Ovra noted times: no time, the toolbar still there.
        { kind: "assistant_text", text: "Older." },
      ],
      onreply: vi.fn(),
    },
  });
  flushSync();
  const times = [...document.querySelectorAll<HTMLTimeElement>("[data-testid=sent-at]")];
  expect(times.map((t) => t.dateTime)).toEqual([new Date(at - 60_000).toISOString(), new Date(at).toISOString()]);
  expect(times[0]?.closest("li")?.classList.contains("mine")).toBe(true);
  expect(times[1]?.closest("li")?.classList.contains("assistant_text")).toBe(true);
  expect(times[1]?.title).toMatch(/8 Dec 2026, 16:48$/);
  expect(times[1]?.textContent).toBe("");
  // The person's own message has its toolbar too.
  expect(document.querySelectorAll("[data-testid=message-bar]")).toHaveLength(3);
  expect(document.querySelectorAll("[data-testid=reply-message]")).toHaveLength(3);
});

it("edits the person's own message in place: Enter saves new words, Escape keeps the old, the time says edited", async () => {
  const onedit = vi.fn(async () => {});
  const mine: AgentMessage = { kind: "user_text", text: "Fix the login", from: "person", at_ms: Date.now() };
  // Raw, as the sessions store keeps transcripts: the WeakSet of edited messages knows the objects themselves.
  let messages = $state.raw<AgentMessage[]>([mine, { kind: "assistant_text", text: "Fixed." }]);
  const props = {
    get messages() {
      return messages;
    },
    onedit,
  };
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  // Only the person's own message offers Edit.
  const edits = document.querySelectorAll<HTMLButtonElement>("[data-testid=edit-message]");
  expect(edits).toHaveLength(1);
  edits[0]?.click();
  flushSync();
  const field = document.querySelector<HTMLTextAreaElement>("[data-testid=edit-field]");
  expect(field?.value).toBe("Fix the login");
  expect(document.activeElement).toBe(field);
  field?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  flushSync();
  expect(document.querySelector("[data-testid=edit-field]")).toBeNull();
  expect(onedit).not.toHaveBeenCalled();

  document.querySelector<HTMLButtonElement>("[data-testid=edit-message]")?.click();
  flushSync();
  const again = document.querySelector<HTMLTextAreaElement>("[data-testid=edit-field]");
  if (!again) throw new Error("no field");
  again.value = "Fix the logout";
  again.dispatchEvent(new Event("input", { bubbles: true }));
  again.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  flushSync();
  expect(onedit).toHaveBeenCalledWith(mine, "Fix the logout");
  expect(document.querySelector("[data-testid=edit-field]")).toBeNull();

  // The edit as the transcript folds it: new words, and "edited" by the time.
  const list: AgentMessage[] = [];
  const numbers = new WeakMap<AgentMessage, number>();
  take(mine, 1, list, numbers, new Map());
  take({ kind: "edited", back: 1, text: "Fix the logout" }, 2, list, numbers, new Map());
  messages = list;
  flushSync();
  expect(document.querySelector(".mine")?.textContent).toContain("Fix the logout");
  expect(document.querySelector<HTMLElement>("[data-testid=sent-at]")?.dataset.ago).toBe("now · edited");
});

it("draws the pictures the agent showed you under its answer, with their captions, not on the steps' line", async () => {
  const show = (id: string, caption: string, n: number): AgentMessage[] => {
    const input = { path: `shots/${id}.png`, caption };
    return [
      { kind: "tool_use", id, name: "mcp__ovra__show_image", input, call: claudeCall("mcp__ovra__show_image", input) },
      { kind: "tool_result", tool_use_id: id, output: `{"shot":${n}}`, is_error: false },
    ];
  };
  const file_path = "/tmp/look.png";
  app = mount(Transcript, {
    target: document.body,
    props: {
      messages: [
        { kind: "tool_use", id: "r", name: "Read", input: { file_path }, call: claudeCall("Read", { file_path }) },
        { kind: "tool_result", tool_use_id: "r", output: '{"shot":1}', is_error: false },
        ...show("a", "Before", 2),
        ...show("b", "After", 3),
        { kind: "assistant_text", text: "The loader looks as before." },
      ],
      bursts: true,
      shot: (id: number) => Promise.resolve(`data:image/png;base64,${id}AA`),
    },
  });
  flushSync();
  await vi.waitFor(() => expect(document.querySelectorAll("[data-testid=shown-pictures] img")).toHaveLength(2));
  const shown = document.querySelector("[data-testid=shown-pictures]");
  expect(shown?.closest("li.assistant_text")).not.toBeNull();
  expect([...(shown?.querySelectorAll(".caption") ?? [])].map((c) => c.textContent)).toEqual(["Before", "After"]);
  // The steps' line keeps only what it looked at.
  await vi.waitFor(() => expect(document.querySelectorAll("[data-testid=burst-seen] img")).toHaveLength(1));
  shown?.querySelector<HTMLButtonElement>("[aria-label='Look at After']")?.click();
  expect([peeking.list.map((p) => p.path), peeking.at]).toEqual([["look.png", "Before", "After"], 2]);
  peeking.close();
});

it("draws what waits where it began to wait: later lines go under it, and with no time it ends the conversation", () => {
  const waits = createRawSnippet(() => ({ render: () => `<p data-testid="waits">Which icons?</p>` }));
  const messages: AgentMessage[] = [
    { kind: "assistant_text", text: "I need your pick on the icons.", at_ms: 1_000 },
    { kind: "user_text", text: "And the docs?", from: "person", at_ms: 3_000 },
    { kind: "assistant_text", text: "Updating them now.", at_ms: 4_000 },
  ];
  const props = $state({ messages, waits, waitsSince: 2_000 as number | null });
  app = mount(Transcript, { target: document.body, props });
  flushSync();
  const order = () =>
    [...document.querySelectorAll(".entries > li")].map((li) =>
      li.classList.contains("waits-at") ? "waits" : li.classList.contains("mine") ? "you" : "agent",
    );
  expect(order()).toEqual(["agent", "waits", "you", "agent"]);
  props.waitsSince = null;
  flushSync();
  expect(order().at(-1)).toBe("waits");
});
