import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { ErrorCode, Project } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { FAKE_HOME, FakeCore } from "./fake-core";
import { FolderOpener } from "./folder-opener.svelte";
import ProjectList from "./ProjectList.svelte";

let cleanup: (() => void) | null = null;
afterEach(() => {
  cleanup?.();
  cleanup = null;
  document.body.innerHTML = "";
});

async function settle(): Promise<void> {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

const projects: Project[] = [
  { id: "p1", name: "app", root: "/work/one/app", last_opened_ms: null, trusted: false },
  { id: "p2", name: "app", root: "/work/two/app", last_opened_ms: null, trusted: false },
  { id: "p3", name: "docs", root: "/work/docs", last_opened_ms: null, trusted: false },
];

/** Lists nothing and answers `projects.add` with the given error, or holds it until `release`. */
class FailingAdd implements Transport {
  release: () => void = () => {};
  constructor(private readonly error: { code: ErrorCode; message: string } | null) {}
  async call(request: { method: string }) {
    if (request.method === "projects.list") return { type: "projects.list", data: [] } as never;
    // The probe for a folder of repositories (folder-opener.svelte.ts) finds none.
    if (request.method === "projects.folders") throw new CoreError({ code: "not_found", message: "probe" });
    if (this.error) throw new CoreError(this.error);
    await new Promise<void>((resolve) => {
      this.release = resolve;
    });
    throw new CoreError({ code: "internal", message: "store crashed" });
  }
  onEvent() {
    return () => {};
  }
}

function mountList(transport: Transport) {
  const opened: string[] = [];
  const target = document.body.appendChild(document.createElement("div"));
  const opener = new FolderOpener(transport, (p) => opened.push(p.id));
  const app = mount(ProjectList, { target, props: { transport, opener } });
  cleanup = () => unmount(app);
  /** The path field, shown first with Type a path instead. */
  const input = () => {
    if (!target.querySelector("input")) {
      [...target.querySelectorAll("button")].find((b) => b.textContent === "Type a path instead")?.click();
      flushSync();
    }
    return target.querySelector("input") as HTMLInputElement;
  };
  const submit = () => target.querySelector<HTMLButtonElement>("button[type=submit]") as HTMLButtonElement;
  const error = () => target.querySelector("[role=alert]")?.textContent ?? null;
  const type = (value: string) => {
    input().value = value;
    input().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const send = async (value: string) => {
    type(value);
    target.querySelector("form")?.requestSubmit();
    await settle();
  };
  return { target, opened, input, submit, error, type, send };
}

describe("ProjectList start screen", () => {
  it("starts a new project in the home folder: a new folder with git, opened at once", async () => {
    const core = new FakeCore();
    core.folders.set(FAKE_HOME, []);
    const asked: string[] = [];
    const call = core.call.bind(core);
    core.call = ((request: { method: string }) => {
      asked.push(request.method);
      return call(request as never);
    }) as typeof core.call;
    const { target, opened } = mountList(core);
    await settle();
    target.querySelector<HTMLButtonElement>("[data-testid=new-project]")?.click();
    await settle();
    const name = target.querySelector<HTMLInputElement>("#new-project-name");
    expect(document.activeElement).toBe(name);
    expect(target.querySelector<HTMLInputElement>("#new-project-parent")?.value).toBe(FAKE_HOME);
    // One way at a time: the typed path waits until the form is gone.
    expect([...target.querySelectorAll("button")].some((b) => b.textContent === "Type a path instead")).toBe(false);
    if (name) name.value = "Book club";
    name?.dispatchEvent(new Event("input", { bubbles: true }));
    target.querySelector<HTMLFormElement>("form.new")?.requestSubmit();
    await settle();
    expect(asked.filter((m) => m !== "projects.list")).toEqual([
      "projects.folders",
      "projects.create",
      "git.init",
      "projects.open",
    ]);
    expect(opened).toHaveLength(1);

    // The same name again: said plainly, and nothing opens.
    target.querySelector<HTMLButtonElement>("[data-testid=new-project]")?.click();
    await settle();
    const again = target.querySelector<HTMLInputElement>("#new-project-name");
    if (again) again.value = "Book club";
    again?.dispatchEvent(new Event("input", { bubbles: true }));
    target.querySelector<HTMLFormElement>("form.new")?.requestSubmit();
    await settle();
    expect(target.querySelector("#new-project-error")?.textContent).toBe("A folder with that name is already there.");
    expect(opened).toHaveLength(1);
  });

  it("clones from an address into a folder named after it, shows progress, stops, and says why one failed", async () => {
    const core = new FakeCore();
    core.folders.set(FAKE_HOME, []);
    const { target, opened } = mountList(core);
    await settle();
    target.querySelector<HTMLButtonElement>("[data-testid=clone-project]")?.click();
    await settle();
    const url = target.querySelector<HTMLInputElement>("#clone-url");
    const name = target.querySelector<HTMLInputElement>("#clone-name");
    expect(document.activeElement).toBe(url);
    expect(target.querySelector<HTMLInputElement>("#clone-parent")?.value).toBe(FAKE_HOME);
    const typeUrl = (value: string) => {
      if (url) url.value = value;
      url?.dispatchEvent(new Event("input", { bubbles: true }));
      flushSync();
    };
    const submit = async () => {
      target.querySelector<HTMLFormElement>("form[aria-label='Clone a repository']")?.requestSubmit();
      await settle();
    };

    // A held clone shows how far it is; Stop ends it and nothing opens.
    core.holdClones = true;
    typeUrl("https://github.com/owner/my-app.git");
    expect(name?.value).toBe("my-app");
    await submit();
    expect(target.querySelector("[data-testid=clone-progress]")?.textContent).toContain("Downloading · 30%");
    expect(url?.readOnly).toBe(true);
    [...target.querySelectorAll("button")].find((b) => b.textContent === "Stop")?.click();
    await settle();
    expect(core.calls.map((c) => c.method)).toContain("projects.clone_cancel");
    expect(target.querySelector("[data-testid=clone-progress]")).toBeNull();
    expect(opened).toEqual([]);

    // A failure is said in the core's words.
    core.holdClones = false;
    core.cloneError = { code: "not_found", message: "No repository at that address." };
    await submit();
    expect(target.querySelector("#clone-error")?.textContent).toBe("No repository at that address.");

    // A name typed by hand stays when the address changes; the clone opens.
    core.cloneError = null;
    if (name) name.value = "work";
    name?.dispatchEvent(new Event("input", { bubbles: true }));
    typeUrl("git@github.com:owner/other.git");
    expect(name?.value).toBe("work");
    await submit();
    const clone = core.calls.filter((c) => c.method === "projects.clone").at(-1);
    expect(clone).toEqual({
      method: "projects.clone",
      params: { url: "git@github.com:owner/other.git", parent: FAKE_HOME, name: "work" },
    });
    expect(opened).toHaveLength(1);
    expect(core.projects.at(-1)?.root).toBe(`${FAKE_HOME}/work`);
  });

  it("keeps a folder typed while the core still looks up the home folder", async () => {
    const core = new FakeCore();
    core.folders.set(FAKE_HOME, []);
    // The core answers where the home folder is only when let go.
    let answer = () => {};
    const call = core.call.bind(core);
    core.call = ((request: Parameters<typeof call>[0]) =>
      request.method === "projects.folders"
        ? new Promise<unknown>((resolve) => {
            answer = () => resolve(call(request));
          })
        : call(request)) as typeof core.call;
    const { target } = mountList(core);
    await settle();
    target.querySelector<HTMLButtonElement>("[data-testid=clone-project]")?.click();
    await settle();
    const parent = target.querySelector<HTMLInputElement>("#clone-parent");
    if (parent) parent.value = "/tmp/elsewhere";
    parent?.dispatchEvent(new Event("input", { bubbles: true }));
    answer();
    await settle();
    expect(target.querySelector<HTMLInputElement>("#clone-parent")?.value).toBe("/tmp/elsewhere");
  });

  it("puts where a new project goes before Create, and Escape cancels back to New project", async () => {
    const core = new FakeCore();
    core.folders.set(FAKE_HOME, []);
    const { target } = mountList(core);
    await settle();
    const button = target.querySelector<HTMLButtonElement>("[data-testid=new-project]");
    button?.click();
    await settle();
    const form = target.querySelector<HTMLFormElement>("form.new");
    const order = [...(form?.querySelectorAll("input, button") ?? [])].map((el) => el.id || el.textContent);
    expect(order).toEqual(["new-project-name", "new-project-parent", "Create", "Cancel"]);
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
    await settle();
    expect(target.querySelector("form.new")).toBeNull();
    expect(document.activeElement).toBe(button);
  });

  it("asks for a full path before calling the core", async () => {
    const t = mountList(new FailingAdd({ code: "internal", message: "should not be called" }));
    await settle();
    for (const path of ["./project", "small"]) {
      t.type(path);
      t.target.querySelector("form")?.requestSubmit();
      await settle();
      expect(t.error()).toBe("Use the full path to a folder, for example /home/you/my-app.");
    }
  });

  it.each([
    ["not_found", "/no/such: No such file", "Folder not found: /no/such"],
    [
      "bad_request",
      "/x/README.md is not a folder",
      "That is not a folder. Choose the folder itself, not a file in it.",
    ],
    ["bad_request", "/root: Permission denied", "/root: Permission denied"],
    ["unavailable", "db locked", "The project store is not available right now."],
    ["internal", "disk on fire", "disk on fire"],
  ] as const)("turns %s (%s) into a human message", async (code, message, expected) => {
    const t = mountList(new FailingAdd({ code, message }));
    await settle();
    await t.send(code === "not_found" ? "/no/such" : "/x/README.md");
    expect(t.error()).toBe(expected);
  });

  it("ties the error to the field and clears it on edit", async () => {
    const t = mountList(new FailingAdd({ code: "not_found", message: "gone" }));
    await settle();
    expect(t.input().labels?.[0]?.textContent).toBe("Folder path");
    expect(t.input().getAttribute("aria-invalid")).toBeNull();
    await t.send("/gone");
    expect(t.input().getAttribute("aria-invalid")).toBe("true");
    const described = t.input().getAttribute("aria-describedby")?.split(" ") ?? [];
    // The error takes the hint's place: it says the same and more.
    expect(described.map((id) => document.getElementById(id)?.textContent)).toEqual(["Folder not found: /gone"]);
    t.type("/gone2");
    expect(t.error()).toBeNull();
    expect(t.input().getAttribute("aria-invalid")).toBeNull();
    expect(document.getElementById("project-root-hint")?.textContent).toBe(
      "Full path, like ~/my-app or /home/you/my-app",
    );
  });

  it("shows a busy button while opening and clears the old error on submit", async () => {
    const core = new FailingAdd(null);
    const t = mountList(core);
    await settle();
    await t.send("relative");
    expect(t.error()).not.toBeNull();
    await t.send("/slow");
    expect(t.error()).toBeNull();
    expect(t.submit().disabled).toBe(true);
    expect(t.submit().textContent).toBe("Opening…");
    core.release();
    await settle();
    expect(t.submit().disabled).toBe(false);
    expect(t.submit().textContent).toBe("Open");
    expect(t.error()).toBe("store crashed");
  });

  it("focuses Choose folder when there are no projects and tucks the path field away", async () => {
    const t = mountList(new FakeCore());
    await settle();
    expect(document.activeElement).toBe(t.target.querySelector("button.pick"));
    expect(t.target.querySelector("input")).toBeNull();
    // Asking for the field focuses it.
    const field = t.input();
    await settle();
    expect(document.activeElement).toBe(field);
  });

  it("shows each path under a Recent heading and moves focus with arrows", async () => {
    const t = mountList(new FakeCore(undefined, structuredClone(projects)));
    await settle();
    expect(t.target.querySelector("h3")?.textContent).toBe("Recent");
    const buttons = [...t.target.querySelectorAll<HTMLButtonElement>("li button")];
    expect(buttons.map((b) => b.querySelector(".path")?.textContent)).toEqual(projects.map((p) => p.root));
    expect(buttons.map((b) => b.tabIndex)).toEqual([0, -1, -1]);
    // Nothing had focus: the first project takes it, so Enter opens it.
    expect(document.activeElement).toBe(buttons[0]);

    const key = (k: string) => {
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
      flushSync();
    };
    buttons[0]?.focus();
    key("ArrowDown");
    expect(document.activeElement).toBe(buttons[1]);
    key("End");
    expect(document.activeElement).toBe(buttons[2]);
    key("ArrowDown");
    expect(document.activeElement).toBe(buttons[2]);
    key("Home");
    expect(document.activeElement).toBe(buttons[0]);
    key("ArrowUp");
    expect(document.activeElement).toBe(buttons[0]);
    key("ArrowDown");
    expect(buttons.map((b) => b.tabIndex)).toEqual([-1, 0, -1]);

    buttons[1]?.click();
    await settle();
    expect(t.opened).toEqual(["p2"]);
  });
});

describe("ProjectList after a lost connection", () => {
  it("loads the list again when the core comes back", async () => {
    const core = new FakeCore();
    core.call = (() => Promise.reject(new Error("connection to core closed"))) as typeof core.call;
    const target = document.body.appendChild(document.createElement("div"));
    const app = mount(ProjectList, { target, props: { transport: core, opener: new FolderOpener(core, () => {}) } });
    cleanup = () => unmount(app);
    await settle();
    expect(target.querySelector("[role=alert]")?.textContent).toBe("connection to core closed");
    core.setStatus("closed");
    core.call = FakeCore.prototype.call.bind(core);
    core.projects = [{ id: "p1", name: "app", root: "/work/app", last_opened_ms: null, trusted: false }];
    core.setStatus("open");
    await settle();
    expect(target.textContent).toContain("/work/app");
    expect(target.querySelector("[role=alert]")).toBeNull();
  });
});

describe("ProjectList with the system's folder dialog", () => {
  class DialogCore extends FakeCore {
    async pickFolder(): Promise<string | null> {
      return "/work/picked";
    }
  }

  it("opens the picked folder from Choose folder, which has focus, and offers a drop", async () => {
    const t = mountList(new DialogCore());
    await settle();
    const pick = t.target.querySelector<HTMLButtonElement>("button.pick");
    // Its key is in the tooltip, not the label.
    expect(pick?.textContent).toBe("Choose folder…");
    expect(pick?.title).toBe("Choose folder (Ctrl+O)");
    expect(document.activeElement).toBe(pick);
    expect(t.target.textContent).toContain("or drop one here");
    pick?.click();
    await settle();
    expect(t.opened).toEqual(["p1"]);
  });

  it("without the dialog, Choose folder shows Ovra's folder browser and no drop", async () => {
    const core = new FakeCore();
    const target = document.body.appendChild(document.createElement("div"));
    const opener = new FolderOpener(core, () => {});
    const app = mount(ProjectList, { target, props: { transport: core, opener } });
    cleanup = () => unmount(app);
    await settle();
    expect(target.textContent).not.toContain("drop");
    target.querySelector<HTMLButtonElement>("button.pick")?.click();
    await settle();
    expect(opener.browsing).toBe(true);
  });
});
