import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { FakePolicyCore } from "../policy/fake-policy";
import { openSettings } from "../settings/commands";
import TestHost from "../settings/TestHost.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { Workspace } from "../shell/workspace.svelte";

let cleanup: (() => void)[] = [];

afterEach(() => {
  settingsWindow.close(false);
  for (const off of cleanup) off();
  cleanup = [];
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

it("on a Mac without a sandbox: says so, asks for the yes to levels apart from saved answers and commands, and removes a saved answer with Undo", async () => {
  const core = new FakePolicyCore();
  const saved = { tool: "Bash", match: "cargo test", action: "auto", from_approval: true, added_ms: 1 } as const;
  core.rules.set("p1", [saved]);
  core.suggested.add("p1");
  const sandbox = { state: "unavailable", reason: "The macOS sandbox has not been tested yet." };
  // No Sandbox switch here, so the grey line under the levels says it.
  const report = { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox, sandbox_switch: null };
  const time = {
    id: "acme.time",
    name: "Time",
    on: true,
    off_here: false,
    background: { events: ["file.saved"], hosts: ["api.wakatime.com"] },
  };
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> =>
      request.method.startsWith("policy.")
        ? core.call(request)
        : request.method === "setup.check"
          ? Promise.resolve({ type: "setup.report", data: report })
          : request.method === "ext.list"
            ? Promise.resolve({ type: "ext.list", data: [time] })
            : new Promise(() => {})) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
    onStatus: (listener) => core.onStatus(listener),
  };
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  const app = mount(TestHost, { target, props: { transport, workspace, board: true } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("access");
  await settle();
  const $ = <T extends HTMLElement>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);

  // The Full access box no longer names the project: the heading does.
  expect($("access-menu")?.textContent).toContain("New tasks in spark start with");
  // The core chose Ask first here (the stored switches): it says so beside it.
  expect($("access-level-ask_first")?.textContent).toContain("Suggested on this Mac");
  expect($("access-sandbox")?.textContent).toBe(
    "This Mac has no sandbox. Ovra cannot limit what a command does once it runs.",
  );
  expect($("access-everything-else")?.textContent).toContain("Everything else on this computer");
  // What leaves the computer is said once, with what no sandbox means for sites (LAW-1).
  expect($("access-leaves")?.textContent).toContain("It asks your project's git remote for new commits now and then.");
  expect($("access-leaves")?.textContent).toContain("Sends what happened to api.wakatime.com when you save a file.");
  expect($("access-leaves")?.textContent).toContain(
    "This Mac has no sandbox, so an agent's command can reach any site.",
  );
  expect($("access-saved-row")?.textContent).toMatch(/Prefix rule.*anything that starts with cargo test/);
  expect($("access-saved-switch")?.getAttribute("aria-describedby")).toBeTruthy();

  // Edit files counts here only with the person's yes, which leaves saved answers off.
  $("access-level-edit_files")?.click();
  await settle();
  expect($("access-risk")?.textContent).toContain("levels work only after you say yes");
  $("access-confirm")?.click();
  await settle();
  expect([core.quiet.has("p1"), core.askCommands.has("p1"), core.unsandboxed.has("p1")]).toEqual([true, true, true]);
  expect(core.savedAnswers.get("p1")).toBe(false);
  expect($("access-level-edit_files")?.getAttribute("aria-checked")).toBe("true");
  expect($("access-commands-row")).toBeNull();

  // Work alone: the press under its risk sentence lets plain commands run; only that turns it on.
  $("access-level-work_alone")?.click();
  await settle();
  $("access-confirm")?.click();
  await settle();
  expect(core.unsandboxedCommands.has("p1")).toBe(true);
  $("access-commands-off")?.click();
  await settle();
  expect([core.unsandboxedCommands.has("p1"), core.unsandboxed.has("p1"), core.quiet.has("p1")]).toEqual([
    false,
    true,
    true,
  ]);
  expect($("access-commands-row")).toBeNull();

  target.querySelector<HTMLButtonElement>("[aria-label='Remove the answer for cargo test']")?.click();
  await settle();
  expect(core.rules.get("p1")).toEqual([]);
  expect(target.textContent).toContain("The prefix rule for cargo test is removed.");
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Undo")?.click();
  await settle();
  expect(core.rules.get("p1")).toEqual([saved]);
});

it("turns this computer's sandbox on and off where it has a switch, and offers it beside Full access while off", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  let report = {
    agents: [],
    git: { state: "skipped" },
    gh: { state: "skipped" },
    sandbox: { state: "unavailable", reason: "the macOS sandbox is turned off in Settings > Access" },
    sandbox_switch: false as boolean | null,
  };
  const switched: boolean[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method === "policy.get")
        return core.call(request).then((r) => ({
          ...r,
          data: { ...r.data, levels: ["ask_first", "edit_files", "work_alone", "full_access"] },
        }));
      if (request.method.startsWith("policy.")) return core.call(request);
      if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: report });
      if (request.method === "setup.sandbox") {
        switched.push(request.params.on);
        report = {
          ...report,
          sandbox_switch: request.params.on,
          sandbox: request.params.on
            ? { state: "unavailable", reason: "sandbox-exec is missing" }
            : { state: "unavailable", reason: "the macOS sandbox is turned off in Settings > Access" },
        };
        return Promise.resolve({ type: "setup.report", data: report });
      }
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
    onStatus: (listener) => core.onStatus(listener),
  };
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  const app = mount(TestHost, { target, props: { transport, workspace, board: true } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("access");
  await settle();
  const $ = <T extends HTMLElement>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);
  const toggle = $<HTMLInputElement>("access-sandbox-switch");
  expect(toggle?.checked).toBe(false);
  expect(document.getElementById("access-sandbox-line")?.textContent).toBe("Agents' commands run as you.");
  // The switch says it, so the grey line under the levels does not.
  expect($("access-sandbox")).toBeNull();
  $("access-level-full_access")?.click();
  await settle();
  expect($("access-sandbox-offer")).not.toBeNull();
  $("access-sandbox-on")?.click();
  await settle();
  expect(switched).toEqual([true]);
  expect($("access-risk")).toBeNull();
  // On, but the Mac cannot run it: the row says why.
  expect($<HTMLInputElement>("access-sandbox-switch")?.checked).toBe(true);
  expect(document.getElementById("access-sandbox-line")?.textContent).toBe("Not working: sandbox-exec is missing.");
  $("access-level-full_access")?.click();
  await settle();
  expect($("access-sandbox-offer")).toBeNull();
  $<HTMLInputElement>("access-sandbox-switch")?.click();
  await settle();
  expect(switched).toEqual([true, false]);
});

