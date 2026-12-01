import { flushSync, mount, unmount } from "svelte";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { reveal } from "../agents/reveal.svelte";
import { focusMode, peekFrom } from "../focus/mode.svelte";
import { listCommands } from "../keys/commands";
import { listContextKeys } from "../keys/context-keys";
import type { Request } from "../lib/protocol";
import { FrameRouter, type Transport } from "../lib/transport";
import { mainView } from "./main-view.svelte";
import Shell from "./Shell.svelte";

/** A transport that answers info.get and nothing else. */
function fakeTransport(): Transport {
  return {
    call: ((request: Request) =>
      request.method === "info.get"
        ? Promise.resolve({ type: "info", data: { name: "ovra", version: "0.0.0", mode: "test" } })
        : Promise.reject(new Error(`unexpected ${request.method}`))) as Transport["call"],
    onEvent: () => () => {},
  };
}

describe("Shell", () => {
  it("mounts its panels and shows the core status", async () => {
    const target = document.createElement("div");
    const app = mount(Shell, { target, props: { transport: fakeTransport() } });
    flushSync(); // run effects: the shell asks the core for info.get
    await new Promise((resolve) => setImmediate(resolve)); // let the reply resolve
    flushSync();
    // The start screen: its own headings, no empty "File tree" one.
    expect(target.querySelector("[data-testid=sidebar]")?.textContent).toContain("Open a project");
    expect(target.querySelector("[data-testid=sidebar]")?.textContent).not.toContain("File tree");
    const status = target.querySelector("[data-testid=status]");
    expect(status?.textContent).toBe("Connected");
    // Said to screen readers only: a working connection needs nothing from a person.
    expect(status?.classList.contains("quiet")).toBe(true);
    // The version is for whoever needs it, not the first thing a person reads.
    expect(status?.getAttribute("title")).toBe("ovra 0.0.0 (test)");
    unmount(app);
  });

  it("tells the truth about the connection and asks again after a reconnect", async () => {
    const sent: { id: number; method: string }[] = [];
    const router = new FrameRouter((frame) => sent.push(JSON.parse(frame)), "connecting");
    const answerInfo = () => {
      for (const { id, method } of sent.splice(0)) {
        if (method === "info.get") router.deliver(JSON.stringify({ id, result: INFO }));
      }
    };
    const target = document.createElement("div");
    const app = mount(Shell, { target, props: { transport: router } });
    const status = async () => {
      await Promise.resolve();
      flushSync();
      return target.querySelector("[role=status]")?.textContent;
    };

    expect(await status()).toBe("Connecting…");
    router.setStatus("open");
    answerInfo();
    expect(await status()).toBe("Connected");

    router.setStatus("closed");
    expect(await status()).toBe("Connection to core lost, reconnecting…");
    expect(target.querySelector("[data-testid=status]")?.classList.contains("quiet")).toBe(false);
    router.setStatus("connecting");
    expect(await status()).toBe("Connection to core lost, reconnecting…");

    router.setStatus("open");
    answerInfo();
    expect(await status()).toBe("Connected");
    unmount(app);
  });

  it("says the core is unavailable when the connection never opens", async () => {
    const router = new FrameRouter(() => {}, "connecting");
    const target = document.createElement("div");
    const app = mount(Shell, { target, props: { transport: router } });
    flushSync();
    router.setStatus("closed");
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    expect(target.querySelector("[role=status]")?.textContent).toBe("Core unavailable: could not connect, retrying…");
    router.setStatus("connecting");
    flushSync();
    expect(target.querySelector("[role=status]")?.textContent).toBe("Core unavailable: could not connect, retrying…");
    unmount(app);
  });

  it("opens the project of the last visit again", async () => {
    globalThis.ResizeObserver ??= class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
    localStorage.setItem("ovra.project", "p1");
    const demo = { id: "p1", name: "demo-app", root: "/work/demo-app", last_opened_ms: null, trusted: false };
    const transport = fakeTransport();
    const base = transport.call;
    transport.call = ((request: Request) =>
      request.method === "projects.open"
        ? Promise.resolve({ type: "projects.project", data: demo })
        : base(request)) as Transport["call"];
    const target = document.createElement("div");
    const app = mount(Shell, { target, props: { transport } });
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    expect(target.querySelector("[data-testid=project-name]")?.textContent).toMatch(/^\s*demo-app\s*$/);
    expect(localStorage.getItem("ovra.project")).toBe("p1");
    unmount(app);
    localStorage.clear();
  });

  it("opens a project in Tasks and shows a view of the main area over the task, with Back and Open in Code", async () => {
    globalThis.ResizeObserver ??= class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
    localStorage.setItem("ovra.project", "p1");
    const demo = { id: "p1", name: "demo-app", root: "/work/demo-app", last_opened_ms: null, trusted: false };
    const transport = fakeTransport();
    const base = transport.call;
    transport.call = ((request: Request) =>
      request.method === "projects.open"
        ? Promise.resolve({ type: "projects.project", data: demo })
        : base(request)) as Transport["call"];
    const target = document.createElement("div");
    focusMode.set(true);
    const app = mount(Shell, { target, props: { transport } });
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    // One title bar in both views, with the project switcher; only Code's panel toggles leave it.
    const bar = () => target.querySelector<HTMLElement>("header.title");
    expect(bar()?.dataset.view).toBe("tasks");
    expect(bar()?.textContent).toContain("demo-app");
    expect(bar()?.querySelector("[aria-label=Agents]")).toBeNull();
    expect(target.querySelectorAll("[data-testid=view-switch]")).toHaveLength(1);
    // In Tasks the agents' column is the main landmark, named for the view.
    const agents = target.querySelector("[data-testid=agents]");
    expect([agents?.getAttribute("role"), agents?.getAttribute("aria-label")]).toEqual(["main", "Tasks"]);
    // A view of the main area shows over the task: the window stays in Tasks.
    const shell = target.querySelector<HTMLElement>(".shell");
    const layerBar = () => target.querySelector<HTMLElement>("[data-testid=layer-bar]");
    mainView.toggle("audit");
    flushSync();
    expect([focusMode.on, bar()?.dataset.view, shell?.classList.contains("layered")]).toEqual([true, "tasks", true]);
    expect(agents?.hasAttribute("data-covered")).toBe(true);
    expect(layerBar()?.textContent).toContain("Back to Tasks");
    // Back to the task closes it.
    layerBar()?.querySelector<HTMLButtonElement>("button")?.click();
    flushSync();
    expect([focusMode.on, mainView.current, layerBar()]).toEqual([true, null, null]);
    // Open in Code takes it on to Code, the one way there besides the switch.
    mainView.toggle("audit");
    flushSync();
    [...(layerBar()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Open in Code")?.click();
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    expect([focusMode.on, mainView.current, bar()?.dataset.view]).toEqual([false, "audit", "code"]);
    // Code has the sidebar toggle; Agents has none (Code shows code), only its command.
    expect(bar()?.querySelector("[aria-label=Sidebar]")).not.toBeNull();
    expect(bar()?.querySelector("[aria-label=Agents]")).toBeNull();
    // Back to Tasks closes it, so its own key shows it again rather than closing it unseen.
    const viewSwitch = listCommands().find((c) => c.id === "view.switch");
    await viewSwitch?.run();
    expect([focusMode.on, mainView.current]).toEqual([true, null]);
    // A file opened from a task shows over it too, and Back closes only the layer.
    peekFrom("file");
    flushSync();
    expect(shell?.classList.contains("layered")).toBe(true);
    await listCommands()
      .find((c) => c.id === "view.back")
      ?.run();
    flushSync();
    expect([focusMode.on, focusMode.peek, shell?.classList.contains("layered")]).toEqual([true, null, false]);
    unmount(app);
    localStorage.clear();
  });

  it("opening a project from the start screen focuses the task box in Tasks and says so", async () => {
    globalThis.ResizeObserver ??= class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
    const demo = { id: "p1", name: "demo-app", root: "/work/demo-app", last_opened_ms: null, trusted: false };
    const transport = fakeTransport();
    const base = transport.call;
    transport.call = ((request: Request) => {
      if (request.method === "projects.list") return Promise.resolve({ type: "projects.list", data: [demo] });
      if (request.method === "projects.open") return Promise.resolve({ type: "projects.project", data: demo });
      return base(request);
    }) as Transport["call"];
    const target = document.body.appendChild(document.createElement("div"));
    focusMode.set(true);
    const app = mount(Shell, { target, props: { transport } });
    const settle = async () => {
      for (let i = 0; i < 3; i++) {
        await new Promise((resolve) => setImmediate(resolve));
        flushSync();
      }
    };
    try {
      await settle();
      const announced = () => target.querySelector("[data-testid=project-opened]")?.textContent;
      expect(announced()).toBe("");
      const row = target.querySelector<HTMLButtonElement>("[data-testid=project-list] li button");
      row?.focus();
      row?.click();
      await settle();
      expect(document.activeElement?.id).toBe("agent-prompt");
      expect(announced()).toBe("Opened demo-app");
      // Settings has the same place in Tasks as on the start screen.
      const gear = target.querySelector<HTMLButtonElement>("header.title [data-testid=open-settings]");
      expect([gear?.getAttribute("aria-label"), gear?.dataset.tip]).toEqual(["Settings", "Settings"]);
      // The list's heading says what the view switch says.
      expect(target.querySelector("#agents-heading")?.textContent).toBe("Tasks");
    } finally {
      focusMode.set(false);
      unmount(app);
      target.remove();
    }
    localStorage.clear();
  });

  it("shows no start screen while the last visit's project opens, and shows it if that fails", async () => {
    globalThis.ResizeObserver ??= class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
    localStorage.setItem("ovra.project", "p1");
    let fail: (error: Error) => void = () => {};
    const transport = fakeTransport();
    const base = transport.call;
    const opening = new Promise<never>((_, reject) => {
      fail = reject;
    });
    transport.call = ((request: Request) =>
      request.method === "projects.open" ? opening : base(request)) as Transport["call"];
    const target = document.createElement("div");
    const app = mount(Shell, { target, props: { transport } });
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    expect(target.querySelector("[data-testid=project-list]")).toBeNull();
    // A lost connection: the start screen, and the project kept for next time.
    fail(new Error("connection closed"));
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    expect(target.querySelector("[data-testid=project-list]")).not.toBeNull();
    expect(localStorage.getItem("ovra.project")).toBe("p1");
    unmount(app);
    localStorage.clear();
  });

  it("keeps the tab row under a view, shows the view as a tab, and lets the rail's panels close it", async () => {
    globalThis.ResizeObserver ??= class {
      observe() {}
      unobserve() {}
      disconnect() {}
    };
    localStorage.setItem("ovra.project", "p1");
    const demo = { id: "p1", name: "demo-app", root: "/work/demo-app", last_opened_ms: null, trusted: false };
    const transport = fakeTransport();
    const base = transport.call;
    transport.call = ((request: Request) =>
      request.method === "projects.open"
        ? Promise.resolve({ type: "projects.project", data: demo })
        : base(request)) as Transport["call"];
    const target = document.body.appendChild(document.createElement("div"));
    const app = mount(Shell, { target, props: { transport } });
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    const rail = (name: string) =>
      target.querySelector<HTMLButtonElement>(`nav[aria-label=Views] [aria-label=${name}]`);
    const viewTab = () => target.querySelector("[data-testid=view-tab]");
    expect(rail("Files")?.getAttribute("aria-pressed")).toBe("true");
    // Settings > Keyboard lists the panels' own keys too, grouped as it shows them.
    const places = [...new Set(listContextKeys().map((k) => k.where))].sort((a, b) => a.localeCompare(b));
    expect(
      places.flatMap((where) =>
        listContextKeys()
          .filter((k) => k.where === where)
          .map((k) => `${where}: ${k.keys} ${k.title}`),
      ),
    ).toMatchInlineSnapshot(`
      [
        "Agent browser: Alt+Shift+P Pick an element on the page",
        "Agents: Enter Start the task, or send the reply",
        "Agents: Shift+Enter New line",
        "Approvals: Y Allow",
        "Approvals: N Deny",
        "Approvals: Shift+N Deny and explain",
        "Approvals: Up/Down Previous or next request",
        "Approvals: Escape Leave the request waiting",
        "Diffs: N Next change",
        "Diffs: P Previous change",
        "Editor: Shift+F10 Open the menu at the cursor (also the Menu key)",
        "Editor: Shift+F8 Go to previous problem",
        "Editor: Ctrl+Shift+[ Fold at cursor",
        "Editor: Ctrl+Shift+] Unfold at cursor",
        "Files: Enter Open the file, or keep its tab when it is shown",
        "Files: F2 Rename",
        "Files: Delete Move to the trash",
        "Files: Shift+Up/Down Select a range of rows (Mod+click adds one)",
        "Files: Shift+Home/End/PageUp/PageDown Select up to the first or last row, or by a page",
        "Files: Mod+A Select every shown row",
        "Files: Mod+X Cut",
        "Files: Mod+C Copy, also as paths for other apps",
        "Files: Mod+V Paste into the folder",
        "Files: Escape Clear the selection and the cut",
        "Files: Mod+Z Undo the last file operation",
        "Files: Mod+Shift+Z Redo the file operation",
        "Files: Shift+F10 Open the row's menu (also the Menu key)",
        "Git: S Stage",
        "Git: U Unstage",
        "Git: O Open the file",
        "Git: Enter Show the diff",
        "Git: Delete Discard changes…",
        "Git: Shift+F10 Open the row's menu (also the Menu key)",
        "Git: Mod+Enter Commit",
        "Reviews: Up/Down Previous or next item or file",
        "Reviews: Mod+Enter Send the comment",
        "Reviews: Escape Leave the comment or the discard step",
        "Search or run: Up/Down Previous or next result",
        "Search or run: Ctrl+N Next result (also Ctrl+J)",
        "Search or run: Ctrl+P Previous result (also Ctrl+K)",
        "Search or run: PageUp/PageDown Move by a page",
        "Search or run: Enter Run or open the result",
        "Search or run: Escape Close",
        "Tabs: Shift+F10 Open the tab's menu (also the Menu key)",
        "Tabs: Left/Right Previous or next tab",
        "Tabs: Delete Close the tab",
        "Terminal: Ctrl+Shift+F Find in terminal",
        "Views: Escape Close Settings, Reviews, the Audit log or Skills and instructions",
      ]
    `);

    // Settings opens as a window over the app: the files and their tabs stay as they were.
    const gear = () => target.querySelector<HTMLButtonElement>("header.title [data-testid=open-settings]");
    gear()?.click();
    flushSync();
    expect(target.querySelector("[role=dialog][aria-label=Settings]")).not.toBeNull();
    expect(viewTab()).toBeNull();
    expect(target.querySelector("[data-testid=main] .files")?.hasAttribute("hidden")).toBe(false);
    expect(gear()?.getAttribute("aria-pressed")).toBe("true");
    target.querySelector<HTMLButtonElement>("button[aria-label='Close settings']")?.click();
    flushSync();
    expect(target.querySelector("[data-testid=settings]")).toBeNull();
    expect(gear()?.getAttribute("aria-pressed")).toBe("false");

    // A view (here the Audit log) shows as one more tab; one chosen icon at a time.
    const audit = () =>
      void listCommands()
        .find((c) => c.id === "audit.toggle")
        ?.run();
    audit();
    flushSync();
    expect(viewTab()?.textContent?.trim()).toBe("Audit log");
    expect(target.querySelector(".tab-row")?.closest("[hidden]")).toBeNull();
    expect(rail("Files")?.getAttribute("aria-pressed")).toBe("false");

    // Files brings the files back with the tree beside them, without folding it.
    rail("Files")?.click();
    flushSync();
    expect(viewTab()).toBeNull();
    expect(rail("Files")?.getAttribute("aria-pressed")).toBe("true");
    expect(target.querySelector("[data-testid=sidebar] > .body")?.hasAttribute("hidden")).toBe(false);

    // The view's tab closes it too.
    audit();
    flushSync();
    viewTab()?.querySelector<HTMLButtonElement>("button[aria-label='Close Audit log']")?.click();
    flushSync();
    expect(viewTab()).toBeNull();
    unmount(app);
    target.remove();
    localStorage.clear();
  });

  it("hides Agents in Code: a waiting request floats over the code, counted once, and opens in Tasks", async () => {
    const request = { id: "r1", session: "s1", project: "p1", tool: "Bash", input: {}, title: null };
    const listeners: ((event: unknown) => void)[] = [];
    const transport = fakeTransport();
    const base = transport.call;
    const demo = { id: "p1", name: "demo-app", root: "/work/demo-app", last_opened_ms: null, trusted: false };
    transport.call = ((r: Request) =>
      r.method === "permissions.pending"
        ? Promise.resolve({ type: "permissions.pending", data: [request] })
        : r.method === "projects.open"
          ? Promise.resolve({ type: "projects.project", data: demo })
          : base(r)) as Transport["call"];
    transport.onEvent = (listener) => {
      listeners.push(listener as (event: unknown) => void);
      return () => {};
    };
    localStorage.setItem("ovra.project", "p1");
    localStorage.setItem("ovra.layout", '{"agentsInCode":true}');
    const target = document.createElement("div");
    document.body.append(target);
    const app = mount(Shell, { target, props: { transport } });
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    const column = () => target.querySelector("[data-testid=agents]");
    const float = () => target.querySelector<HTMLElement>("[data-testid=request-float]");
    const chip = () => target.querySelector<HTMLButtonElement>("[data-testid=needs-you]");
    // Shown (as the tests' setup asks): the cards are in the column.
    expect(column()?.hasAttribute("data-hidden")).toBe(false);
    expect(float()).toBeNull();
    expect(column()?.querySelector("[data-testid=approvals]")).not.toBeNull();
    expect(chip()?.textContent).toBe("1 needs you");

    await listCommands()
      .find((c) => c.id === "layout.toggle_agents")
      ?.run();
    flushSync();
    // Hidden: the column takes no room, and the cards float over the code.
    expect(column()?.hasAttribute("data-hidden")).toBe(true);
    expect(float()?.hidden).toBe(false);
    expect(float()?.querySelector("[data-testid=approvals]")).not.toBeNull();
    expect(chip()?.textContent).toBe("1 needs you");

    // A new request does not bring the column back.
    for (const listener of listeners) listener({ type: "permissions.requested", data: { ...request, id: "r2" } });
    flushSync();
    expect(column()?.hasAttribute("data-hidden")).toBe(true);
    expect(chip()?.textContent).toBe("2 needs you");

    // Open in Tasks: the oldest request's task opens there, and the cards go back to the Agents panel.
    [...(float()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Open in Tasks")?.click();
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    expect(focusMode.on).toBe(true);
    expect(reveal.session).toBe("s1");
    expect(float()).toBeNull();
    expect(column()?.querySelector("[data-testid=approvals]")).not.toBeNull();
    unmount(app);
    target.remove();
    focusMode.set(false);
    reveal.session = null;
    localStorage.clear();
  });

  it("checks Claude again on the start screen when the window comes back, and warns of an API key", async () => {
    const transport = fakeTransport();
    const base = transport.call;
    let checks = 0;
    transport.call = ((r: Request) => {
      if (r.method !== "agents.setup") return base(r);
      checks++;
      // An API key set meanwhile: Claude is ready, but the key pays.
      return Promise.resolve({ type: "agents.setup", data: { ...READY, api_key_in_env: checks > 1 } });
    }) as Transport["call"];
    const target = document.createElement("div");
    const app = mount(Shell, { target, props: { transport } });
    const settled = async () => {
      flushSync();
      await new Promise((resolve) => setImmediate(resolve));
      flushSync();
    };
    await settled();
    expect(checks).toBe(1);
    expect(target.querySelector("[data-testid=claude-api-key]")).toBeNull();
    window.dispatchEvent(new FocusEvent("focus"));
    await settled();
    expect(checks).toBe(2);
    expect(target.querySelector("[data-testid=claude-api-key]")?.textContent).toContain("ANTHROPIC_API_KEY");
    unmount(app);
  });

  it("explains a refused address instead of retrying", async () => {
    const router = new FrameRouter(() => {}, "connecting");
    const target = document.createElement("div");
    const app = mount(Shell, { target, props: { transport: router } });
    flushSync();
    router.setStatus("refused");
    await new Promise((resolve) => setImmediate(resolve));
    flushSync();
    expect(target.querySelector("[role=status]")?.textContent).toBe(
      "Core unavailable: it no longer accepts this address",
    );
    expect(target.querySelector("[aria-labelledby=refused-title] h2")?.textContent).toBe("Ovra was restarted");
    expect(target.querySelector("[aria-labelledby=refused-title]")?.textContent).toContain("OVRA_URL=");
    unmount(app);
  });

  describe("start screen title bar", () => {
    const key = (el: Element | null, code: string) =>
      el?.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));

    let target: HTMLElement;
    let app: Record<string, unknown>;
    beforeAll(() => {
      target = document.body.appendChild(document.createElement("div"));
      app = mount(Shell, { target, props: { transport: fakeTransport() } });
      flushSync();
    });
    afterAll(() => {
      unmount(app);
      target.remove();
    });

    it("keeps only Settings, with Ovra's panes only while no project is open", () => {
      // No project: no rail, no search field, no panel toggles, no More menu.
      expect(target.querySelector("nav[aria-label=Views] button")).toBeNull();
      const title = target.querySelector("header.title");
      const shown = [...(title?.querySelectorAll("button") ?? [])].filter((b) => !b.closest("[hidden]"));
      expect(shown.map((b) => b.getAttribute("aria-label"))).toEqual(["Settings"]);
      const settings = shown[0];
      // A press hides the tooltip until the pointer leaves.
      settings?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      expect(settings?.hasAttribute("data-hush")).toBe(true);
      settings?.dispatchEvent(new PointerEvent("pointerleave"));
      expect(settings?.hasAttribute("data-hush")).toBe(false);

      settings?.click();
      flushSync();
      const view = target.querySelector("[role=dialog][data-testid=settings]");
      const panes = [...(view?.querySelectorAll("nav button") ?? [])].map((b) => b.textContent);
      expect(panes).toEqual([
        "Agents",
        "Notifications",
        "Editor",
        "Setup check",
        "Keyboard",
        "Phone",
        "Remote machines",
        "Accessibility",
        "About",
      ]);
      key(view, "Escape");
      flushSync();
      expect(target.querySelector("[data-testid=settings]")).toBeNull();
    });

    it("opens the audit log from its command in the main area", async () => {
      await listCommands()
        .find((c) => c.id === "audit.toggle")
        ?.run();
      flushSync();
      const view = target.querySelector("main [data-testid=audit]");
      expect(view).not.toBeNull();
      expect(target.querySelector(".shell")?.classList.contains("viewing")).toBe(true);
      key(view, "Escape");
      flushSync();
      expect(target.querySelector("[data-testid=audit]")).toBeNull();
      expect(target.querySelector("main")?.hidden).toBe(true);
    });
  });
});

const INFO = { type: "info", data: { name: "ovra", version: "0.0.0", mode: "test" } };

const READY = {
  path: null,
  executable: "/usr/local/bin/claude",
  version: "2.1.0",
  state: { state: "ready" },
  billing: { kind: "subscription" },
  api_key_in_env: false,
} as const;
