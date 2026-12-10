// Files the person drops on or pastes into a message box become @ chips
// (docs/specs/task-context.md, "Dropped and pasted files"). A file of the
// project is only named, as when it is picked with @. A file from elsewhere
// is copied into the project's attachments folder first, which git
// ignores, because the agent reads only the project: the drop or the paste
// is the person's explicit action, as a drop on the file tree is. An image
// small enough for a model becomes an image chip with a thumbnail: an agent
// that sees images gets the image itself.

import { SvelteMap } from "svelte/reactivity";
import { PATHS_DRAG_TYPE } from "../lib/drag";
import { filesOut } from "../lib/files-out.svelte";
import type { ContextWarning, ContextWhat, ProjectId } from "../lib/protocol";
import type { Transport, WindowDrop } from "../lib/transport";

/** A pasted or dropped file can be this large at most (the core's limit). */
const MAX_BYTES = 10 * 1024 * 1024;

/** `path` relative to the folder `root`, or null outside it. Separators may be `/` or `\`. */
export function relativeTo(root: string, path: string): string | null {
  const norm = (p: string) => p.replaceAll("\\", "/").replace(/\/+$/, "");
  const [base, full] = [norm(root), norm(path)];
  // Windows paths compare without case.
  const windows = /^[a-z]:\//i.test(base);
  const prefix = `${base}/`;
  const inside = windows ? full.toLowerCase().startsWith(prefix.toLowerCase()) : full.startsWith(prefix);
  if (!inside) return null;
  const rel = full.slice(prefix.length);
  return rel.split("/").some((part) => part === "" || part === "." || part === "..") ? null : rel;
}

/** One image, at most, that goes to the agent as an image (the core's limit); a larger one stays a file. */
export const MAX_IMAGE_BYTES = 3_750_000;

/** Whether `path` names an image an agent can be shown. */
export function isImageName(path: string): boolean {
  return /\.(png|jpe?g|gif|webp)$/i.test(path);
}

/** Thumbnails kept at most. */
const MAX_THUMBNAILS = 16;

/** A thumbnail's longest side in pixels: sharp in the large peek on a 2x screen. */
const THUMBNAIL_EDGE = 640;

/** An image is read for its thumbnail up to this size; past it the chip shows the file icon. */
const MAX_THUMBNAIL_SOURCE = 40 * 1024 * 1024;

/** Thumbnails of image chips as data URLs, by project and path, oldest first. */
const thumbnails = new SvelteMap<string, string>();

/** The thumbnail of the image at `path`, once its chip was added. */
export function thumbnail(project: ProjectId, path: string): string | undefined {
  return thumbnails.get(`${project}\n${path}`);
}

/**
 * The thumbnail of a chip's image: an image item's, or a file's that is an
 * image too large to go to the agent as one (it still shows as a picture).
 */
export function chipThumbnail(project: ProjectId, what: ContextWhat): string | undefined {
  return what.kind === "image" || what.kind === "file" ? thumbnail(project, what.path) : undefined;
}

/** Thumbnails by the pill name they last had (`inline.ts`), for the words of a sent message. */
const byLabel = new SvelteMap<string, string>();

/** Keeps the thumbnail of `path` under the pill name `label`. */
export function nameThumbnail(project: ProjectId, path: string, label: string): void {
  const url = thumbnail(project, path);
  if (!url) return;
  byLabel.delete(label);
  byLabel.set(label, url);
  for (const old of [...byLabel.keys()].slice(0, -MAX_THUMBNAILS)) byLabel.delete(old);
}

/** The thumbnail last shown on a pill named `label`. */
export function labelThumbnail(label: string): string | undefined {
  return byLabel.get(label);
}

/** The thumbnail of the image at `path` of any project, kept since its chip was added. */
export function anyThumbnail(path: string): string | undefined {
  for (const [key, url] of thumbnails) if (key.endsWith(`\n${path}`)) return url;
  return undefined;
}

/**
 * A project path as an item: a folder when the core can list it, an image
 * when it is one a model takes, else a file. Any image keeps a thumbnail for
 * its chip, also one too large to go as an image (an iPhone screenshot often
 * is): the agent then reads the file.
 */
export async function itemFor(transport: Transport, project: ProjectId, path: string): Promise<ContextWhat> {
  try {
    await transport.call({ method: "fs.list_dir", params: { project, path } });
    return { kind: "folder", path };
  } catch {
    if (!isImageName(path)) return { kind: "file", path };
    const size = await readThumbnail(transport, project, path);
    return size !== null && size <= MAX_IMAGE_BYTES ? { kind: "image", path } : { kind: "file", path };
  }
}

