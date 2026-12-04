import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Request, SetupReport } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { openSettings } from "./commands";
import { settings } from "./panes.svelte";
import TestHost from "./TestHost.svelte";
import { settingsWindow } from "./window.svelte";

const report: SetupReport = {
  agents: [
    {
      id: "claude",
      name: "Claude",
      setup: {
        path: null,
        executable: null,
        version: null,
        state: { state: "signed_out" },
        billing: null,
        api_key_in_env: false,
      },
    },
  ],
  git: { state: "checked", found: { installed: true, version: "2.47.1" } },
  gh: { state: "skipped" },
  sandbox: { state: "available", name: "bubblewrap", gaps: ["DNS lookups"], quiet: true },
  sandbox_switch: null,
};

let cleanup: (() => void)[] = [];

afterEach(() => {
  settingsWindow.close(false);
  for (const off of cleanup) off();
  cleanup = [];
});

async function settle(): Promise<void> {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

it("lists each check with its fix, checks again and opens the pane that fixes it", async () => {
  const calls: Request[] = [];
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: report });
      if (request.method === "info.get")
        return Promise.resolve({ type: "info", data: { name: "ovra", version: "1", mode: "headless" } });
      return Promise.reject(new Error(`unexpected ${request.method}`));
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });

  openSettings("setup");
  await settle();
  const pane = () => target.querySelector("[data-testid=setup-check]");
  expect(pane()?.querySelector("[role=status]")?.textContent?.trim()).toBe("1 problem to look at.");
  const claude = pane()?.querySelector("[data-testid='setup-agent:claude']");
  expect(claude?.querySelector("[role=img]")?.getAttribute("aria-label")).toBe("Problem");
  expect(claude?.querySelector("code")?.textContent).toBe("claude auth login");
  expect(pane()?.querySelector("[data-testid=setup-sandbox]")?.textContent).toContain("It does not cover DNS lookups.");
  expect(calls.filter((c) => c.method === "setup.check")).toEqual([
    { method: "setup.check", params: { project: null } },
  ]);

  const button = (name: string) =>
    [...(pane()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === name) as HTMLButtonElement;
  button("Check again").click();
  await settle();
  expect(calls.filter((c) => c.method === "setup.check").length).toBe(2);

  button("Open Agents settings").click();
  flushSync();
  expect(settings.pane).toBe("agents");
});

it("checks again for a project opened during a check, and drops the earlier answer", async () => {
  const pending: { project: string | null | undefined; answer: (r: SetupReport) => void }[] = [];
  const transport: Transport = {
    call: ((request: Request) => {
      if (request.method === "setup.check")
        return new Promise<unknown>((resolve) =>
          pending.push({
            project: request.params.project,
            answer: (data) => resolve({ type: "setup.report", data }),
          }),
        );
      return Promise.reject(new Error(`unexpected ${request.method}`));
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  const workspace = new Workspace();
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("setup");
  await settle();
  workspace.project = { id: "p2", name: "b", root: "/b", last_opened_ms: null, trusted: false };
  await settle();
  expect(pending.map((p) => p.project)).toEqual([null, "p2"]);
  const withGh = (version: string): SetupReport => ({
    ...report,
    gh: { state: "checked", found: { installed: true, version, host: "github.com", login: null, signed_in: true } },
  });
  pending[1]?.answer(withGh("2.60.0"));
  await settle();
  pending[0]?.answer(withGh("1.0.0"));
  await settle();
  const gh = target.querySelector("[data-testid=setup-gh]");
  expect(gh?.textContent).toContain("2.60.0");
  expect(gh?.textContent).not.toContain("1.0.0");
});

it("says it is ready first, keeps notes as rows and folds every check that passed into one line", async () => {
  const ready: SetupReport = {
    ...report,
    agents: [
      {
        id: "claude",
        name: "Claude",
        setup: {
          path: null,
          executable: "claude",
          version: "2.1.0",
          state: { state: "ready" },
          billing: { kind: "subscription" },
          api_key_in_env: false,
        },
      },
    ],
    gh: {
      state: "checked",
      found: { installed: true, version: "2.60.0", host: "gitlab.com", login: null, signed_in: false },
    },
    sandbox: { state: "unavailable", reason: "the macOS sandbox is turned off in Settings > Access" },
    sandbox_switch: false,
  } as SetupReport;
  const copied: string[] = [];
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: (text: string) => (copied.push(text), Promise.resolve()) },
  });
  cleanup.push(() => Reflect.deleteProperty(navigator, "clipboard"));
  const transport: Transport = {
    call: ((request: Request) => {
      if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: ready });
      return Promise.reject(new Error(`unexpected ${request.method}`));
    }) as Transport["call"],
    onEvent: () => () => {},
  };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("setup");
  await settle();
  const pane = target.querySelector("[data-testid=setup-check]");
  expect(pane?.querySelector("[role=status]")?.textContent?.trim()).toBe("Ovra is ready to work");
  // Nothing to fix: no cards and no red; the notes stay as rows, a note's command with Copy.
  expect(pane?.querySelector("[aria-label='To fix']")).toBeNull();
  expect(pane?.querySelector("[data-testid=setup-sandbox]")?.closest("details")).toBeNull();
  const gh = pane?.querySelector("[data-testid=setup-gh]");
  expect(gh?.closest("details")).toBeNull();
  expect(gh?.querySelector("code")?.textContent).toBe("gh auth login --hostname gitlab.com");
  const copy = gh?.querySelector("button");
  copy?.click();
  await settle();
  expect(copied).toEqual(["gh auth login --hostname gitlab.com"]);
  expect(copy?.textContent).toBe("Copied");
  // Only what passed folds; a check that could not be made is never counted as passed.
  const folded = pane?.querySelector("details");
  expect(folded?.open).toBe(false);
  expect(folded?.querySelector("summary")?.textContent).toContain("2 checks passed");
  expect(folded?.querySelector("[data-testid='setup-agent:claude']")).not.toBeNull();
});
