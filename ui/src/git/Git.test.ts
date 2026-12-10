import { flushSync, mount, unmount } from "svelte";
import { afterAll, afterEach, beforeAll, expect, it } from "vitest";
import { listCommands, registerCommand } from "../keys/commands";
import { isApple } from "../keys/shortcut";
import { filesOut } from "../lib/files-out.svelte";
import type { Hunk } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { closeContextMenu, contextMenu } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { changed, FakeGitCore, repo } from "./fake-git";
import { gitModel } from "./model.svelte";
import TestHost from "./TestHost.svelte";

// jsdom has no ResizeObserver, which the panel's `bind:clientHeight` uses: alone, this file
// failed where another file had not set one first.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

// One host (panel, tab strip, tabpanel) for the whole file, mounted once with
// the project open: each test gets a fresh panel and model by opening the
// project again, on its own fake core.
let core = new FakeGitCore();
const transport: Transport = {
  call: (request) => core.call(request),
  onEvent: (listener) => core.onEvent(listener),
};
const workspace = new Workspace();
const target = document.createElement("div");
let app: Record<string, unknown>;

/** What the rows' Copy path items wrote. */
const written: string[] = [];

beforeAll(async () => {
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: async (value: string) => void written.push(value) },
  });
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  await setup();
});

afterAll(() => {
  unmount(app);
  target.remove();
});

afterEach(() => {
  workspace.gitDiff = null;
  workspace.project = null;
  workspace.openPath = null;
  flushSync();
});

/** Lets the fake's replies (a few promises deep) and the DOM updates through, without a task turn. */
async function settle(): Promise<void> {
  for (let i = 0; i < 24; i++) {
    flushSync();
    await Promise.resolve();
  }
  flushSync();
}

async function setup(fake = new FakeGitCore()): Promise<FakeGitCore> {
  workspace.project = null;
  flushSync();
  core = fake;
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await settle();
  return fake;
}

const $ = <T extends HTMLElement = HTMLElement>(selector: string) => target.querySelector<T>(selector);
const text = (selector: string) => $(selector)?.textContent?.replace(/\s+/g, " ").trim();
const names = (section: string) =>
  [...target.querySelectorAll(`[data-testid=git-${section}] .name`)].map((n) =>
    n.textContent?.replace(/\s+/g, " ").trim(),
  );
function click(selector: string): void {
  const element = $(selector);
  if (!element) throw new Error(`nothing matches ${selector}`);
  element.click();
}
/** Turns staging on, as "Choose files to commit" in the More menu does. */
function choose(): void {
  const model = gitModel("p1");
  if (!model) throw new Error("no model");
  model.choosing = true;
  flushSync();
}
/** Runs the More menu's item `label`. */
async function more(label: string): Promise<void> {
  click("[data-testid=git-more]");
  const item = contextMenu.open?.entries.find((e) => e !== "separator" && e.label === label);
  closeContextMenu(false);
  if (!item || item === "separator") throw new Error(`no ${label} in the More menu`);
  await item.run();
  await settle();
}
/** The path of the focused file row, if a row has focus. */
const focusedRow = () => (document.activeElement as HTMLElement | null)?.dataset.path;
function press(code: string, init: KeyboardEventInit = {}): void {
  const key =
    { ArrowDown: "ArrowDown", ArrowUp: "ArrowUp", End: "End", Escape: "Escape", Enter: "Enter" }[code] ??
    code.replace("Key", "").toLowerCase();
  (document.activeElement ?? document.body).dispatchEvent(
    new KeyboardEvent("keydown", { code, key, bubbles: true, cancelable: true, ...init }),
  );
}

it("shows the branch and the lists, stages and unstages files and opens them", async () => {
  const core = new FakeGitCore();
  core.status = repo({
    upstream: "origin/main",
    ahead: 2,
    files: [
      changed("src/a.ts", { staged: "modified", unstaged: null }),
      changed("src/b.ts"),
      changed("new.md", { unstaged: "untracked" }),
      changed("c.ts", { unstaged: "conflicted" }),
    ],
    truncated: 3,
  });
  await setup(core);

  expect(text("[data-testid=git-branch]")).toBe("Branch: main");
  // The one way to the remote that applies now sits in the top row, the count on it.
  expect(text("[data-testid=git-push]")).toBe("Upload 2");
  expect(names("conflicts")).toEqual(["c.ts , conflicted"]);
  // A file in both lists has two rows with different names: one reads "staged".
  expect(names("staged")).toEqual(["a.ts src , modified, staged"]);
  expect(names("changes")).toEqual(["b.ts src , modified", "new.md , new file"]);
  // The letter in the row's tooltip, besides the dot's colour.
  expect($("[data-testid=git-changes] [data-path='new.md']")?.title).toBe("new.md (U: new file)");
  expect(text("[data-testid=git-truncated]")).toBe("3 more changed files are not shown.");

  click("[aria-label='Stage src/b.ts']");
  await settle();
  expect(core.calls.find((c) => c.method === "git.stage")?.params).toEqual({ project: "p1", paths: ["src/b.ts"] });
  expect(names("staged")).toHaveLength(2);
  expect(text("[data-testid=git-announce]")).toBe("Staged src/b.ts.");
  // Focus moved to the row now in the pressed button's place.
  expect(focusedRow()).toBe("new.md");

  click("[data-testid=git-staged] .head button");
  await settle();
  expect(names("staged")).toEqual([]);

  // Git keeps no editor: the file opens with the files.
  click("[aria-label='Open src/a.ts']");
  expect(workspace.openPath).toBe("src/a.ts");
  expect(workspace.sidebar).toBe("files");
});

