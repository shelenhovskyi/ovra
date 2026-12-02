// A changed image or table, drawn from the task's copy before Keep
// (`review.file`): a diff of a picture says only "Binary files differ", and
// a new table is a wall of "+" lines.

import type { ChangeKind } from "../lib/protocol";

export type Shape = "image" | "table";

const IMAGES = new Set(["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico", "svg"]);

function extension(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

/**
 * How a changed file is drawn instead of its diff: an image as it is now,
 * a new table as a table. A changed table keeps its diff (what changed is
 * the point there); a deleted file has nothing to draw.
 */
export function shapeOf(path: string, kind: ChangeKind): Shape | null {
  if (kind === "deleted") return null;
  const ext = extension(path);
  // An SVG is text too: a changed one keeps its diff, whose parts can be discarded.
  if (IMAGES.has(ext) && (ext !== "svg" || kind === "added")) return "image";
  if ((ext === "csv" || ext === "tsv") && kind === "added") return "table";
  return null;
}

/** At most this many rows are drawn; the rest are counted. */
export const MAX_ROWS = 200;
/** At most this many columns are drawn. */
const MAX_COLUMNS = 40;

export type Table = { head: string[]; rows: string[][]; more: number };

/**
 * The rows of a CSV (comma) or TSV (tab) text, the first as the heading:
 * quoted fields may hold the separator, quotes ("") and line breaks.
 */
export function parseTable(text: string, path: string): Table {
  const separator = extension(path) === "tsv" ? "\t" : ",";
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let quoted = false;
  let total = 0;
  const endRow = () => {
    row.push(field);
    field = "";
    total += 1;
    if (rows.length <= MAX_ROWS) rows.push(row.slice(0, MAX_COLUMNS));
    row = [];
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        field += '"';
        i++;
      } else if (c === '"') quoted = false;
      else field += c;
    } else if (c === '"' && field === "") quoted = true;
    else if (c === separator) {
      row.push(field);
      field = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      endRow();
    } else field += c;
  }
  if (field !== "" || row.length > 0) endRow();
  const [head = [], ...body] = rows;
  return { head, rows: body, more: Math.max(0, total - 1 - body.length) };
}
