import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import AgentText from "./AgentText.svelte";

afterEach(() => {
  vi.useRealTimers();
  document.body.replaceChildren();
});

it("renders streaming text at once, then at most every 100 ms with the latest text", () => {
  vi.useFakeTimers();
  const props = $state({ text: "First", streaming: true });
  const app = mount(AgentText, { target: document.body, props });
  flushSync();
  const shown = () => document.querySelector("[data-testid=agent-text]")?.textContent;
  expect(shown()).toBe("First");
  props.text = "First **two**";
  flushSync();
  props.text = "First **two** three";
  flushSync();
  // Each delta would render the whole text again: they wait for the next turn.
  expect(shown()).toBe("First");
  vi.advanceTimersByTime(100);
  flushSync();
  expect(shown()).toBe("First two three");
  expect(document.querySelector("strong")?.textContent).toBe("two");
  // The complete message shows as soon as it arrives.
  props.text = "Done.";
  props.streaming = false;
  flushSync();
  expect(shown()).toBe("Done.");
  unmount(app);
});

it("shows a finished report as its result and sections, open but for reference tables", () => {
  const onlink = vi.fn();
  const text =
    "All 33 archives are new.\n\n## Needs you\n- Which prototype is the latest? (#24)\n\n## Ready to start\nItems 6 and 7.\n\n## A. Create\nLook fixes only.\n\n- #32 see `Record/RecordAppearance.swift:12`\n\n## All archives\n| a | b |\n|---|---|\n| 1 | 2 |";
  const app = mount(AgentText, { target: document.body, props: { text, onlink } });
  flushSync();
  const rows = [...document.querySelectorAll<HTMLButtonElement>("[data-testid=report-sections] h5 button")];
  expect(rows.map((b) => [b.textContent?.replace(/\s+/g, " ").trim(), b.getAttribute("aria-expanded")])).toEqual([
    ["Needs you 1 question", "true"],
    ["A. Create Look fixes only.", "true"],
    ["All archives 1 row", "false"],
  ]);
  expect(document.body.textContent).toContain("Which prototype is the latest?");
  // Folded, a reference table stays in the page for find in the conversation, hidden.
  const folded = [...document.querySelectorAll<HTMLElement>("[data-testid=report-sections] .body")];
  expect(folded.map((b) => b.hidden)).toEqual([false, false, true]);
  expect(folded[1]?.textContent).toContain("#32");
  // A section that is only its line has nothing to open: no button.
  expect(document.querySelector("[data-testid=report-sections] .row")?.textContent).toContain("Items 6 and 7.");
  document.querySelector<HTMLElement>("a.file")?.click();
  expect(onlink).toHaveBeenCalledWith("Record/RecordAppearance.swift:12");
  unmount(app);
});

it("offers Answer in reply on Needs you and Start as tasks on Ready to start, only when given", () => {
  const text =
    "Done.\n\n## Needs you\nWhich one?\n\n## Ready to start\n1. Fix the race\n2. Fix the test\n\n## A. Look\nFine.";
  const bare = mount(AgentText, { target: document.body, props: { text } });
  flushSync();
  expect(document.querySelector("[data-testid=report-answer], [data-testid=report-start]")).toBeNull();
  unmount(bare);
  const onanswer = vi.fn();
  const onstart = vi.fn();
  const app = mount(AgentText, { target: document.body, props: { text, onanswer, onstart } });
  flushSync();
  const actions = [...document.querySelectorAll<HTMLButtonElement>(".action")];
  expect(actions.map((b) => [b.dataset.testid, b.textContent?.trim()])).toEqual([
    ["report-answer", "Answer in reply"],
    ["report-start", "Start as tasks"],
  ]);
  actions[0]?.click();
  actions[1]?.click();
  expect([onanswer.mock.calls.length, onstart.mock.calls.length]).toEqual([1, 1]);
  unmount(app);
});

