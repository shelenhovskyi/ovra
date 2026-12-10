import { flushSync, mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import PdfView from "./PdfView.svelte";
import { fake } from "./pdf-fake";

vi.mock("./pdf", () => import("./pdf-fake"));

it("keeps showing a rewritten PDF when the drawing of the old one is stopped", async () => {
  fake.readable = true;
  fake.drawings.length = 0;
  const props = $state({ base64: "JVBERg==", path: "out/report.pdf" });
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(PdfView, { target, props });
  flushSync();
  props.base64 = "JVBERi0=";
  flushSync();
  await Promise.resolve();
  await Promise.resolve();
  expect(fake.drawings).toHaveLength(2);
  expect(target.querySelector("[data-testid=pdf-fallback]")).toBeNull();
  expect(target.querySelectorAll("[data-testid=pdf-view] canvas")).toHaveLength(1);
  fake.drawings[1]?.reject(new Error("Invalid PDF structure"));
  await Promise.resolve();
  flushSync();
  expect(target.querySelector("[data-testid=pdf-fallback]")?.textContent).toContain("report.pdf cannot be shown here.");
  unmount(app);
  target.remove();
});