it("turns the two switches of the person's environment on, off by default", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  let env = { hide_env: false, keys_proxy_only: false };
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method.startsWith("policy.")) return core.call(request);
      if (request.method === "agents.set_person_env") env = request.params;
      if (request.method === "agents.person_env" || request.method === "agents.set_person_env")
        return Promise.resolve({ type: "agents.person_env", data: env });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
    onStatus: (listener) => core.onStatus(listener),
  };
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  const app = mount(TestHost, { target, props: { transport, workspace, board: true } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("access");
  await settle();
  const $ = (id: string) => target.querySelector<HTMLInputElement>(`[data-testid=${id}]`);
  expect($("access-hide-env")?.checked).toBe(false);
  expect($("access-keys-proxy")?.checked).toBe(false);
  $("access-keys-proxy")?.click();
  await settle();
  expect(env).toEqual({ hide_env: false, keys_proxy_only: true });
  $("access-hide-env")?.click();
  await settle();
  expect(env).toEqual({ hide_env: true, keys_proxy_only: true });
  expect($("access-hide-env")?.checked).toBe(true);
});

it("in a remote machine's window: its two switches, each sent alone; on the computer: neither", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  const switches = { phone_access: false, machine_bypass: false, machine_unsandboxed: false };
  const sent: unknown[] = [];
  const sandbox = { state: "unavailable", reason: "no bubblewrap" };
  const report = { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox, sandbox_switch: null };
  const mountWith = async (remote: boolean) => {
    const transport: Transport = {
      call: ((request: Request): Promise<unknown> => {
        if (request.method.startsWith("policy.")) return core.call(request);
        if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: report });
        if (request.method === "agents.set_access_switches") {
          sent.push(request.params);
          Object.assign(switches, request.params);
        }
        if (request.method === "agents.access_switches" || request.method === "agents.set_access_switches")
          return Promise.resolve({ type: "agents.access_switches", data: { ...switches } });
        return new Promise(() => {});
      }) as unknown as Transport["call"],
      onEvent: (listener) => core.onEvent(listener),
      onStatus: (listener) => core.onStatus(listener),
      ...(remote
        ? {
            remote: {
              machine: { id: "h1", name: "build box" },
              onLink: () => () => {},
              reconnect: () => {},
              disconnect: () => {},
              stop: () => {},
            },
          }
        : {}),
    } as Transport;
    const target = document.createElement("div");
    document.body.append(target);
    const workspace = new Workspace();
    workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
    const app = mount(TestHost, { target, props: { transport, workspace, board: true } });
    cleanup.push(() => {
      unmount(app);
      target.remove();
    });
    openSettings("access");
    await settle();
    return (id: string) => target.querySelector<HTMLInputElement>(`[data-testid=${id}]`);
  };
  const here = await mountWith(false);
  expect(here("access-machine")).toBeNull();
  settingsWindow.close(false);
  const $ = await mountWith(true);
  expect($("access-machine")?.textContent).toContain("build box");
  $("access-machine-unsandboxed")?.click();
  await settle();
  $("access-machine-bypass")?.click();
  await settle();
  expect(sent).toEqual([{ machine_unsandboxed: true }, { machine_bypass: true }]);
  expect($("access-machine-bypass")?.checked).toBe(true);
});
