// PDF.js stands in for tests (`vi.mock("./pdf", () => import("./pdf-fake"))`):
// each drawing adds one page, fails at once while `fake.readable` is off, and
// stopping it rejects it, as destroying a real one does.
import type { Drawing } from "./pdf";

export const fake = { readable: true, drawings: [] as { reject: (e: Error) => void }[] };

export function pdfPages(
  _bytes: Uint8Array,
  _width: number,
  _ratio: number,
  add: (canvas: HTMLCanvasElement) => void,
): Drawing {
  let reject: (e: Error) => void = () => {};
  const done = new Promise<void>((_, no) => {
    reject = no;
  });
  fake.drawings.push({ reject });
  if (!fake.readable) reject(new Error("Invalid PDF structure"));
  else add(document.createElement("canvas"));
  return { done, stop: () => reject(new Error("Worker was destroyed")) };
}