/** Keeps the image's thumbnail; its size in bytes, or null when it cannot be read as an image. */
async function readThumbnail(transport: Transport, project: ProjectId, path: string): Promise<number | null> {
  try {
    const image = await readImage(transport, project, path);
    if (!image) return null;
    const url = (await shrink(image.mime, image.base64)) ?? `data:${image.mime};base64,${image.base64}`;
    const key = `${project}\n${path}`;
    thumbnails.delete(key);
    thumbnails.set(key, url);
    // Only the latest ones: a chip whose thumbnail went shows the image icon.
    for (const old of [...thumbnails.keys()].slice(0, -MAX_THUMBNAILS)) thumbnails.delete(old);
    return image.size;
  } catch {
    return null;
  }
}

/** The image's bytes, in parts when it is larger than `fs.read_file` reads; null when it is no image. */
async function readImage(
  transport: Transport,
  project: ProjectId,
  path: string,
): Promise<{ mime: string; base64: string; size: number } | null> {
  const read = await transport.call({ method: "fs.read_file", params: { project, path } });
  const { body, size } = read.data;
  if (body.kind === "binary")
    return body.mime.startsWith("image/") ? { mime: body.mime, base64: body.base64, size } : null;
  if (body.kind !== "too_large" || size > MAX_THUMBNAIL_SOURCE) return null;
  const parts: string[] = [];
  let mime = "";
  for (let offset = 0, total = size; offset < total; ) {
    const part = await transport.call({ method: "fs.read_part", params: { project, path, offset } });
    const bytes = atob(part.data.base64);
    if (bytes.length === 0) break;
    parts.push(bytes);
    mime = part.data.mime;
    total = Math.min(part.data.size, MAX_THUMBNAIL_SOURCE);
    offset += bytes.length;
  }
  return { mime, base64: btoa(parts.join("")), size };
}

/**
 * The image made small for a thumbnail (a whole screenshot as a data URL
 * would weigh megabytes); null where the page cannot draw it, as in tests.
 */
async function shrink(mime: string, base64: string): Promise<string | null> {
  if (typeof createImageBitmap !== "function" || typeof document === "undefined") return null;
  try {
    const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
    const bitmap = await createImageBitmap(new Blob([bytes], { type: mime }));
    const scale = Math.min(1, THUMBNAIL_EDGE / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    canvas.getContext("2d")?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    bitmap.close();
    // A photo stays small as JPEG; a screenshot or a drawing keeps its edges (and see-through parts) as PNG.
    return canvas.toDataURL(mime === "image/jpeg" ? "image/jpeg" : "image/png", 0.85);
  } catch {
    return null;
  }
}

/** A drop's paths relative to `root` when all are inside it, else null (it needs a copy). */
export function insidePaths(root: string, drop: WindowDrop): string[] | null {
  const inside = drop.paths.map((path) => relativeTo(root, path));
  return inside.every((path) => path !== null) ? (inside as string[]) : null;
}

/** Copies a drop into the attachments folder (as one: the drop is one id); the copies' paths. */
export async function copyDrop(transport: Transport, project: ProjectId, drop: WindowDrop): Promise<string[]> {
  if (!transport.importDrop) throw new Error("Files from outside the project cannot be added here.");
  const dir = await transport.call({ method: "context.attachments", params: { project } });
  const done = await transport.importDrop(drop.id, project, dir.data.path, "keep_both");
  return done.kind === "copied" ? done.paths : [];
}

/**
 * The names among `paths` (absolute, or bare file names) whose copy would
 * be a secret store, by the core's chip check: those wait for the person's
 * "Copy anyway", since every agent of the project can read an attachment.
 * The file's folder counts too (`.ssh/id_ed25519`).
 */
export async function secretLooking(transport: Transport, project: ProjectId, paths: string[]): Promise<string[]> {
  if (paths.length === 0) return [];
  const tail = (path: string) => {
    const parts = path
      .replaceAll("\\", "/")
      .split("/")
      .filter((p) => p && p !== "." && p !== "..");
    return parts.slice(-2).join("/") || "file";
  };
  const items = paths.map((path) => ({ kind: "file" as const, path: `${ATTACHMENTS}/${tail(path)}` }));
  // The core checks 20 items a call at most.
  const notes: (ContextWarning | null)[] = [];
  for (let at = 0; at < items.length; at += 20) {
    const batch = items.slice(at, at + 20);
    const answer = await transport.call({ method: "context.check", params: { project, items: batch } });
    notes.push(...answer.data.notes);
  }
  return paths.filter((_, i) => notes[i] === "secret_file" || notes[i] === "secret_text").map(baseName);
}

function baseName(path: string): string {
  return path.replaceAll("\\", "/").replace(/\/+$/, "").split("/").at(-1) ?? path;
}

/** How a chip names the project's attachments, which the core keeps in Ovra's data folder (`context.attachments`). */
const ATTACHMENTS = ".ovra-attachments";

/** Saves pasted or dropped files in the attachments folder; their project paths. */
export async function attachFiles(transport: Transport, project: ProjectId, files: File[]): Promise<string[]> {
  const paths: string[] = [];
  for (const file of files) {
    if (file.size > MAX_BYTES) throw new Error(`${file.name || "The file"} is larger than 10 MB.`);
    const data = await base64(file);
    const name = file.name || `pasted.${file.type.split("/")[1]?.replace(/[^a-z0-9]/gi, "") || "bin"}`;
    const saved = await transport.call({ method: "context.attach", params: { project, name, data } });
    paths.push(saved.data.path);
  }
  return paths;
}

function base64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const url = String(reader.result);
      resolve(url.slice(url.indexOf(",") + 1));
    };
    reader.onerror = () => reject(reader.error ?? new Error("The file could not be read."));
    reader.readAsDataURL(file);
  });
}

