// What Copy puts on the clipboard from the Look (QuickLook.svelte), as Quick
// Look and Claude's own app do (owner, 2026-12-09: "the preview lacks copy
// and the like"): a picture as a picture, so it pastes into a message, a
// document or an image editor; text, Markdown and a patch as their text.
// The file itself (to paste into Finder or Mail) is the menu's Copy file.

import type { View } from "./kind";

/** The text Copy takes from `view`; null for a picture or what shows no text. */
function textOf(view: View | null): string | null {
  if (!view) return null;
  return view.kind === "text" || view.kind === "markdown" || view.kind === "patch" ? view.text : null;
}

/** Whether Copy has something to take from `view`. */
export function copiable(view: View | null): boolean {
  return view?.kind === "image" || textOf(view) !== null;
}

/**
 * The picture at `src` (a data URL) as PNG, the one picture type every
 * clipboard takes: a PNG as it is, any other (JPEG, GIF, WebP, SVG) drawn
 * once on a canvas at its own size.
 */
async function pngOf(src: string): Promise<Blob> {
  if (src.startsWith("data:image/png")) return (await fetch(src)).blob();
  const img = new Image();
  img.src = src;
  await img.decode();
  const canvas = document.createElement("canvas");
  canvas.width = img.naturalWidth || img.width;
  canvas.height = img.naturalHeight || img.height;
  canvas.getContext("2d")?.drawImage(img, 0, 0);
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("the picture could not be drawn"))), "image/png"),
  );
}

/**
 * Puts what `view` shows on the clipboard. The picture goes as a promise of
 * its PNG, so the write starts within the press that asked for it (WebKit
 * refuses a clipboard write made after an await).
 */
export async function copyView(view: View, board: Clipboard = navigator.clipboard): Promise<void> {
  const text = textOf(view);
  if (text !== null) return board.writeText(text);
  if (view.kind !== "image") throw new Error("nothing to copy");
  if (typeof ClipboardItem === "undefined" || typeof board.write !== "function")
    throw new Error("this browser cannot copy pictures");
  await board.write([new ClipboardItem({ "image/png": pngOf(view.src) })]);
}
