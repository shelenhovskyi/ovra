import { describe, expect, it } from "vitest";
import type { Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import {
  addToGitignore,
  handleOpenInPreview,
  ignoreLine,
  openInDefaultApp,
  openWithApp,
  previewItem,
  withLine,
} from "./file-items";

/** A transport that records calls and answers them with `answer`. */
function fake(answer: (request: Request) => unknown, pickApp?: () => Promise<string | null>) {
  const calls: Request[] = [];
  const failures: string[] = [];
  const transport = {
    call: async (request: Request) => {
      calls.push(request);
      return answer(request);
    },
    ...(pickApp ? { filesOut: { pickApp } } : {}),
  } as unknown as Transport;
  return { calls, failures, host: { transport, project: "p1", fail: (m: string) => void failures.push(m) } };
}

const refused = (code: "not_found" | "forbidden", message: string) => new CoreError({ code, message });

describe("file items", () => {
  it("offers Open in Preview for .html pages only, while the side can show them", () => {
    expect(previewItem("site/index.html")).toBeNull();
    const opened: string[] = [];
    const off = handleOpenInPreview((path) => void opened.push(path));
    expect(previewItem("notes.md")).toBeNull();
    expect(previewItem(".cache/a.html")).toBeNull();
    previewItem("site/Index.HTM")?.run();
    expect(opened).toEqual(["site/Index.HTM"]);
    off();
    expect(previewItem("site/index.html")).toBeNull();
  });

  it("anchors .gitignore lines at the project folder and escapes git's pattern signs", () => {
    expect(ignoreLine("dist", true)).toBe("/dist/");
    expect(ignoreLine("a/notes #1 [draft].md", false)).toBe("/a/notes \\#1 \\[draft\\].md");
    expect(ignoreLine("!keep ", false)).toBe("/\\!keep\\ ");
    expect(ignoreLine("out/", true)).toBe("/out/");
    expect(ignoreLine("x\n*", false)).toBeNull();
  });

  it("adds a line once, on a line of its own", () => {
    expect(withLine("", "/a")).toBe("/a\n");
    expect(withLine("node_modules", "/a")).toBe("node_modules\n/a\n");
    expect(withLine("x\n/a\n", "/a")).toBe("x\n/a\n");
  });

  it("writes .gitignore, making it when there is none, and says why when it cannot", async () => {
    const made = fake((r) => {
      if (r.method === "fs.read_file") throw refused("not_found", "no such file");
      return { type: "fs.written", data: { mtime_ms: 1 } };
    });
    await addToGitignore(made.host, "out", true);
    expect(made.calls.at(-1)).toEqual({
      method: "fs.write_file",
      params: { project: "p1", path: ".gitignore", text: "/out/\n", expected_mtime_ms: null },
    });

    const kept = fake((r) =>
      r.method === "fs.read_file"
        ? { type: "fs.file", data: { path: ".gitignore", size: 3, mtime_ms: 7, body: { kind: "text", text: "/a\n" } } }
        : { type: "fs.written", data: { mtime_ms: 8 } },
    );
    await addToGitignore(kept.host, "b.log", false);
    expect(kept.calls.at(-1)).toMatchObject({ params: { text: "/a\n/b.log\n", expected_mtime_ms: 7 } });
    await addToGitignore(kept.host, "a", false);
    expect(kept.calls.filter((c) => c.method === "fs.write_file")).toHaveLength(1);

    const broken = fake(() => {
      throw refused("not_found", "no such file");
    });
    await addToGitignore(broken.host, "x\n*", false);
    expect(broken.failures).toEqual(["Could not add it to .gitignore: its name has a line break"]);
    expect(broken.calls.some((c) => c.method === "fs.write_file")).toBe(false);

    const locked = fake(() => {
      throw refused("forbidden", ".gitignore is read-only");
    });
    await addToGitignore(locked.host, "x", false);
    expect(locked.failures).toEqual(["Could not add it to .gitignore: .gitignore is read-only"]);
  });

  it("opens in the default app and says the core's reason when it refuses", async () => {
    const opened = fake(() => ({ type: "ok" }));
    await openInDefaultApp(opened.host, "site/index.html");
    expect(opened.calls).toEqual([{ method: "open.default", params: { project: "p1", path: "site/index.html" } }]);
    const program = fake(() => {
      throw refused("forbidden", "run.sh could run as a program");
    });
    await openInDefaultApp(program.host, "run.sh");
    expect(program.failures).toEqual(["Could not open run.sh: run.sh could run as a program"]);
  });

  it("opens with the app the person picked, and does nothing when they cancel", async () => {
    let pick: string | null = null;
    const chosen = fake(
      () => ({ type: "ok" }),
      async () => pick,
    );
    await openWithApp(chosen.host, "a.html");
    expect(chosen.calls).toEqual([]);
    const failing = fake(
      () => ({ type: "ok" }),
      async () => {
        throw new Error("The app dialog failed");
      },
    );
    await openWithApp(failing.host, "a.html");
    expect(failing.failures).toEqual(["Could not open a.html: The app dialog failed"]);
    pick = "/Applications/Safari.app";
    await openWithApp(chosen.host, "a.html");
    expect(chosen.calls).toEqual([
      { method: "open.with", params: { project: "p1", path: "a.html", app: "/Applications/Safari.app" } },
    ]);
  });
});