/** The files a paste carries, unless it carries text to paste as text (a name copied with its file is not that). */
export function pastedFiles(data: DataTransfer | null): File[] {
  const files = [...(data?.files ?? [])];
  if (files.length === 0) return [];
  const text = data?.getData("text/plain").trim() ?? "";
  return text === "" || files.some((file) => text.endsWith(file.name)) ? files : [];
}

export type DropHandlers = {
  /** Files are over the box (true) or left it (false). */
  over(on: boolean): void;
  /** Files dropped onto the window over the box (the desktop app). */
  window(drop: WindowDrop): void;
  /** File tree rows: project paths. */
  rows(paths: string[]): void;
  /** Files the page got without paths (a browser). */
  files(files: File[]): void;
};

/** Marks a drop zone (one per element), so a zone inside another one keeps its own drops. */
const ZONE = "data-drop-zone";

/**
 * Makes `box` take files: from the file tree, from the system's file
 * manager (the window reports those to the desktop app, with their paths)
 * and, in a browser, as the page's own drops. A zone inside `box` (an answer
 * field in the conversation) keeps what lands on it. Returns the cleanup.
 */
export function dropZone(box: HTMLElement, transport: Transport, on: DropHandlers): () => void {
  box.setAttribute(ZONE, "");
  const mine = (el: Element | null | undefined) => !!el && box.contains(el) && el.closest(`[${ZONE}]`) === box;
  const hits = (at: { x: number; y: number }) => mine(document.elementFromPoint?.(at.x, at.y));
  let overNow = false;
  const over = (next: boolean) => {
    if (next === overNow) return;
    overNow = next;
    on.over(next);
  };
  const offOver = transport.onDragOver?.((at) => over(at !== null && hits(at)));
  const offDrop = transport.onDrop?.((drop) => {
    const here = hits(drop);
    over(false);
    if (!here) return;
    // File tree rows dragged out as files and dropped back here: still rows.
    const own = filesOut.own();
    if (own) on.rows(own.paths);
    else on.window(drop);
  });
  // The desktop app reports files from outside itself; the page sees only rows.
  const pageFiles = transport.onDrop === undefined;
  const takes = (e: DragEvent) => {
    const types = [...(e.dataTransfer?.types ?? [])];
    return types.includes(PATHS_DRAG_TYPE) || (pageFiles && types.includes("Files"));
  };
  const dragover = (e: DragEvent) => {
    if (!takes(e)) return;
    if (!mine(e.target instanceof Element ? e.target : null)) {
      over(false);
      return;
    }
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    over(true);
  };
  const dragleave = (e: DragEvent) => {
    if (!(e.relatedTarget instanceof Node && box.contains(e.relatedTarget))) over(false);
  };
  const drop = (e: DragEvent) => {
    if (!takes(e) || !mine(e.target instanceof Element ? e.target : null)) return;
    e.preventDefault();
    over(false);
    const rows = e.dataTransfer?.getData(PATHS_DRAG_TYPE) ?? "";
    if (rows) on.rows(rows.split("\n").filter(Boolean));
    else on.files([...(e.dataTransfer?.files ?? [])]);
  };
  box.addEventListener("dragenter", dragover);
  box.addEventListener("dragover", dragover);
  box.addEventListener("dragleave", dragleave);
  box.addEventListener("drop", drop);
  return () => {
    offOver?.();
    offDrop?.();
    box.removeAttribute(ZONE);
    box.removeEventListener("dragenter", dragover);
    box.removeEventListener("dragover", dragover);
    box.removeEventListener("dragleave", dragleave);
    box.removeEventListener("drop", drop);
  };
}
