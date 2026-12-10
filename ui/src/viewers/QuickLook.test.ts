import { flushSync, mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { fake } from "./pdf-fake";
import { peeking, peekOutside } from "./peek.svelte";
import TestHost from "./TestHost.svelte";

vi.mock("./pdf", () => import("./pdf-fake"));

HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.open = false;
};

it("says in one plain line that a linked file is not in the project, with nothing to open beside", async () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), quick: true } });
  const missing = new CoreError({ code: "not_found", message: "no such file" });
  peeking.show({ path: "src/gone/mod.rs", line: null, read: () => Promise.reject(missing), beside: () => {} });
  for (let i = 0; i < 3; i++) {
    flushSync();
    await Promise.resolve();
  }
  const look = target.querySelector("[data-testid=quick-look]");
  expect(look?.querySelector("[data-testid=quick-look-error]")?.textContent).toBe("This file is not in the project.");
  expect(look?.querySelector("[data-testid=quick-look-error]")?.classList.contains("error")).toBe(false);
  expect([...(look?.querySelectorAll("button") ?? [])].map((b) => b.textContent?.trim())).not.toContain("Open beside");
  peeking.close();
  unmount(app);
  target.remove();
});

it("shows a picture with no file behind it, with nothing to open beside", async () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), quick: true } });
  const body = { kind: "binary", mime: "image/png", base64: "iVBORw0KGgo=" } as const;
  peeking.show({ path: "f01.png", line: null, read: async () => ({ path: "f01.png", size: 8, mtime_ms: 0, body }) });
  for (let i = 0; i < 3; i++) {
    flushSync();
    await Promise.resolve();
  }
  const look = target.querySelector("[data-testid=quick-look]");
  await vi.waitFor(() =>
    expect(look?.querySelector("img")?.getAttribute("src")).toBe("data:image/png;base64,iVBORw0KGgo="),
  );
  expect([...(look?.querySelectorAll("button") ?? [])].map((b) => b.textContent?.trim())).not.toContain("Open beside");
  peeking.close();
  unmount(app);
  target.remove();
});

it("shows a file outside the project read through the core, with Open and Reveal, a folder in the file manager, and says why one it cannot read stays shut", async () => {
  const calls: { method: string; params: unknown }[] = [];
  const text = { path: "", size: 4, mtime_ms: 0, body: { kind: "text", text: "QA ok" } };
  const call = async (r: { method: string; params: { path: string } }) => {
    calls.push(r);
    if (r.method !== "fs.read_outside") return { type: "ok" };
    if (r.params.path.endsWith("/app-store")) return { type: "fs.dir", data: { path: r.params.path, entries: [] } };
    if (!r.params.path.includes(".ssh")) return { type: "fs.file", data: { ...text, path: r.params.path } };
    throw new CoreError({ code: "forbidden", message: `${r.params.path} holds keys or passwords` });
  };
  const transport = { call, onEvent: () => () => {} } as unknown as Transport;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), quick: true } });
  const settle = async () => {
    for (let i = 0; i < 4; i++) {
      flushSync();
      await Promise.resolve();
    }
  };
  peekOutside(transport, "/tmp/claude-501/s/scratchpad/qa.md", null);
  await settle();
  const look = target.querySelector("[data-testid=quick-look]");
  await vi.waitFor(() => expect(look?.textContent).toContain("QA ok"));
  const buttons = () => [...(look?.querySelectorAll("button") ?? [])];
  expect(buttons().map((b) => b.textContent?.trim())).not.toContain("Open beside");
  buttons()
    .find((b) => b.textContent?.trim() === "Open")
    ?.click();
  await settle();
  expect(calls.at(-1)).toEqual({
    method: "open.default_outside",
    params: { path: "/tmp/claude-501/s/scratchpad/qa.md" },
  });

  // A folder shows in the file manager, and the look stays as it was.
  peekOutside(transport, "~/Projects/spark/app-store", null);
  await settle();
  expect(calls.at(-1)).toEqual({ method: "open.reveal_outside", params: { path: "~/Projects/spark/app-store" } });
  expect(look?.textContent).toContain("QA ok");

  peekOutside(transport, "/Users/a/.ssh/id_ed25519", null);
  await settle();
  await vi.waitFor(() =>
    expect(look?.querySelector("[data-testid=quick-look-error]")?.textContent).toBe(
      "Can't show this file: /Users/a/.ssh/id_ed25519 holds keys or passwords.",
    ),
  );
  peeking.close();
  unmount(app);
  target.remove();
});