it("gets and sends commits from the top row's one button, and says why it could not", async () => {
  const core = new FakeGitCore();
  core.status = repo({ upstream: "origin/main", ahead: 1, behind: 3 });
  await setup(core);
  // Plain words and the count on the button, the git word in the tooltip.
  expect(text("[data-testid=git-pull]")).toBe("Get 3");
  expect($("[data-testid=git-pull]")?.title).toBe("Pull: bring 3 new commits from origin/main, then upload yours");
  // Uploading waits until the new commits are in.
  expect($("[data-testid=git-push]")).toBeNull();
  core.failNext.set(
    "git.pull",
    new CoreError({ code: "conflict", message: "this branch and origin/main both have new commits" }),
  );
  click("[data-testid=git-pull]");
  await settle();
  expect(text("[data-testid=git-sync-error]")).toBe(
    "Could not get the commits. This branch and origin/main both have new commits.",
  );
  // As a press does: the button has focus, and goes away once the commits are in.
  $("[data-testid=git-pull]")?.focus();
  click("[data-testid=git-pull]");
  await settle();
  expect(core.calls.filter((c) => c.method === "git.pull")).toHaveLength(2);
  expect(text("[data-testid=git-got] strong")).toBe("Got 3 commits");
  expect(text("[data-testid=git-announce]")).toBe("Got 3 commits.");
  // The pressed button went away: focus goes on to the Got card, not to the page.
  expect(document.activeElement?.closest("[data-testid=git-got]")).not.toBeNull();
  expect(text("[data-testid=git-push]")).toBe("Upload 1");
  expect($("[data-testid=git-push]")?.title).toBe(
    "Push: send 1 commit to origin/main. They are only on this computer.",
  );
  click("[data-testid=git-push]");
  await settle();
  expect(core.methods()).toContain("git.push");
  expect($("[data-testid=git-push]")).toBeNull();
  expect(text("[data-testid=git-announce]")).toBe("Uploaded 1 commit.");

  // A new branch is only here until it is published once.
  core.status = repo({ branch: "topic", publish_to: "origin" });
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  expect(text("[data-testid=git-publish]")).toBe("Upload branch");
  expect($("[data-testid=git-publish]")?.title).toContain("topic is only on this computer");
  click("[data-testid=git-publish]");
  await settle();
  expect(core.methods()).toContain("git.publish");
  expect($("[data-testid=git-publish]")).toBeNull();
  expect(text("[data-testid=git-announce]")).toBe("Uploaded topic to origin.");
});

it("gets and sends commits from the palette, or says why not", async () => {
  const core = new FakeGitCore();
  core.status = repo({ upstream: "origin/main", ahead: 1, behind: 2 });
  await setup(core);
  const command = (id: string) => listCommands().find((c) => c.id === id);
  await command("git.push")?.run();
  await settle();
  expect(core.methods()).not.toContain("git.push");
  expect(text("[data-testid=git-announce]")).toBe("Get changes first, then upload yours.");
  await command("git.pull")?.run();
  await settle();
  expect(core.methods()).toContain("git.pull");
  await command("git.push")?.run();
  await settle();
  expect(core.methods()).toContain("git.push");
  expect(text("[data-testid=git-announce]")).toBe("Uploaded 1 commit.");
  await command("git.push")?.run();
  await settle();
  expect(text("[data-testid=git-announce]")).toBe("There are no commits to upload.");
});