it("shows a report with Status as its result, then chips", () => {
  const text =
    "Simulator started, but I cannot show its window.\n\nThe worker did not find Simulator.app.\n\n## Status\n- done: Simulator started\n- failed: Simulator.app not found";
  const app = mount(AgentText, { target: document.body, props: { text } });
  flushSync();
  expect(document.querySelector("[data-testid=report-first]")?.textContent?.trim()).toBe(
    "Simulator started, but I cannot show its window.",
  );
  const chips = [...document.querySelectorAll("[data-testid=report-status] [role=listitem]")].map((li) =>
    li.textContent?.replace(/\s+/g, " ").trim(),
  );
  expect(chips).toEqual(["done: Simulator started", "failed: Simulator.app not found"]);
  const rest = document.querySelector<HTMLElement>(".rest");
  expect(rest?.hidden).toBe(false);
  expect(rest?.textContent).toContain("Simulator.app");
  // No sections left to draw: no empty frame.
  expect(document.querySelector("[data-testid=report-sections]")).toBeNull();
  unmount(app);
});

it("shows a Needs you list as numbered cards; answers go as one quoted message once all have one", () => {
  const onsend = vi.fn();
  const onreply = vi.fn();
  const text =
    "Two things.\n\n## Needs you\n- Sign in on the simulator. Use the dev account.\n- Full flow or creation only?";
  const app = mount(AgentText, { target: document.body, props: { text, onsend, onreply, onanswer: () => {} } });
  flushSync();
  // The cards answer: no "Answer in reply" besides them.
  expect(document.querySelector("[data-testid=report-answer]")).toBeNull();
  const cards = [...document.querySelectorAll("[data-testid=needs-card]")];
  expect(cards.map((c) => c.querySelector(".title")?.textContent?.trim())).toEqual([
    "1. Sign in on the simulator.",
    "2. Full flow or creation only?",
  ]);
  document.querySelector<HTMLButtonElement>("[data-testid=needs-reply]")?.click();
  expect(onreply).toHaveBeenCalledWith("Sign in on the simulator. Use the dev account.");
  const answer = (n: number, words: string) => {
    const field = document.querySelector<HTMLInputElement>(`[aria-label="Answer ${n}"]`);
    if (!field) throw new Error(`no field ${n}`);
    field.value = words;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    field.form?.requestSubmit();
    flushSync();
  };
  // Each card keeps its own words while another one is written in (owner, 2026-12-09).
  const type = (n: number, words: string) => {
    const field = document.querySelector<HTMLInputElement>(`[aria-label="Answer ${n}"]`);
    if (!field) throw new Error(`no field ${n}`);
    field.value = words;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  type(2, "Full");
  type(1, "Do");
  expect(document.querySelector<HTMLInputElement>('[aria-label="Answer 2"]')?.value).toBe("Full");
  answer(1, "Done");
  expect(onsend).not.toHaveBeenCalled();
  expect(document.querySelector<HTMLInputElement>('[aria-label="Answer 2"]')?.value).toBe("Full");
  expect(document.querySelector("[data-testid=needs-send]")?.textContent).toBe("Send 1 answer now");
  answer(2, "Full flow");
  expect(onsend).toHaveBeenCalledWith(
    "> Sign in on the simulator. Use the dev account.\n\nDone\n\n> Full flow or creation only?\n\nFull flow",
  );
  unmount(app);
});

it("gives a step for the person Done and Do it for me and a decision its options, sent as one message", () => {
  const onsend = vi.fn();
  const text =
    "Checked.\n\n## Needs you\n- todo: Update #63890 in Redmine.\n- What to do with #63484?\n  - Close it (recommended)\n  - Leave it open";
  const app = mount(AgentText, { target: document.body, props: { text, onsend, onanswer: () => {} } });
  flushSync();
  // The step asks nothing: no field to answer in.
  const [step, decision] = [...document.querySelectorAll("[data-testid=needs-card]")];
  expect(step?.querySelector("input")).toBeNull();
  expect([...(decision?.querySelectorAll("[data-testid=needs-option]") ?? [])].map((b) => b.textContent)).toEqual([
    "Close it",
    "Leave it open",
  ]);
  step?.querySelector<HTMLButtonElement>("[data-testid=needs-hand-back]")?.click();
  flushSync();
  expect(document.querySelector("[data-testid=needs-answered] .answer")?.textContent).toBe("Do it for me");
  decision?.querySelector<HTMLButtonElement>("[data-testid=needs-option]")?.click();
  flushSync();
  expect(onsend).toHaveBeenCalledWith(
    "> Update #63890 in Redmine.\n\nDo it for me\n\n> What to do with #63484?\n\nClose it",
  );
  unmount(app);
});

it("shows a Needs you card a later message quoted as answered", () => {
  const text = "Two things.\n\n## Needs you\n- Sign in on the simulator.\n- Full flow or creation only?";
  const answered = [{ quote: "Full flow or creation only?", answer: "Creation only" }];
  const app = mount(AgentText, { target: document.body, props: { text, answered } });
  flushSync();
  const chips = [...document.querySelectorAll("[data-testid=needs-answered]")];
  expect(chips.map((c) => c.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "2 Full flow or creation only? Creation only",
  ]);
  // Not the answer the agent waits on: no field to answer in.
  expect(document.querySelector("[data-testid=needs-card] input")).toBeNull();
  unmount(app);
});

// Owner 2026-12-08: an answer typed in the reply box left its card asking.
it("takes the person's own words as the answer of the first card that waits, and only that one", () => {
  const text =
    "Four things.\n\n## Needs you\n- How to prove the cause?\n- Which Xcode?\n- Ship today?\n- Keep the icon?";
  const answered = [{ quote: "Which Xcode?", answer: "26" }];
  const app = mount(AgentText, {
    target: document.body,
    props: { text, answered, typed: ["Build it with Xcode 26"], onsend: vi.fn() },
  });
  flushSync();
  const chips = [...document.querySelectorAll("[data-testid=needs-answered]")];
  expect(chips.map((c) => c.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "1 How to prove the cause? Build it with Xcode 26",
    "2 Which Xcode? 26",
  ]);
  expect(document.querySelectorAll("[data-testid=needs-card]")).toHaveLength(2);
  unmount(app);
});

// Owner 2026-12-09: a part's Needs you read as waiting on the person while its lead was settling it.
it("folds a part's Needs you as sent to the lead, quiet but still answerable", () => {
  const text = "Updated.\n\n## Needs you\n- What to do with the 88 notes?\n- todo: Regenerate Podfile.lock";
  const app = mount(AgentText, { target: document.body, props: { text, onsend: vi.fn(), toLead: true } });
  flushSync();
  const row = document.querySelector<HTMLButtonElement>("[data-testid=report-sections] h5 button");
  expect(row?.textContent?.replace(/\s+/g, " ").trim()).toBe("Sent to the lead 2 questions");
  expect(row?.getAttribute("aria-expanded")).toBe("false");
  expect(document.querySelector(".section.needs, .dot, [data-testid=needs-card].next")).toBeNull();
  // The person can still answer early, without the lead.
  row?.click();
  flushSync();
  expect(document.querySelector("[data-testid=needs-card] input")).not.toBeNull();
  unmount(app);
});

it("folds a settled Needs you as Asked, read only and not warm", () => {
  const text =
    "Measured.\n\n## Needs you\n- Which option should go ahead?\n  - Option 2 only (recommended)\n  - Option 2 plus 3b";
  const onsend = vi.fn();
  const app = mount(AgentText, { target: document.body, props: { text, onsend, onreply: vi.fn(), settled: true } });
  flushSync();
  const row = document.querySelector<HTMLButtonElement>("[data-testid=report-sections] h5 button");
  expect(row?.textContent?.replace(/\s+/g, " ").trim()).toBe("Asked 1 question");
  expect(row?.getAttribute("aria-expanded")).toBe("false");
  expect(document.querySelector(".section.needs, .dot")).toBeNull();
  // The question stays readable, with nothing to press or fill in.
  expect(document.body.textContent).toContain("Which option should go ahead?");
  expect(
    document.querySelector("[data-testid=needs-option], [data-testid=needs-card] input, [data-testid=needs-reply]"),
  ).toBeNull();
  unmount(app);
});

it("lifts the opening result the same while it streams and once it is a report", () => {
  const text = "Found it.\n\n## Needs you\n- Pick one.";
  const props = $state({ text, streaming: true });
  const app = mount(AgentText, { target: document.body, props });
  flushSync();
  const box = () => document.querySelector("[data-testid=agent-text]");
  expect(box()?.classList.contains("lead")).toBe(true);
  props.streaming = false;
  flushSync();
  expect(document.querySelector("[data-testid=report-sections], .sections")).not.toBeNull();
  expect(box()?.classList.contains("lead")).toBe(true);
  props.text = "Done.";
  flushSync();
  expect(box()?.classList.contains("lead")).toBe(false);
  unmount(app);
});

it("folds a Coordinator's status answer: groups by any name, only the first open, tasks and tickets as links", () => {
  const onlink = vi.fn();
  const text =
    'Six tickets can go to testing; "Share hub" still works.\n\n## To test\nFive bugs and one story.\n\n- Bugs [63850](https://tracker.example/issues/63850)\n\n## Still works\n"Share hub": four changes not in dev.\n\n- the contract\n\n## Done\nWaves without jitter.\n\n- tests pass';
  const tasks = new Map([["Share hub", { id: "s7", works: true }]]);
  const app = mount(AgentText, { target: document.body, props: { text, onlink, fold: true, tasks } });
  flushSync();
  const rows = [...document.querySelectorAll<HTMLButtonElement>("[data-testid=report-sections] h5 button")];
  expect(rows.map((b) => [b.querySelector(".title")?.textContent, b.getAttribute("aria-expanded")])).toEqual([
    ["To test", "true"],
    ["Still works", "false"],
    ["Done", "false"],
  ]);
  expect(document.querySelector("a.ticket")?.textContent).toBe("63850");
  // The title in the result and in a folded body both link to the task, with its dot while it works.
  const links = [...document.querySelectorAll<HTMLAnchorElement>("a.task")];
  expect(links.map((a) => [a.textContent, a.classList.contains("works")])).toEqual([["Share hub", true]]);
  links[0]?.click();
  expect(onlink).toHaveBeenCalledWith("task:s7");
  // Without fold the same answer is plain text: groups alone make no report elsewhere.
  unmount(app);
  mount(AgentText, { target: document.body, props: { text } });
  flushSync();
  expect(document.querySelector("[data-testid=report-sections]")).toBeNull();
});

it("leaves a Needs you the task's board asks to the board's cards, and folds an older one read only", () => {
  const text = "Two things.\n\n## Needs you\n- Full flow or creation only?\n\n## Checked\nTests pass.";
  const props = $state({ text, asksOnBoard: true, settled: false, onsend: vi.fn() });
  const app = mount(AgentText, { target: document.body, props });
  flushSync();
  const heads = () =>
    [...document.querySelectorAll("[data-testid=report-sections] h5")].map((h) => h.textContent?.trim());
  expect(heads()).toEqual(["Checked Tests pass."]);
  expect(document.querySelector("[data-testid=needs-card]")).toBeNull();
  // A later answer came: what it asked shows read only, with no cards of its own.
  props.settled = true;
  flushSync();
  expect(heads()[0]).toMatch(/^Asked/);
  expect(document.querySelector("[data-testid=needs-card]")).toBeNull();
  unmount(app);
});

// Owner 2026-12-11: the Coordinator's status listed things to do with nothing to press.
it("gives a Needs you card about a thing its own press, in place of an answer field", () => {
  const text = "Status.\n\n## Needs you\n- «Polish» has changes for you to look at.\n- Ship on Friday?";
  const run = vi.fn();
  const acts = new Map([[1, { label: "Look", run }]]);
  const app = mount(AgentText, { target: document.body, props: { text, fold: true, acts, onsend: () => {} } });
  flushSync();
  const [look, ask] = [...document.querySelectorAll("[data-testid=needs-card]")];
  expect(look?.querySelector("input")).toBeNull();
  look?.querySelector<HTMLButtonElement>("[data-testid=needs-act]")?.click();
  expect(run).toHaveBeenCalledOnce();
  expect(ask?.querySelector("[data-testid=needs-act]")).toBeNull();
  expect(ask?.querySelector("input")).not.toBeNull();
  unmount(app);
});
