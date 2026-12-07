import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { peeking } from "./peek.svelte";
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