it("says when the project is not a repository and sets up git in one press", async () => {
  const core = new FakeGitCore();
  core.status = null;
  await setup(core);
  expect(text("[data-testid=git-no-repo] h2")).toBe("Not a git repository");
  const setUp = () => [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Set up git");
  expect([...target.querySelectorAll("[data-testid=git-no-repo] button")].map((b) => b.textContent?.trim())).toEqual([
    "Set up git",
  ]);
  // The one primary action of the panel, drawn as a button.
  expect(setUp()?.classList.contains("primary")).toBe(true);
  core.failNext.set("git.init", new CoreError({ code: "unavailable", message: "git is not installed" }));
  setUp()?.click();
  await settle();
  expect(text("[data-testid=git-setup-error]")).toBe("Could not set up git: git is not installed");
  setUp()?.click();
  await settle();
  expect(core.methods().filter((m) => m === "git.init")).toHaveLength(2);
  expect(text("[data-testid=git-fresh] h2")).toBe("No changes");
  expect(text("[data-testid=git-fresh] p")).toBe("Git is set up. Add files, then commit them to keep a first version.");
  expect(text("[data-testid=git-announce]")).toBe("Set up git. Changes now show here.");

  // Then a repository on a detached HEAD, then one with no commits: plain words, no amend.
  core.status = repo({ branch: null });
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  expect(text("[data-testid=git-branch]")).toBe("Branch: No branch, at commit abc1234 (detached HEAD)");
  // With no commits and no changes there is nothing to commit or list: one line.
  core.status = repo({ head: null });
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  expect(text("[data-testid=git-fresh] h2")).toBe("No changes");
  expect($("[data-testid=git-commit]")).toBeNull();
  expect($("[data-testid=git-changes]")).toBeNull();
  core.status = repo({ head: null, files: [changed("a.ts", { unstaged: "untracked" })] });
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  // No staging: one list, and Commit names what it takes.
  expect(names("changes")).toEqual(["a.ts , new file"]);
  expect($("[data-testid=git-staged]")).toBeNull();
  expect(text("[data-testid=git-first-commit]")).toBe(
    "A commit saves a version of your files that you can go back to.",
  );
  // The button's word is Commit; its name says what it takes.
  expect($("[data-testid=git-commit]")?.textContent).toBe("Commit");
  expect($("[data-testid=git-commit]")?.getAttribute("aria-label")).toBe("Commit 1 file");
  const box = $<HTMLTextAreaElement>("textarea");
  if (box) box.value = "First version";
  box?.dispatchEvent(new Event("input", { bubbles: true }));
  click("[data-testid=git-commit]");
  await settle();
  // Every change is staged first, then committed.
  expect(core.calls.find((c) => c.method === "git.stage")?.params).toEqual({ project: "p1", paths: ["a.ts"] });
  expect(core.calls.find((c) => c.method === "git.commit")?.params).toMatchObject({ message: "First version" });
});

it("opens on the first change while nothing is staged, else on the commit message", async () => {
  const core = new FakeGitCore();
  core.status = repo({ files: [changed("a.ts"), changed("b.ts")] });
  await setup(core);
  const show = () =>
    listCommands()
      .find((c) => c.id === "git.show")
      ?.run();
  await show();
  await settle();
  expect(focusedRow()).toBe("a.ts");
  core.status = repo({ files: [changed("a.ts", { staged: "modified", unstaged: null }), changed("b.ts")] });
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  await show();
  await settle();
  expect(document.activeElement?.tagName).toBe("TEXTAREA");

  // With no project open it says why nothing opened.
  workspace.project = null;
  flushSync();
  await show();
  expect(document.querySelector("[data-testid=git-outside-announce]")?.textContent).toMatch(/^Open a project first/);
});

it("discards only after a confirmation and offers Undo until the next discard", async () => {
  const core = new FakeGitCore();
  core.status = repo({ files: [changed("new.md", { unstaged: "untracked" }), changed("b.ts")] });
  await setup(core);
  // Without staging the hover slot only opens the file.
  const simple = $("[data-testid=git-changes] [data-path='new.md']")?.parentElement;
  expect([...(simple?.querySelectorAll("button.icon") ?? [])].map((b) => b.getAttribute("aria-label"))).toEqual([
    "Open new.md",
  ]);
  choose();
  // The hover slot holds two drawn icons, Stage first; Discard is never there.
  const button = $("[data-testid=git-changes] [data-path='new.md']");
  const actions = [...(button?.parentElement?.querySelectorAll<HTMLButtonElement>("button.icon") ?? [])];
  expect(actions.map((b) => b.getAttribute("aria-label"))).toEqual(["Stage new.md", "Open new.md"]);
  expect(actions.every((b) => b.querySelector("svg") && b.textContent?.trim() === "")).toBe(true);
  expect(button?.parentElement?.querySelector(".mark")?.getAttribute("title")).toBe("U: new file");

  // The row's menu: show and open, the agent, then stage, Discard last; a right click focuses the row.
  button?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
  const entries = () => contextMenu.open?.entries.map((e) => (e === "separator" ? "|" : e.label));
  expect(entries()).toEqual([
    "Show diff",
    "Open file",
    "Open in default app",
    expect.stringMatching(/^(Reveal in|Open Containing)/),
    "|",
    "Add to task",
    "|",
    "Stage",
    "Add to .gitignore",
    "|",
    "Copy name",
    "Copy path",
    "Copy relative path",
    "|",
    "Discard changes…",
  ]);
  expect(focusedRow()).toBe("new.md");
  const discard = contextMenu.open?.entries.at(-1);
  closeContextMenu(false);
  if (discard !== "separator") void discard?.run();
  await settle();
  expect(text(".confirm p")).toContain("The file is deleted.");
  expect(document.activeElement?.textContent).toBe("Cancel");
  document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  await settle();
  expect($(".confirm")).toBeNull();
  expect(focusedRow()).toBe("new.md");
  expect(core.methods()).not.toContain("git.discard");

  press("Delete");
  await settle();
  click("[data-testid=git-confirm-discard]");
  await settle();
  expect(names("changes")).toEqual(["b.ts , modified"]);
  click("[data-testid=git-undo-discard]");
  await settle();
  expect(core.calls.find((c) => c.method === "git.undo_discard")?.params).toEqual({
    project: "p1",
    undo: "undo-1",
    paths: ["new.md"],
  });
  expect(names("changes")).toHaveLength(2);
  expect($("[data-testid=git-undo-discard]")).toBeNull();
  expect(focusedRow()).toBe("new.md");

  // Shift+F10 opens the focused row's menu too.
  press("F10", { shiftKey: true });
  expect(entries()?.at(0)).toBe("Show diff");
  expect(entries()?.at(-1)).toBe("Discard changes…");
  closeContextMenu(false);
});

it("commits with Mod+Enter, says why it waits and shows a hook's output", async () => {
  const core = new FakeGitCore();
  core.status = repo({ files: [changed("a.ts")] });
  await setup(core);
  const box = $<HTMLTextAreaElement>("textarea");
  if (!box) throw new Error("no commit message");
  const commit = $("[data-testid=git-commit]");
  expect(commit?.getAttribute("aria-disabled")).toBe("true");
  // Why it waits shows only once Commit is pressed.
  expect($("#git-commit-why")).toBeNull();
  box.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", ctrlKey: true, bubbles: true }));
  await settle();
  // Said once, under the button, and read out from there.
  expect(text("[data-testid=git-announce]")).toBe("");
  expect($("#git-commit-why")?.closest("[role=status]")).not.toBeNull();
  expect(text("#git-commit-why")).toBe("Write what you changed first.");

  box.value = "Fix the thing\n\nBody";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  core.failNext.set("git.commit", new CoreError({ code: "conflict", message: "pre-commit: lint failed" }));
  box.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", ctrlKey: true, bubbles: true }));
  await settle();
  expect(text("[data-testid=git-commit-error] pre")).toBe("pre-commit: lint failed");
  expect(box.value).toBe("Fix the thing\n\nBody");

  click("[data-testid=git-commit]");
  await settle();
  expect(core.calls.filter((c) => c.method === "git.commit").at(-1)).toMatchObject({
    params: { message: "Fix the thing\n\nBody" },
  });
  expect(text("[data-testid=git-committed]")).toBe("Committed c100000: Fix the thing");
  expect(text("[data-testid=git-announce]")).toBe("");
  // Nothing left to commit: one line, no commit box.
  expect(text("[data-testid=git-clean] h2")).toBe("Everything is saved");
  expect($("[data-testid=git-commit]")).toBeNull();
  // History, from the More menu, reads with the short id only: no title with the full one.
  await more("Show history");
  const entry = $("[data-testid=git-log] li");
  expect(entry?.hasAttribute("title")).toBe(false);
  expect(text("[data-testid=git-log] li .meta")).toMatch(/^c100000 · Ada · /);
  // Hide takes History away; focus goes back to More, where it opens from.
  [...target.querySelectorAll<HTMLButtonElement>(".log-head button")].at(0)?.click();
  await settle();
  expect($("[data-testid=git-log]")).toBeNull();
  expect(document.activeElement).toBe($("[data-testid=git-more]"));

  // Changing the last commit, from the More menu: an empty message keeps its message.
  await more("Change last commit…");
  const again = $<HTMLTextAreaElement>("textarea");
  expect(again?.value).toBe("");
  expect(document.activeElement).toBe(again);
  expect(text("[data-testid=git-amend]")).toMatch(/empty message keeps/);
  expect($("[data-testid=git-commit]")?.getAttribute("aria-label")).toBe("Change last commit");
  press("Enter", { ctrlKey: true });
  await settle();
  expect(core.calls.filter((c) => c.method === "git.commit").at(-1)).toMatchObject({
    method: "git.commit",
    params: { message: "", amend: true },
  });

  // A commit that keeps running (a hook, gpg) can be stopped.
  const model = gitModel("p1");
  if (!model) throw new Error("no model");
  model.slow = "commit";
  flushSync();
  expect(text("[data-testid=git-running] p")).toBe("Committing: git or a hook is still running.");
  click("[data-testid=git-running] button");
  await settle();
  expect(core.calls.at(-1)).toEqual({ method: "git.cancel", params: { project: "p1" } });
  expect(text("[data-testid=git-running] p")).toBe("Stopping…");
  model.slow = null;
  model.stopping = false;
});

it("keeps the commit message through a failed status reload and commits once a running stage is done", async () => {
  const core = new FakeGitCore();
  core.status = repo({ files: [changed("a.ts", { staged: "modified" }), changed("b.ts")] });
  await setup(core);
  const type = (value: string) => {
    const box = $<HTMLTextAreaElement>("textarea");
    if (!box) throw new Error("no commit message");
    box.value = value;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    return box;
  };
  type("Fix a");
  // A reload that fails takes the commit box away; the next one brings it back with the text.
  core.failNext.set("git.status", new CoreError({ code: "internal", message: "index busy" }));
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  expect($("[data-testid=git-error]")).not.toBeNull();
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  expect($<HTMLTextAreaElement>("textarea")?.value).toBe("Fix a");

  // Mod+Enter while a stage still runs waits for it, then commits: the press is not lost.
  let release = () => {};
  core.holdNext.set("git.stage", (r) => {
    release = r;
  });
  void gitModel("p1")?.stage(["b.ts"]);
  await settle();
  type("Fix a and b").dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", ctrlKey: true, bubbles: true }));
  await settle();
  expect(core.calls.some((c) => c.method === "git.commit")).toBe(false);
  release();
  await settle();
  expect(core.calls.filter((c) => c.method === "git.commit")).toMatchObject([{ params: { message: "Fix a and b" } }]);
  await settle();
  expect(text("[data-testid=git-committed]")).toMatch(/: Fix a and b$/);
});

it("switches branches, shows why a switch failed and creates a branch", async () => {
  const core = new FakeGitCore();
  core.branches.push(
    { name: "topic", current: false, upstream: null, commit: null },
    { name: "fix/login", current: false, upstream: null, commit: null },
  );
  await setup(core);
  click("[data-testid=git-branch]");
  await settle();
  const focused = () => document.activeElement?.textContent?.trim();
  expect(focused()).toBe("main (current)");
  // Arrows, Home and End move; a letter goes on in the filter, Enter there switches to the first match.
  press("End");
  expect(focused()).toBe("fix/login");
  press("Home");
  press("ArrowDown");
  expect(focused()).toBe("topic");
  press("KeyF");
  flushSync();
  const filter = $<HTMLInputElement>("#git-branch-menu [data-filter]");
  expect(document.activeElement).toBe(filter);
  expect(filter?.value).toBe("f");
  expect(text("[data-testid=git-branch-matches]")).toBe("1 of 3 branches. Enter switches to fix/login.");
  press("Escape");
  flushSync();
  expect(filter?.value).toBe("");
  expect($("#git-branch-menu")).not.toBeNull();
  press("ArrowDown");
  expect(focused()).toBe("main (current)");
  // New branch, then Cancel: back on "New branch…", and Escape closes the menu.
  click("#git-branch-menu .new");
  await settle();
  [...target.querySelectorAll<HTMLElement>("#git-branch-menu form button")]
    .find((b) => b.textContent === "Cancel")
    ?.click();
  await settle();
  expect(focused()).toBe("New branch…");
  press("Escape");
  await settle();
  expect($("#git-branch-menu")).toBeNull();
  click("[data-testid=git-branch]");
  await settle();

  const refused = "you have changes to a.ts that this branch would overwrite: commit them or discard them first";
  core.failNext.set("git.switch", new CoreError({ code: "conflict", message: refused }));
  click("#git-branch-menu li:nth-child(2) button");
  await settle();
  expect(text("[data-testid=git-branch-error]")).toBe(
    "Could not switch to topic. You have changes to a.ts that this branch would overwrite: commit them or discard them first.",
  );

  // From the palette: the menu opens on a new branch's name.
  await listCommands()
    .find((c) => c.id === "git.new_branch")
    ?.run();
  await settle();
  const input = $<HTMLInputElement>("#git-branch-menu form input");
  if (!input) throw new Error("no branch name");
  expect(document.activeElement).toBe(input);
  input.value = "my feature";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(text("[data-testid=git-branch-name-problem]")).toBe("Branch names cannot contain spaces. Try my-feature.");
  $<HTMLFormElement>("#git-branch-menu form")?.requestSubmit();
  await settle();
  expect(core.methods()).not.toContain("git.create_branch");
  input.value = "feature/x";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  $<HTMLFormElement>("#git-branch-menu form")?.requestSubmit();
  await settle();
  expect(core.calls.find((c) => c.method === "git.create_branch")?.params).toEqual({
    project: "p1",
    name: "feature/x",
    switch: true,
  });
  expect($("#git-branch-menu")).toBeNull();
  expect(text("[data-testid=git-branch]")).toBe("Branch: feature/x");
  expect(document.activeElement).toBe($("[data-testid=git-branch]"));
});

it("shows a diff with hunk staging and reloads it on fs.git_changed", async () => {
  const core = new FakeGitCore();
  core.status = repo({
    files: [changed("a.ts", { staged: "modified" }), changed("new.md", { unstaged: "untracked" })],
  });
  const hunk: Hunk = {
    old_start: 3,
    old_lines: 1,
    new_start: 3,
    new_lines: 1,
    header: "fn main",
    lines: ["-old", "+new"],
  };
  core.diffs.set("a.ts", { path: "a.ts", from: null, binary: false, hunks: [hunk], truncated: false });
  core.diffs.set("new.md", {
    path: "new.md",
    from: null,
    binary: false,
    hunks: [{ ...hunk, lines: ["+hi"] }],
    truncated: false,
  });
  await setup(core);

  click("[data-testid=git-changes] [data-path='a.ts']");
  await settle();
  expect(workspace.gitDiff).toEqual({ project: "p1", path: "a.ts", staged: false });
  expect(document.activeElement?.id).toBe("git-diff-title");
  expect([...target.querySelectorAll("[data-testid=git-diff] .line .text")].map((l) => l.textContent)).toEqual([
    "old",
    "new",
  ]);
  // The sign has a column of its own, apart from the code.
  expect([...target.querySelectorAll("[data-testid=git-diff] .line .sign")].map((l) => l.textContent)).toEqual([
    "-",
    "+",
  ]);
  // Said in words: a leading sign is often not read out.
  const spoken = (line: Element) => {
    const copy = line.cloneNode(true) as Element;
    for (const hidden of copy.querySelectorAll("[aria-hidden=true]")) hidden.remove();
    return copy.textContent?.replace(/\s+/g, " ").trim();
  };
  expect([...target.querySelectorAll("[data-testid=git-diff] .line")].map(spoken)).toEqual([
    "removed line 3: old",
    "added line 3: new",
  ]);
  // A hunk is a group with a plain title, not a landmark; the @@ header is its tooltip.
  const title = $("[data-testid=git-diff] [role=group][aria-label='Hunk 1 of 1, lines 3 to 3'] h3");
  expect(title?.textContent?.replace(/\s+/g, " ").trim()).toBe("Lines 3 to 3 fn main");
  expect(title?.title).toBe("@@ -3,1 +3,1 @@");
  expect($("[data-testid=git-diff] section.hunk")).toBeNull();
  click("[data-hunk-action]");
  await settle();
  expect(core.calls.find((c) => c.method === "git.stage_hunk")?.params).toEqual({
    project: "p1",
    path: "a.ts",
    hunk,
    unstage: false,
  });

  const diffs = () => core.methods().filter((m) => m === "git.diff").length;
  const before = diffs();
  // The same diff again: its lines stay the very nodes drawn, so a selection in them holds.
  const drawn = $("[data-testid=git-diff] .line .text")?.firstChild;
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  expect(diffs()).toBe(before + 1);
  expect($("[data-testid=git-diff] .line .text")?.firstChild).toBe(drawn);
  // A changed diff draws anew.
  core.diffs.set("a.ts", {
    path: "a.ts",
    from: null,
    binary: false,
    hunks: [{ ...hunk, lines: ["-old", "+newer"] }],
    truncated: false,
  });
  core.emit({ type: "fs.git_changed", data: { project: "p1" } });
  await settle();
  expect(text("[data-testid=git-diff] .line.added .text")).toBe("newer");

  click("[data-testid=git-changes] [data-path='new.md']");
  await settle();
  expect($("[data-hunk-action]")).toBeNull();
  // A new file's row stages it whole: the diff sends the person nowhere.
  expect($("[data-testid=git-diff-no-hunks]")).toBeNull();
  // The diff is the selected tab, and its row says it is shown.
  expect(text("[role=tab][aria-selected=true]")).toBe("new.md diff");
  expect($("[data-path='new.md']")?.getAttribute("aria-current")).toBe("true");
  press("Escape");
  await settle();
  expect(workspace.gitDiff).toBeNull();
  expect($("[data-diff-tab]")).toBeNull();
  expect(focusedRow()).toBe("new.md");

  // Switched to the staged side: Escape still goes back to the row it was opened from.
  click("[data-testid=git-changes] [data-path='a.ts']");
  await settle();
  // The diff bar keeps one action; the tab closes it (Back shows only in a narrow side, where the diff
  // takes Git's place).
  expect([...target.querySelectorAll("[data-testid=git-diff] header button")].map((b) => b.textContent)).toEqual([
    "Back",
    "Open file",
  ]);
  workspace.gitDiff = { project: "p1", path: "a.ts", staged: true };
  await settle();
  expect(workspace.gitDiff).toEqual({ project: "p1", path: "a.ts", staged: true });
  press("Escape");
  await settle();
  expect(document.activeElement?.closest("[data-testid=git-changes]")).not.toBeNull();
  expect(focusedRow()).toBe("a.ts");
});

it("follows the file's changes to the staged side, and says where they went after the commit", async () => {
  const core = new FakeGitCore();
  core.status = repo({ files: [changed("a.ts")] });
  const diff = (lines: string[]) => ({
    path: "a.ts",
    from: null,
    binary: false,
    hunks: [{ old_start: 1, old_lines: 1, new_start: 1, new_lines: 1, header: "", lines }],
    truncated: false,
  });
  core.diffs.set("a.ts", diff(["-old", "+new"]));
  await setup(core);
  choose();
  click("[data-testid=git-changes] [data-path='a.ts']");
  await settle();

  core.diffs.delete("a.ts");
  core.diffs.set("staged:a.ts", diff(["-old", "+new"]));
  $<HTMLElement>("[data-testid=git-changes] [data-path='a.ts']")?.focus();
  click("[aria-label='Stage a.ts']");
  await settle();
  expect(workspace.gitDiff).toEqual({ project: "p1", path: "a.ts", staged: true });
  // Focus stays in the panel, where the person works.
  expect(document.activeElement?.closest("[data-testid=git]")).not.toBeNull();
  expect(text("[data-testid=git-diff] [role=status]")).toBe("All changes in this file are staged: showing them.");

  core.diffs.delete("staged:a.ts");
  const box = $<HTMLTextAreaElement>("textarea");
  if (box) box.value = "Say hello";
  box?.dispatchEvent(new Event("input", { bubbles: true }));
  click("[data-testid=git-commit]");
  await settle();
  expect(text("[data-testid=git-diff-empty]")).toBe(
    "No changes left in this file: they were committed as c100000 (Say hello).",
  );
});

it("is one Tab stop per list, with keys for row actions and the close-tab key for the diff", async () => {
  const off = registerCommand({ id: "editor.close_tab", title: "Close tab", keys: "Mod+W", run: () => {} });
  const core = new FakeGitCore();
  core.status = repo({
    files: [changed("a.ts"), changed("b.ts"), changed("c.ts", { staged: "modified", unstaged: null })],
  });
  await setup(core);
  const stops = [...target.querySelectorAll<HTMLElement>("[data-row]")].filter((r) => r.tabIndex === 0);
  expect(stops.map((r) => r.dataset.path)).toEqual(["c.ts", "a.ts"]);
  // The keys show under the list while one of its rows has focus.
  expect($<HTMLElement>("[data-testid=git-changes-keys]")?.hidden).toBe(true);
  $("[data-testid=git-changes] [data-path='a.ts']")?.focus();
  flushSync();
  expect($<HTMLElement>("[data-testid=git-changes-keys]")?.hidden).toBe(false);
  expect(text("[data-testid=git-changes-keys]")).toContain("S: stage.");
  // A key that does nothing here says why.
  press("KeyU");
  flushSync();
  expect(text("[data-testid=git-announce]")).toBe("This file is not staged: there is nothing to unstage.");

  press("End");
  expect(focusedRow()).toBe("b.ts");
  press("KeyS");
  await settle();
  expect(core.calls.find((c) => c.method === "git.stage")?.params).toEqual({ project: "p1", paths: ["b.ts"] });
  expect(focusedRow()).toBe("a.ts");
  // Discard only asks; Escape goes back to the row.
  press("Delete");
  await settle();
  expect(document.activeElement?.textContent).toBe("Cancel");
  press("Escape");
  await settle();
  expect(focusedRow()).toBe("a.ts");
  expect(core.methods()).not.toContain("git.discard");

  click("[data-testid=git-changes] [data-path='a.ts']");
  await settle();
  press("KeyW", { altKey: true });
  await settle();
  expect(workspace.gitDiff).toBeNull();
  expect(focusedRow()).toBe("a.ts");
  off();
});

it("lets an agent suggest commits that the person edits and makes, and draft a message", async () => {
  const core = new FakeGitCore();
  core.status = repo({
    files: [changed("a.ts", { staged: "modified", unstaged: null }), changed("b.ts"), changed("c.ts")],
  });
  await setup(core);
  core.agentAnswer =
    'Two commits.\n```json\n{"commits": [{"message": "feat: a and b", "files": ["a.ts", "b.ts"]},' +
    ' {"message": "fix: c", "files": ["c.ts"]}]}\n```';

  // The agent's help is in the More menu, each item saying that it asks an agent.
  click("[data-testid=git-more]");
  const items = (contextMenu.open?.entries ?? []).flatMap((e) => (e && e !== "separator" ? [e.label] : []));
  closeContextMenu(false);
  expect(items.slice(0, 3)).toEqual([
    "Ask agent to suggest commits",
    "Ask agent to write the message",
    "Ask agent what's new",
  ]);
  await more("Ask agent to suggest commits");
  const start = core.calls.find((c) => c.method === "agents.start");
  expect(start?.params).toMatchObject({ project: "p1", mode: "research", no_web: true });
  expect(core.methods()).toContain("agents.stop");
  expect(text("[data-testid=git-assist-plan] h3")).toBe("2 suggested commits");

  // The person rewords the second message, then commits both.
  const second = target.querySelectorAll<HTMLTextAreaElement>("[data-testid=git-assist-plan] textarea")[1];
  if (!second) throw new Error("no second message");
  second.value = "fix: c properly";
  second.dispatchEvent(new Event("input", { bubbles: true }));
  click("[data-testid=git-assist-commit-all]");
  // Two commits, each an unstage, a stage and a commit with their reloads.
  for (let i = 0; i < 4; i++) await settle();
  const commits = core.calls.filter((c) => c.method === "git.commit").map((c) => c.params.message);
  expect(commits).toEqual(["feat: a and b", "fix: c properly"]);
  expect(core.commits.slice(0, 2).map((c) => c.summary)).toEqual(["fix: c properly", "feat: a and b"]);
  expect($("[data-testid=git-assist-plan]")).toBeNull();
  expect(text("[data-testid=git-announce]")).toBe("Made 2 commits.");
  // The card went away: focus goes back to More, where the agent's help lives, not to the page.
  expect(document.activeElement).toBe($("[data-testid=git-more]"));

  // A drafted message lands in the box, with Undo for the text it replaced.
  core.status = repo({ files: [changed("d.ts", { staged: "added", unstaged: null })] });
  core.changedFiles();
  await settle();
  const box = $<HTMLTextAreaElement>("[data-testid=git] .commit textarea");
  if (!box) throw new Error("no message box");
  box.value = "wip";
  box.dispatchEvent(new Event("input", { bubbles: true }));
  core.agentAnswer = "```text\nfeat: add d\n```";
  await more("Ask agent to write the message");
  expect(box.value).toBe("feat: add d");
  click("[data-testid=git-draft-replaced] button");
  await settle();
  expect(box.value).toBe("wip");

  // An answer that names files without changes is not offered.
  core.agentAnswer = '```json\n{"commits": [{"message": "x", "files": ["nope.ts"]}]}\n```';
  await more("Ask agent to suggest commits");
  expect(text("[data-testid=git-assist-error] p")).toBe(
    "The agent's suggestion could not be used: it names nope.ts, which has no changes. Try again, or commit by hand.",
  );
});

it("stops an agent action cleanly, hears a failure before the start answers, and asks again on moved-on changes", async () => {
  const core = new FakeGitCore();
  core.status = repo({ files: [changed("a.ts"), changed("b.ts")] });
  await setup(core);
  const run = async () => {
    await more("Ask agent to suggest commits");
  };

  // Stop while the diffs are read: no agent starts at all.
  let release = () => {};
  core.holdNext.set("git.diff", (r) => {
    release = r;
  });
  await run();
  expect(text("[data-testid=git-assist-running] p")).toBe("Suggesting commits…");
  click("[data-testid=git-assist-running] button");
  release();
  await settle();
  expect(core.methods()).not.toContain("agents.start");
  expect($("[data-testid=git-assist-running]")).toBeNull();

  // The session fails before its start has answered: the panel still hears it.
  core.holdNext.set("agents.start", (r) => {
    core.emit({
      type: "agents.status",
      data: { session: "s1", project: "p1", status: { state: "failed", message: "claude is signed out" } },
    });
    r();
  });
  await run();
  expect(text("[data-testid=git-assist-error] p")).toBe("The agent stopped: claude is signed out");

  // A plan; typing in its message keeps focus there.
  core.agentAnswer = '```json\n{"commits": [{"message": "feat: a", "files": ["a.ts", "b.ts"]}]}\n```';
  await run();
  const box = $<HTMLTextAreaElement>("[data-testid=git-assist-plan] textarea");
  if (!box) throw new Error("no plan");
  box.focus();
  for (const typed of ["feat: a!", "feat: a!!"]) {
    box.value = typed;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    await settle();
    expect(document.activeElement).toBe(box);
  }
  // The files changed again meanwhile: the first press only asks.
  core.changedFiles();
  await settle();
  click("[data-testid=git-assist-commit-all]");
  await settle();
  expect(text("[data-testid=git-assist-commit-all]")).toBe("Commit anyway");
  expect(core.methods()).not.toContain("git.commit");
  click("[data-testid=git-assist-commit-all]");
  for (let i = 0; i < 3; i++) await settle();
  expect(core.calls.filter((c) => c.method === "git.commit").map((c) => c.params.message)).toEqual(["feat: a!!"]);
  expect(text("[data-testid=git-announce]")).toBe("Made 1 commit.");
});

it("offers no other app for an untracked folder, and ignores it as a folder", async () => {
  const core = new FakeGitCore();
  core.status = repo({ files: [changed("out/", { unstaged: "untracked" })] });
  await setup(core);
  const button = $("[data-testid=git-changes] [data-path='out/']");
  button?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
  const labels = contextMenu.open?.entries.map((e) => (e === "separator" ? "|" : e.label)) ?? [];
  expect(labels).not.toContain("Open in default app");
  expect(labels).toContain("Add to .gitignore");
  closeContextMenu(false);
});

it("copies a changed file, its path or its relative path, and drags the file itself out", async () => {
  const handed: [string, string, string[]][] = [];
  transport.filesOut = {
    dragOut: async (project, paths) => void handed.push(["drag", project, paths]),
    copyFiles: async (project, paths) => void handed.push(["copy", project, paths]),
    onDragOut: () => () => {},
  };
  written.length = 0;
  try {
    const core = new FakeGitCore();
    core.status = repo({ files: [changed("src/b.ts")] });
    await setup(core);
    const button = $("[data-testid=git-changes] [data-path='src/b.ts']");
    button?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
    const items = contextMenu.open?.entries.filter((e) => e !== "separator") ?? [];
    for (const label of ["Copy", "Copy path", "Copy relative path"]) await items.find((e) => e.label === label)?.run();
    closeContextMenu(false);
    await settle();
    expect(written).toEqual(["/demo/src/b.ts", "src/b.ts"]);

    // The rows are not the page's draggables: the app drags from the button going down.
    expect(button?.getAttribute("draggable")).toBe("false");
    button?.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button: 0 }));
    expect(handed).toEqual([
      ["copy", "p1", ["src/b.ts"]],
      ["drag", "p1", ["src/b.ts"]],
    ]);
    window.dispatchEvent(new MouseEvent("pointerup"));
    // The keys copy too, on the focused row.
    handed.length = 0;
    written.length = 0;
    const key = (code: string, extra: KeyboardEventInit = {}) =>
      button?.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, code, ...extra }));
    const mod = isApple() ? { metaKey: true } : { ctrlKey: true };
    key("KeyC", mod);
    key("KeyC", { ...mod, altKey: true, shiftKey: true });
    await settle();
    expect(handed).toEqual([["copy", "p1", ["src/b.ts"]]]);
    expect(written).toEqual(["src/b.ts"]);
  } finally {
    filesOut.current = null;
    delete transport.filesOut;
  }
});

