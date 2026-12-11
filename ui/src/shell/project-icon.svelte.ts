// What fills a project's mark (docs/specs/project-icons.md): an icon the
// person picked, else the project's own icon found in its repository, else
// its letters. Kept in the window's storage with the hues; the search runs
// once a day at most per project and reads only a few known places.

import type { FileBody, ProjectId, TaskKind } from "../lib/protocol";
import type { Transport } from "../lib/transport";

const KEY = "ovra.projects.icons";
/** How long a search's answer holds before the next one: a day. */
const FRESH_MS = 24 * 60 * 60 * 1000;
/** The side of the square a found or chosen picture is shrunk to. */
export const ICON_PX = 64;

/** What the person chose for a project's mark. */
export type IconChoice =
  | { kind: "symbol"; symbol: TaskKind }
  | { kind: "emoji"; text: string }
  | { kind: "image"; src: string }
  | { kind: "letters" };

/** What the last search of a project found; `src` absent when nothing. */
type Found = { src?: string; from?: string; at: number };

/** What the mark draws: a picture, a symbol, an emoji, or null for the letters. */
export type Drawn = { src: string } | { symbol: TaskKind } | { emoji: string } | null;

type Lister = (path: string) => Promise<string[] | null>;
type Reader = (path: string) => Promise<string | null>;

/** The folders an app's icon lives in, best first, each with the file names it may have there (null: any picture). */
const PLACES: [string, string[] | null][] = [
  ["ios/Runner/Assets.xcassets/AppIcon.appiconset", null],
  ["android/app/src/main/res/mipmap-xxxhdpi", ["ic_launcher.png", "ic_launcher_round.png"]],
  ["app/src/main/res/mipmap-xxxhdpi", ["ic_launcher.png", "ic_launcher_round.png"]],
  ["src-tauri/icons", ["128x128@2x.png", "128x128.png", "icon.png"]],
  ["web/icons", ["Icon-192.png", "Icon-512.png"]],
  ...["public", "static", "web", "app/public", "assets", "."].map((dir): [string, string[]] => [
    dir,
    [
      "icon.svg",
      "logo.svg",
      "favicon.svg",
      "apple-touch-icon.png",
      "icon.png",
      "logo.png",
      "logo192.png",
      "favicon.png",
    ],
  ]),
];

const PICTURE = /\.(png|svg|jpe?g|webp)$/i;

/** The picture of an app icon set worth reading: the largest named size up to 256 px, else the first. */
export function pickFromSet(names: string[]): string | undefined {
  const pictures = names.filter((n) => /\.png$/i.test(n)).sort();
  const sized = pictures.map((n) => ({ n, px: Math.max(0, ...(n.match(/\d+/g) ?? []).map(Number)) }));
  const fit = sized.filter((s) => s.px > 0 && s.px <= 256).sort((a, b) => b.px - a.px);
  return fit[0]?.n ?? pictures[0];
}

/**
 * The project's own icon as a picture address, and where it came from;
 * null when none of the known places has one.
 */
export async function findIcon(list: Lister, read: Reader): Promise<{ src: string; from: string } | null> {
  const root = (await list("")) ?? [];
  // A native Apple app keeps its icons beside its .xcodeproj, in a folder of the same name.
  const apple = root
    .filter((n) => n.endsWith(".xcodeproj"))
    .flatMap((n) => {
      const app = n.slice(0, -".xcodeproj".length);
      return [`${app}/Assets.xcassets/AppIcon.appiconset`, `${app}/Resources/Assets.xcassets/AppIcon.appiconset`];
    });
  const places: [string, string[] | null][] = [...apple.map((dir): [string, null] => [dir, null]), ...PLACES];
  for (const [dir, names] of places) {
    const here = dir === "." ? root : await list(dir);
    if (!here) continue;
    const wanted = names ? names.filter((n) => here.includes(n)) : [pickFromSet(here)].filter((n) => n !== undefined);
    for (const name of wanted) {
      if (!PICTURE.test(name)) continue;
      const from = dir === "." ? name : `${dir}/${name}`;
      const src = await read(from);
      if (src) return { src, from };
    }
  }
  return null;
}

