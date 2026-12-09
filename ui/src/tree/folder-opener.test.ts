import { describe, expect, it } from "vitest";
import type { Project } from "../lib/protocol";
import { FAKE_HOME, FakeCore } from "./fake-core";
import { FolderOpener } from "./folder-opener.svelte";

/** A fake core with the system's folder dialog, which answers with `picked`. */
class DialogCore extends FakeCore {
  picks = 0;
  constructor(public picked: string | null | Error) {
    super();
  }
  async pickFolder(): Promise<string | null> {
    this.picks++;
    if (this.picked instanceof Error) throw this.picked;
    return this.picked;
  }
}

function setup(core: FakeCore) {
  const opened: Project[] = [];
  return { opener: new FolderOpener(core, (p) => opened.push(p)), opened };
}

/** The calls but the look inside a folder for repositories before it opens. */
const opening = (core: FakeCore) =>
  core.calls.filter((c) => !(c.method === "projects.folders" && "params" in c && c.params?.path !== undefined));
const methods = (core: FakeCore) => opening(core).map((c) => c.method);

describe("FolderOpener", () => {
  it("adds and opens the picked folder through the core", async () => {
    const core = new DialogCore("/work/app");
    const { opener, opened } = setup(core);
    expect(opener.native).toBe(true);
    await opener.pick();
    expect(opener.browsing).toBe(false);
    expect(opening(core)).toEqual([
      { method: "projects.add", params: { root: "/work/app" } },
      { method: "projects.open", params: { id: "p1" } },
    ]);
    expect(opened.map((p) => p.root)).toEqual(["/work/app"]);
    expect(opener.error).toBeNull();
  });

  it("does nothing when the dialog is cancelled", async () => {
    const core = new DialogCore(null);
    const { opener, opened } = setup(core);
    await opener.pick();
    expect(core.calls).toEqual([]);
    expect(opened).toEqual([]);
    expect(opener.error).toBeNull();
  });

  it("reports a dialog that fails", async () => {
    const { opener } = setup(new DialogCore(new Error("no display")));
    await opener.pick();
    expect(opener.error).toBe("no display");
  });

  it("shows Ovra's folder browser without the system dialog", async () => {
    const core = new FakeCore();
    const { opener } = setup(core);
    expect(opener.native).toBe(false);
    opener.error = "an old error";
    await opener.pick();
    expect(opener.browsing).toBe(true);
    expect(opener.error).toBeNull();
    expect(core.calls).toEqual([]);
  });

  it("opens one dropped folder and refuses several", async () => {
    const core = new FakeCore();
    const { opener, opened } = setup(core);
    await opener.drop(["/a", "/b"]);
    expect(opener.error).toBe("Drop one folder at a time.");
    expect(core.calls).toEqual([]);
    await opener.drop(["/work/docs"]);
    expect(opener.error).toBeNull();
    expect(methods(core)).toEqual(["projects.add", "projects.open"]);
    expect(opened.map((p) => p.root)).toEqual(["/work/docs"]);
  });

  it("checks a dropped or picked path like a typed one", async () => {
    const core = new FakeCore();
    const { opener } = setup(core);
    await opener.drop(["relative/dir"]);
    expect(opener.error).toBe("Use the full path to a folder, for example /home/you/my-app.");
    expect(core.calls).toEqual([]);
  });

  it("reads a leading ~ as the home folder the core names", async () => {
    const core = new FakeCore();
    core.folders.set(FAKE_HOME, []);
    const { opener, opened } = setup(core);
    expect(await opener.open("~/demo-app/")).toBe(true);
    expect(opening(core).slice(0, 2)).toEqual([
      { method: "projects.folders", params: {} },
      { method: "projects.add", params: { root: `${FAKE_HOME}/demo-app/` } },
    ]);
    expect(opened.map((p) => p.root)).toEqual([`${FAKE_HOME}/demo-app/`]);
  });

  it("leaves ~ alone inside a name, and when the core cannot name the home folder", async () => {
    const core = new FakeCore();
    const { opener } = setup(core);
    await opener.open("~demo");
    expect(core.calls).toEqual([]);
    await opener.open("~/demo");
    expect(methods(core)).toEqual(["projects.folders"]);
    expect(opener.error).toBe("Use the full path to a folder, for example /home/you/my-app.");
  });

  it("creates a new project in a folder typed with ~", async () => {
    const core = new FakeCore();
    core.folders.set(FAKE_HOME, []);
    const { opener } = setup(core);
    await opener.create("~/code", "app");
    expect(core.calls.find((c) => c.method === "projects.create")).toEqual({
      method: "projects.create",
      params: { parent: `${FAKE_HOME}/code`, name: "app" },
    });
  });

  it("ignores a second open while one is running", async () => {
    const core = new DialogCore("/work/app");
    const { opener } = setup(core);
    const first = opener.open("/work/app");
    await opener.pick();
    await first;
    expect(core.picks).toBe(0);
    expect(methods(core)).toEqual(["projects.add", "projects.open"]);
  });

  it("accepts a Windows UNC path", async () => {
    const core = new FakeCore();
    const { opener } = setup(core);
    await opener.drop(["\\\\server\\share\\app"]);
    expect(opener.error).toBeNull();
    expect(opening(core)[0]).toEqual({ method: "projects.add", params: { root: "\\\\server\\share\\app" } });
  });

  it("opens nothing else while the dialog is up", async () => {
    let answer: (path: string) => void = () => {};
    const core = new DialogCore(null);
    core.pickFolder = () => new Promise((resolve) => (answer = resolve));
    const { opener, opened } = setup(core);
    const picking = opener.pick();
    await opener.drop(["/work/dropped"]);
    answer("/work/picked");
    await picking;
    expect(opened.map((p) => p.root)).toEqual(["/work/picked"]);
  });

  it("opens a known project only once at a time", async () => {
    const core = new FakeCore(undefined, [{ id: "p1", name: "a", root: "/a", last_opened_ms: null, trusted: false }]);
    const { opener, opened } = setup(core);
    const project = core.projects[0] as Project;
    await Promise.all([opener.openKnown(project), opener.openKnown(project)]);
    expect(opened).toHaveLength(1);
  });

  it("opens a folder of repositories as a group of projects", async () => {
    const core = new FakeCore();
    core.folders.set("/work", [{ name: "spark", git: false }]);
    core.folders.set("/work/spark", [
      { name: "api", git: true },
      { name: "app", git: true },
      { name: "notes", git: false },
    ]);
    const { opener, opened } = setup(core);
    expect(await opener.open("/work/spark")).toBe(true);
    expect(methods(core)).toEqual(["projects.add", "projects.add", "projects.group", "projects.open"]);
    expect(core.calls.find((c) => c.method === "projects.group")).toEqual({
      method: "projects.group",
      params: { name: "spark", projects: ["p1", "p2"] },
    });
    expect(opened.map((p) => p.root)).toEqual(["/work/spark/api"]);
  });

  it("opens a repository with repositories inside as one project", async () => {
    const core = new FakeCore();
    core.folders.set("/work", [{ name: "mono", git: true }]);
    core.folders.set("/work/mono", [
      { name: "a", git: true },
      { name: "b", git: true },
    ]);
    const { opener } = setup(core);
    await opener.open("/work/mono");
    expect(methods(core)).toEqual(["projects.add", "projects.open"]);
  });
});