it("shows a diff side by side once switched on, where the pane is wide enough, and remembers it", async () => {
  const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1000 });
  try {
    const core = new FakeGitCore();
    core.status = repo({ files: [changed("a.ts", { unstaged: "modified" })] });
    const hunk: Hunk = {
      old_start: 3,
      old_lines: 2,
      new_start: 3,
      new_lines: 3,
      header: "",
      lines: [" same", "-old", "+new", "+more"],
    };
    core.diffs.set("a.ts", { path: "a.ts", from: null, binary: false, hunks: [hunk], truncated: false });
    await setup(core);
    click("[data-testid=git-changes] [data-path='a.ts']");
    await settle();
    expect($("[data-testid=git-diff] .pair")).toBeNull();
    click("[data-testid=diff-side-by-side]");
    await settle();
    expect($("[data-testid=diff-side-by-side]")?.getAttribute("aria-pressed")).toBe("true");
    const rows = [...target.querySelectorAll("[data-testid=git-diff] .pair")].map((pair) =>
      [...pair.children].map((half) => [...half.querySelectorAll(".num, .text")].map((s) => s.textContent).join(" ")),
    );
    expect(rows).toEqual([
      ["3 same", "3 same"],
      ["4 old", "4 new"],
      ["", "5 more"],
    ]);
    // Staging by hunk is the same.
    expect($("[data-hunk-action]")).not.toBeNull();
    expect(localStorage.getItem("ovra.diff.side-by-side")).toBe("1");
    click("[data-testid=diff-side-by-side]");
    await settle();
    expect($("[data-testid=git-diff] .pair")).toBeNull();
  } finally {
    if (width) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
    else Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
  }
});