it("follows a link in a Markdown file outside the project from that file's folder", async () => {
  const calls: { method: string; params: { path: string } }[] = [];
  const call = async (r: { method: string; params: { path: string } }) => {
    calls.push(r);
    const text = r.params.path.endsWith("a.md") ? "[next](b.md)" : "B";
    return { type: "fs.file", data: { path: r.params.path, size: 1, mtime_ms: 0, body: { kind: "text", text } } };
  };
  const transport = { call, onEvent: () => () => {} } as unknown as Transport;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), quick: true } });
  peekOutside(transport, "/tmp/s/a.md", null);
  const look = target.querySelector("[data-testid=quick-look]");
  await vi.waitFor(() => expect(look?.querySelector("a")).not.toBeNull());
  look?.querySelector("a")?.click();
  await vi.waitFor(() => expect(calls.at(-1)).toEqual({ method: "fs.read_outside", params: { path: "/tmp/s/b.md" } }));
  peekOutside(transport, "~/s/a.md", null);
  const next = () => [...(look?.querySelectorAll("a") ?? [])].find((a) => a.textContent === "next");
  await vi.waitFor(() => expect(look?.querySelector("h2")?.textContent).toBe("a.md~/s"));
  next()?.click();
  await vi.waitFor(() => expect(calls.at(-1)).toEqual({ method: "fs.read_outside", params: { path: "~/s/b.md" } }));
  peeking.close();
  unmount(app);
  target.remove();
});

it("pages with ← and → and its arrows, says where it is, and plays a video read in parts", async () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), quick: true } });
  const body = { kind: "binary", mime: "image/png", base64: "iVBORw0KGgo=" } as const;
  const picture = (path: string) => ({ path, line: null, read: async () => ({ path, size: 8, mtime_ms: 0, body }) });
  const offsets: number[] = [];
  const video = async (offset: number) => {
    offsets.push(offset);
    return { size: 4, mime: "video/mp4", base64: offset < 4 ? "AAA=" : "" };
  };
  const clip = { path: "out/n1.mp4", line: null, read: () => Promise.reject(new Error("unused")), video };
  peeking.showAll([picture("a.png"), clip, picture("b.png")], 0);
  flushSync();
  const look = target.querySelector<HTMLDialogElement>("[data-testid=quick-look]");
  const count = () => look?.querySelector("[data-testid=quick-look-count]")?.textContent;
  expect(count()).toBe("1 of 3");
  expect(look?.querySelector<HTMLButtonElement>("[aria-label=Previous]")?.disabled).toBe(true);
  look?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowRight", bubbles: true }));
  flushSync();
  expect(count()).toBe("2 of 3");
  await vi.waitFor(() => expect(look?.querySelector("video")?.getAttribute("src")).toMatch(/^blob:/), { timeout: 300 });
  // Two parts: 2 bytes, then the last 2.
  expect(offsets).toEqual([0, 2]);
  look?.querySelector<HTMLButtonElement>("[aria-label=Next]")?.click();
  flushSync();
  expect([count(), peeking.shown?.path]).toEqual(["3 of 3", "b.png"]);
  look?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowLeft", bubbles: true }));
  flushSync();
  expect(peeking.shown?.path).toBe("out/n1.mp4");
  peeking.close();
  unmount(app);
  target.remove();
});

it("takes its file's size: text by its height, a picture its own, a stage while paging pictures", async () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), quick: true } });
  const png = { kind: "binary", mime: "image/png", base64: "iVBORw0KGgo=" } as const;
  const picture = (path: string) => ({
    path,
    line: null,
    read: async () => ({ path, size: 8, mtime_ms: 0, body: png }),
  });
  const look = () => target.querySelector<HTMLElement>("[data-testid=quick-look]");
  const text = { kind: "text", text: "# Notes" } as const;
  peeking.show({ path: "a.md", line: null, read: async () => ({ path: "a.md", size: 7, mtime_ms: 0, body: text }) });
  await vi.waitFor(() => expect(look()?.querySelector("[data-testid=markdown-view]")).not.toBeNull());
  expect(look()?.classList.contains("text")).toBe(true);
  peeking.show(picture("a.png"));
  await vi.waitFor(() => expect(look()?.classList.contains("picture")).toBe(true));
  expect(look()?.querySelector("[aria-label=Next]")).toBeNull();
  peeking.showAll([picture("a.png"), picture("b.png")], 0);
  await vi.waitFor(() => expect(look()?.classList.contains("stage")).toBe(true));
  expect(look()?.classList.contains("paging")).toBe(true);
  peeking.close();
  unmount(app);
  target.remove();
});

