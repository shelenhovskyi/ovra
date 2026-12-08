import { flushSync, mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { peeking, peekOutside } from "./peek.svelte";
import TestHost from "./TestHost.svelte";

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

it("shows a file outside the project read through the core, with Open and Reveal, and says why one it cannot read stays shut", async () => {
  const calls: { method: string; params: unknown }[] = [];
  const text = { path: "", size: 4, mtime_ms: 0, body: { kind: "text", text: "QA ok" } };
  const call = async (r: { method: string; params: { path: string } }) => {
    calls.push(r);
    if (r.method !== "fs.read_outside") return { type: "ok" };
    if (r.params.path.startsWith("/tmp/")) return { type: "fs.file", data: { ...text, path: r.params.path } };
    throw new CoreError({
      code: "forbidden",
      message: "outside the project, Ovra opens only files in a temporary folder",
    });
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

  peekOutside(transport, "/Users/a/notes.md", null);
  await settle();
  await vi.waitFor(() =>
    expect(look?.querySelector("[data-testid=quick-look-error]")?.textContent).toBe(
      "Can't show this file: outside the project, Ovra opens only files in a temporary folder.",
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
  peeking.close();
  unmount(app);
  target.remove();
});
