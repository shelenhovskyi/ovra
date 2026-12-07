import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { AccountState } from "../../lib/protocol";
import { CoreError } from "../../lib/transport";
import { Workspace } from "../../shell/workspace.svelte";
import { handleOpenTerminalIn, type OpenIn } from "../../terminal/open-in";
import { FakeAgentCore } from "../fake-core";
import TestHost from "../TestHost.svelte";
import { accountStatus, nameFromFolder } from "./account-texts";
import { Accounts } from "./claude-accounts.svelte";
import { signInCommand } from "./claude-texts";
import { claudeSignIn } from "./sign-in.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  localStorage.clear();
});

async function settle() {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

async function show(core: FakeAgentCore) {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
}

const accounts = () => target.querySelector<HTMLElement>("[data-testid=claude-accounts]");
const summary = () => target.querySelector("[data-testid=claude-accounts-summary]")?.textContent;
const button = (label: string) => [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);

function type(selector: string, value: string) {
  const field = target.querySelector<HTMLInputElement>(selector);
  expect(field, selector).not.toBeNull();
  if (!field) return;
  field.value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function work(state: AccountState["setup"]["state"] = { state: "ready" }): AccountState {
  return {
    account: { provider: "claude", id: "account-1", name: "Work", config_dir: "/Users/me/.claude-work" },
    setup: {
      path: null,
      executable: "/usr/bin/claude",
      version: "2.1.331",
      state,
      billing: state.state === "ready" ? { kind: "api_key" } : null,
      api_key_in_env: false,
    },
  };
}

describe("account texts", () => {
  it("say how each account stands and how to sign in to it", () => {
    expect(accountStatus(work())).toEqual({ text: "Signed in, billed to an API key", ok: true });
    expect(accountStatus(work({ state: "signed_out" }))).toMatchObject({
      ok: false,
      command: "CLAUDE_CONFIG_DIR=/Users/me/.claude-work claude auth login",
    });
    expect(signInCommand(null)).toBe("claude auth login");
    expect(signInCommand("/Users/me/My Claude")).toBe("CLAUDE_CONFIG_DIR='/Users/me/My Claude' claude auth login");
  });

  it("offer Ovra's own sign-in for the sandbox, with no terminal command", () => {
    expect(accountStatus(work({ state: "signed_out_in_sandbox" }))).toEqual({
      text: "Not signed in for the sandbox",
      ok: false,
      signIn: true,
    });
  });

  it("name a found folder after what follows .claude", () => {
    expect(nameFromFolder("/Users/me/.claude-work")).toBe("Work");
    expect(nameFromFolder("/home/me/.claude_personal/")).toBe("Personal");
    expect(nameFromFolder("/home/me/.claude")).toBe("Claude");
  });
});

describe("signing in for the sandbox", () => {
  it("is one button by the account, even while the list is folded, and checks every account again", async () => {
    const core = new FakeAgentCore();
    core.accounts = [...core.accounts, work({ state: "signed_out_in_sandbox" })];
    await show(core);
    expect(summary()).toContain("Work (not signed in for the sandbox)");
    const signIn = () => accounts()?.querySelector<HTMLButtonElement>("[aria-label='Sign in Work']");
    signIn()?.click();
    flushSync();
    expect(signIn()?.textContent).toBe("Waiting for sign-in…");
    await settle();
    expect(core.sent("agents.sign_in")).toEqual([{ method: "agents.sign_in", params: { account: "account-1" } }]);
    expect(signIn()).toBeNull();
    expect(summary()).toBe("Accounts: Default, Work");
  });
});

describe("a sandbox sign-in that fails", () => {
  it("says why under the accounts", async () => {
    const core = new FakeAgentCore();
    core.accounts = [...core.accounts, work({ state: "signed_out_in_sandbox" })];
    core.signInFails = "claude auth login exited with 1";
    await show(core);
    accounts()?.querySelector<HTMLButtonElement>("[aria-label='Sign in Work']")?.click();
    await settle();
    expect(accounts()?.querySelector("[role=alert]")?.textContent).toBe("claude auth login exited with 1");
  });
});

describe("signing in a signed-out account", () => {
  it("runs Claude's own sign-in for that account's folder in a terminal of the project", async () => {
    const core = new FakeAgentCore();
    core.accounts = [...core.accounts, work({ state: "signed_out" })];
    const opened: [string, OpenIn | undefined][] = [];
    const stop = handleOpenTerminalIn((cwd, more) => void opened.push([cwd, more]));
    await show(core);
    accounts()?.querySelector<HTMLButtonElement>("[aria-label='Sign in Work']")?.click();
    flushSync();
    stop();
    claudeSignIn(core).stop();
    expect(opened).toEqual([["", { run: "CLAUDE_CONFIG_DIR=/Users/me/.claude-work claude auth login" }]]);
    expect(accounts()?.textContent).not.toContain("Run this in a terminal");
  });
});

describe("the loaded accounts", () => {
  it("Make default is every project's, and takes over a project that kept its own", async () => {
    const core = new FakeAgentCore();
    core.projectAccounts.set("p1", "default");
    const accounts = new Accounts(core);
    await accounts.makeDefault("work", "p1");
    expect([accounts.projectAccount, core.defaultAccount, core.projectAccounts.has("p1")]).toEqual([
      "work",
      "work",
      false,
    ]);
    await accounts.load("p2");
    expect(accounts.projectAccount).toBe("work");
  });

  it("belong to the project asked for last, even when an earlier answer comes late", async () => {
    const core = new FakeAgentCore();
    core.projectAccounts.set("p1", "work");
    const call = core.call.bind(core);
    let late: (() => void) | null = null;
    core.call = (async (request: Parameters<typeof call>[0]) => {
      const answer = call(request);
      if (request.method === "agents.accounts" && request.params.project === "p1")
        await new Promise<void>((resolve) => (late = resolve));
      return answer;
    }) as typeof core.call;
    const accounts = new Accounts(core);
    const first = accounts.ensure("p1");
    await accounts.ensure("p2");
    (late as (() => void) | null)?.();
    await first;
    expect(accounts.projectAccount).toBe("default");
    // p2 is loaded: asking for it again checks nothing.
    await accounts.ensure("p2");
    expect(core.sent("agents.accounts")).toHaveLength(2);
  });

  it("checks again the project asked for last, and after a change a load on its way may have missed", async () => {
    const core = new FakeAgentCore();
    const call = core.call.bind(core);
    /** Answers of `agents.accounts` held back while `hold` is on, released in order. */
    const gate = { hold: false, held: [] as (() => void)[] };
    core.call = (async (request: Parameters<typeof call>[0]) => {
      const answer = call(request);
      if (request.method === "agents.accounts" && gate.hold) await new Promise<void>((r) => gate.held.push(r));
      return answer;
    }) as typeof core.call;
    const release = () => {
      gate.hold = false;
      for (const open of gate.held.splice(0)) open();
    };
    const accounts = new Accounts(core);
    await accounts.load("p1");
    gate.hold = true;
    const p2 = accounts.ensure("p2");
    // Settings checks again meanwhile: it is p2 that is open now.
    const again = accounts.load();
    release();
    await Promise.all([p2, again]);
    expect(core.sent("agents.accounts").map((c) => c.params.project)).toEqual(["p1", "p2", "p2"]);
    expect(accounts.isProjects("p2", "default")).toBe(true);

    // A load answered before Use Work changed the default is not trusted: a load after the change is.
    gate.hold = true;
    const p3 = accounts.ensure("p3");
    const used = accounts.setProject("p3", "work");
    await settle();
    release();
    await Promise.all([p3, used]);
    expect([accounts.projectAccount, accounts.isProjects("p3", "work"), accounts.isProjects("p2", "work")]).toEqual([
      "work",
      true,
      false,
    ]);
  });
});

describe("Claude accounts", () => {
  it("adds a typed folder, says why the core refuses one, and renames", async () => {
    const core = new FakeAgentCore();
    await show(core);
    target.querySelector<HTMLButtonElement>("[data-testid=agents-footer]")?.click();
    await settle();
    button("Change")?.click();
    await settle();
    button("Use another Claude account")?.click();
    await settle();
    type("#account-name", "Work");
    type("#account-folder", "~/.claude-work");
    core.failNext.set(
      "agents.save_account",
      new CoreError({ code: "bad_request", message: "the configuration folder must be a full path" }),
    );
    button("Add account")?.click();
    await settle();
    expect(accounts()?.querySelector("[role=alert]")?.textContent).toContain("full path");
    type("#account-folder", "/Users/me/.claude-work");
    button("Add account")?.click();
    await settle();
    expect(core.sent("agents.save_account").at(-1)?.params.account.config_dir).toBe("/Users/me/.claude-work");
    expect(summary()).toBe("Accounts: Default, Work");
    button("Manage")?.click();
    await settle();
    expect(target.querySelectorAll("[data-testid=claude-account]")).toHaveLength(2);

    target.querySelectorAll<HTMLButtonElement>("[data-testid=claude-account] button.link")[0]?.click();
    await settle();
    type("#account-rename", "Personal");
    button("Save")?.click();
    await settle();
    expect(core.sent("agents.save_account").at(-1)?.params.account).toEqual({
      provider: "claude",
      id: "default",
      name: "Personal",
      config_dir: null,
    });
  });
});