it("copies what it shows by its button and by Mod+C, and keeps the file's other actions under More", async () => {
  const calls: { method: string; params: unknown }[] = [];
  const call = async (r: { method: string; params: unknown }) => {
    calls.push(r);
    return { type: "ok" };
  };
  const transport = { call, onEvent: () => () => {} } as unknown as Transport;
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  const writeText = vi.fn(async (_: string) => {});
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace, quick: true } });
  const text = { kind: "text", text: "# Notes" } as const;
  const read = async () => ({ path: "docs/a.md", size: 7, mtime_ms: 0, body: text });
  peeking.show({ path: "docs/a.md", line: null, read, project: "p1", beside: () => {} });
  const look = target.querySelector<HTMLDialogElement>("[data-testid=quick-look]");
  await vi.waitFor(() => expect(look?.querySelector("[data-testid=quick-look-copy]")).not.toBeNull());
  look?.querySelector<HTMLButtonElement>("[data-testid=quick-look-copy]")?.click();
  await vi.waitFor(() => expect(look?.querySelector("[data-testid=quick-look-copy]")?.ariaLabel).toBe("Copied"));
  look?.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyC", ctrlKey: true, metaKey: true, bubbles: true }));
  look?.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyC", ctrlKey: true, bubbles: true }));
  look?.dispatchEvent(new KeyboardEvent("keydown", { code: "KeyC", metaKey: true, bubbles: true }));
  // Whichever of Ctrl and Cmd copies on this computer, it did once more: the other alone did nothing.
  expect(writeText.mock.calls.map((c) => c[0])).toEqual(["# Notes", "# Notes"]);
  look?.querySelector<HTMLButtonElement>("[data-testid=quick-look-more]")?.click();
  flushSync();
  const items = () => [...(look?.querySelectorAll<HTMLButtonElement>("[role=menuitem]") ?? [])];
  expect(items().map((b) => b.firstChild?.textContent)).toEqual([
    "Open in default app",
    expect.stringMatching(/^(Reveal in|Open Containing)/),
    "Copy path",
    "Copy relative path",
  ]);
  items()[0]?.click();
  expect(calls.at(-1)).toEqual({ method: "open.default", params: { project: "p1", path: "docs/a.md" } });
  look?.querySelector<HTMLButtonElement>("[data-testid=quick-look-more]")?.click();
  flushSync();
  items()[2]?.click();
  expect(writeText.mock.calls.at(-1)?.[0]).toBe("/demo/docs/a.md");

  // A task's copy of a file: nothing of the project's to open or show; a picture switches its size.
  const png = { kind: "binary", mime: "image/png", base64: "iVBORw0KGgo=" } as const;
  peeking.show({
    path: "a.png",
    line: null,
    read: async () => ({ path: "a.png", size: 8, mtime_ms: 0, body: png }),
    beside: () => {},
  });
  await vi.waitFor(() => expect(look?.querySelector("img")).not.toBeNull());
  look?.querySelector<HTMLButtonElement>("[data-testid=quick-look-more]")?.click();
  flushSync();
  expect(items().map((b) => b.textContent)).toEqual(["Copy relative path", "Actual size"]);
  items()[1]?.click();
  flushSync();
  expect(look?.querySelector(".content")?.classList.contains("actual")).toBe(true);
  peeking.close();
  unmount(app);
  target.remove();
});

it("draws a PDF's pages, and one it cannot read becomes a line that opens it in its own app", async () => {
  const calls: { method: string; params: unknown }[] = [];
  const call = async (r: { method: string; params: unknown }) => {
    calls.push(r);
    return { type: "ok" };
  };
  const transport = { call, onEvent: () => () => {} } as unknown as Transport;
  const workspace = new Workspace();
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(TestHost, { target, props: { transport, workspace, quick: true } });
  const body = { kind: "binary", mime: "application/pdf", base64: "JVBERg==" } as const;
  const path = "out/report.pdf";
  const look = () => target.querySelector("[data-testid=quick-look]");
  fake.readable = true;
  peeking.show({ path, line: null, project: "p1", read: async () => ({ path, size: 4, mtime_ms: 0, body }) });
  await vi.waitFor(() => expect(look()?.querySelectorAll("[data-testid=pdf-view] canvas")).toHaveLength(1), {
    timeout: 300,
  });
  expect(look()?.querySelector("[data-testid=pdf-view]")?.getAttribute("aria-label")).toBe("report.pdf");
  expect(look()?.querySelector("[data-testid=pdf-fallback]")).toBeNull();
  peeking.close();
  flushSync();
  fake.readable = false;
  peeking.show({ path, line: null, project: "p1", read: async () => ({ path, size: 4, mtime_ms: 0, body }) });
  await vi.waitFor(() => expect(look()?.querySelector("[data-testid=pdf-fallback]")).not.toBeNull(), {
    timeout: 300,
  });
  const open = look()?.querySelector<HTMLButtonElement>("[data-testid=pdf-fallback] button");
  expect(open?.textContent).toBe("Open in default app");
  open?.click();
  expect(calls.at(-1)).toEqual({ method: "open.default", params: { project: "p1", path } });
  peeking.close();
  unmount(app);
  target.remove();
});