/** A file's body as a picture address; null for what is not a picture or too large to send. */
export function pictureOf(path: string, body: FileBody): string | null {
  if (body.kind === "binary" && body.mime.startsWith("image/")) return `data:${body.mime};base64,${body.base64}`;
  if (body.kind === "text" && /\.svg$/i.test(path) && body.text.includes("<svg"))
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(body.text)}`;
  return null;
}

/**
 * `src` drawn into a square of ICON_PX, as a PNG address. A drawing (SVG)
 * stays as it is: it is small and sharp at any size. The picture as it is
 * where the window cannot draw.
 */
export async function shrink(src: string): Promise<string> {
  if (src.startsWith("data:image/svg+xml")) return src;
  try {
    const image = new Image();
    image.src = src;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = ICON_PX;
    const pen = canvas.getContext("2d");
    if (!pen) return src;
    const side = Math.min(image.naturalWidth, image.naturalHeight) || ICON_PX;
    const [x, y] = [(image.naturalWidth - side) / 2, (image.naturalHeight - side) / 2];
    pen.drawImage(image, x, y, side, side, 0, 0, ICON_PX, ICON_PX);
    return canvas.toDataURL("image/png");
  } catch {
    return src;
  }
}

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export class ProjectIcons {
  private chosen = $state<Record<ProjectId, IconChoice>>({});
  private searched = $state<Record<ProjectId, Found>>({});
  private readonly looking = new Set<ProjectId>();
  private readonly store: Storage | null;
  private readonly now: () => number;
  private readonly fit: (src: string) => Promise<string>;

  constructor(opts: { store?: Storage | null; now?: () => number; fit?: (src: string) => Promise<string> } = {}) {
    this.store = opts.store === undefined ? storage() : opts.store;
    this.now = opts.now ?? Date.now;
    this.fit = opts.fit ?? shrink;
    try {
      const value = JSON.parse(this.store?.getItem(KEY) ?? "{}") as { chosen?: unknown; searched?: unknown } | null;
      if (value?.chosen && typeof value.chosen === "object")
        this.chosen = value.chosen as Record<ProjectId, IconChoice>;
      if (value?.searched && typeof value.searched === "object")
        this.searched = value.searched as Record<ProjectId, Found>;
    } catch {
      // Nothing kept: each project is searched again.
    }
  }

  /** What `id`'s mark draws: the person's choice, else the project's own icon, else its letters (null). */
  drawn(id: ProjectId): Drawn {
    const c = this.chosen[id];
    if (c?.kind === "image") return { src: c.src };
    if (c?.kind === "symbol") return { symbol: c.symbol };
    if (c?.kind === "emoji") return { emoji: c.text };
    if (c?.kind === "letters") return null;
    const src = this.searched[id]?.src;
    return src ? { src } : null;
  }

  /** The person's choice for `id`; undefined while the project's own icon (or letters) is drawn. */
  choice(id: ProjectId): IconChoice | undefined {
    return this.chosen[id];
  }

  /** The project's own icon, as the last search found it. */
  found(id: ProjectId): string | null {
    return this.searched[id]?.src ?? null;
  }

  /** Keeps the person's choice for `id`; null goes back to the project's own icon. */
  choose(id: ProjectId, choice: IconChoice | null): void {
    const { [id]: _, ...rest } = this.chosen;
    this.chosen = choice ? { ...rest, [id]: choice } : rest;
    this.save();
  }

  /** Searches `id`'s repository for its icon, unless a search answered today. */
  async look(transport: Transport, id: ProjectId): Promise<void> {
    const last = this.searched[id];
    if ((last && this.now() - last.at < FRESH_MS) || this.looking.has(id)) return;
    this.looking.add(id);
    try {
      const list: Lister = async (path) => {
        try {
          const dir = (await transport.call({ method: "fs.list_dir", params: { project: id, path } })).data;
          return dir.entries
            .filter((e) => e.kind !== "dir" || /\.(xcodeproj|appiconset)$/.test(e.name))
            .map((e) => e.name);
        } catch {
          return null;
        }
      };
      const read: Reader = async (path) => {
        try {
          const file = (await transport.call({ method: "fs.read_file", params: { project: id, path } })).data;
          const src = pictureOf(path, file.body);
          return src ? await this.fit(src) : null;
        } catch {
          return null;
        }
      };
      const hit = await findIcon(list, read);
      this.searched = { ...this.searched, [id]: { ...hit, at: this.now() } };
      this.save();
    } finally {
      this.looking.delete(id);
    }
  }

  private save(): void {
    try {
      this.store?.setItem(KEY, JSON.stringify({ chosen: this.chosen, searched: this.searched }));
    } catch {
      // A full or blocked storage only costs a search after a reload.
    }
  }
}

let shared: ProjectIcons | null = null;

/** The window's project icons. */
export function projectIcons(): ProjectIcons {
  shared ??= new ProjectIcons();
  return shared;
}
