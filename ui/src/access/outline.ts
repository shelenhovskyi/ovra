// "What it did without asking", read at a glance (owner's pick C, 2026-12-07):
// the steps its level would not have taken alone (Full access, Bypass) in a
// warm box on top, and everything else folded into one line that counts it.
// Paths read from the project or the task's copy; a folder outside is said in
// words. Repeats in one folder are one line. The agent looking up its own
// tools (ToolSearch) never reaches outside and is left out: the activity log
// and its export still hold every entry.

import type { DidAlone } from "./did-alone";

/** Tools whose input is a file's path. */
const FILE_TOOLS = new Set(["Read", "Write", "Edit", "MultiEdit", "NotebookEdit"]);
/** Calls that change nothing and reach nothing: the agent finding its own tools. */
const NOISE = new Set(["ToolSearch"]);
const IMAGE = /\.(png|jpe?g|gif|webp|heic|bmp|tiff?)$/i;

/** Where a file is, for people: inside one of `roots` as a relative path, else its folder in words. */
export type Place = { where: string | null; path: string; inside: boolean };

/** `roots`: the project's folder and the task's copies. */
export function placeOf(path: string, roots: readonly string[]): Place {
  // `a/../b` may lead out of a root: such a path is never read as inside.
  const climbs = /(^|\/)\.\.(\/|$)/.test(path);
  // A task's copy inside the project (`.ovra-copies/<copy>/`), when its path is not known here.
  const copy = /\/\.ovra-copies\/[^/]+\//.exec(path);
  // Inside only when the copy is in one of `roots`; elsewhere it is another project's.
  if (copy)
    return {
      where: null,
      path: path.slice(copy.index + copy[0].length),
      inside:
        !climbs &&
        roots.some((r) =>
          [path.slice(0, copy.index), path.slice(0, copy.index + copy[0].length - 1)].includes(r.replace(/\/+$/, "")),
        ),
    };
  for (const root of roots) {
    const base = root.replace(/\/+$/, "");
    if (base && !climbs && path.startsWith(`${base}/`))
      return { where: null, path: path.slice(base.length + 1), inside: true };
  }
  const temp = /^(?:\/private)?\/tmp\/|^(?:\/private)?\/var\/folders\/[^/]+\/[^/]+\/T\//.exec(path);
  if (temp) return { where: "temporary folder", path: path.slice(temp[0].length), inside: false };
  const home = /^(?:\/Users|\/home)\/[^/]+\//.exec(path);
  if (home) return { where: "home folder", path: `~/${path.slice(home[0].length)}`, inside: false };
  return { where: null, path, inside: false };
}

/** One line: a step, or several of one kind in one folder ("Read 12 images"). */
export type Line = {
  key: number;
  verb: string;
  /** What it was about: a command, a path, a folder; null for a bare count. */
  what: string | null;
  /** The folder outside the project, in words: then `what` is the file's name only, or nothing. */
  where: string | null;
  /** The whole path or command, shown when the line is opened. */
  whole: string | null;
  session: string | null;
  at: string;
  full: string;
  /** The steps the line stands for, newest first: one press shows each. */
  steps: DidAlone[];
};

function folderOf(path: string): string {
  const cut = path.lastIndexOf("/");
  return cut < 0 ? "" : path.slice(0, cut);
}

function count(n: number, one: string, many: string): string {
  return n === 1 ? `1 ${one}` : `${n} ${many}`;
}

/** Steps of one agent, one verb and one folder, next to each other, as one line. */
function lines(rows: readonly DidAlone[], roots: readonly string[]): Line[] {
  const out: Line[] = [];
  let run: { folder: string; place: Place; rows: DidAlone[] } | null = null;
  const flush = (): void => {
    if (!run) return;
    const head = run.rows[0] as DidAlone;
    const paths = new Set(run.rows.map((r) => r.input));
    const one = paths.size === 1;
    const images = [...paths].every((p) => p !== null && IMAGE.test(p));
    const many = images ? count(paths.size, "image", "images") : count(paths.size, "file", "files");
    const folder = run.folder === "" ? null : run.folder;
    const outside = run.place.where !== null;
    const name = run.place.path.slice(run.place.path.lastIndexOf("/") + 1);
    out.push({
      key: head.seq,
      verb: one ? head.verb : `${head.verb} ${many}`,
      // Outside the project the folder's words come first, so a cut line still says where.
      what: one ? (outside ? name : run.place.path) : outside || !folder ? null : `${folder}/`,
      where: run.place.where,
      whole: one ? head.input : folder,
      session: head.session,
      at: head.at,
      full: head.full,
      steps: run.rows,
    });
    run = null;
  };
  for (const row of rows) {
    if (!FILE_TOOLS.has(row.tool) || !row.input) {
      flush();
      out.push({
        key: row.seq,
        verb: row.verb,
        what: row.input,
        where: null,
        whole: row.input,
        session: row.session,
        at: row.at,
        full: row.full,
        steps: [row],
      });
      continue;
    }
    const place = placeOf(row.input, roots);
    const folder = folderOf(place.path);
    const head = run?.rows[0];
    if (run && head && head.verb === row.verb && head.session === row.session && run.folder === folder)
      run.rows.push(row);
    else {
      flush();
      run = { folder, place, rows: [row] };
    }
  }
  flush();
  return out;
}

/** The folded line's words: what the other steps did, by kind ("wrote 6 files, read 1, ran 3 commands"). */
function tally(rows: readonly DidAlone[]): string {
  const files = (...verbs: string[]): number =>
    new Set(rows.filter((r) => verbs.includes(r.verb) && FILE_TOOLS.has(r.tool) && r.input).map((r) => r.input)).size;
  const parts = [
    ["wrote", files("Wrote", "Edited")],
    ["read", files("Read")],
  ]
    .filter(([, n]) => (n as number) > 0)
    .map(([verb, n], i) => (i === 0 ? `${verb} ${count(n as number, "file", "files")}` : `${verb} ${n}`));
  const ran = rows.filter((r) => r.verb === "Ran").length;
  if (ran > 0) parts.push(`ran ${count(ran, "command", "commands")}`);
  const other = rows.filter((r) => !FILE_TOOLS.has(r.tool) && r.verb !== "Ran").length;
  if (other > 0) parts.push(count(other, "other step", "other steps"));
  return parts.join(", ");
}

export type Outline = {
  /** The steps its level would not have taken alone, by reason ("Allowed by Full access"). */
  look: { why: string; lines: Line[] }[];
  /** Everything else, as one folded line, and its lines when opened. */
  rest: { words: string; lines: Line[] } | null;
  /** Steps shown, ToolSearch left out. */
  steps: number;
};

/** Reasons that mean "its level would have asked": the warm box. */
const LOOK = new Set(["Allowed by Full access", "Allowed by Bypass"]);

export function outline(rows: readonly DidAlone[], roots: readonly string[]): Outline {
  const kept = rows.filter((r) => !NOISE.has(r.tool));
  const look: Outline["look"] = [];
  for (const why of LOOK) {
    const mine = kept.filter((r) => r.why === why);
    if (mine.length > 0) look.push({ why, lines: lines(mine, roots) });
  }
  const others = kept.filter((r) => !LOOK.has(r.why));
  const inside = others.every((r) => !FILE_TOOLS.has(r.tool) || !r.input || placeOf(r.input, roots).inside);
  const words = tally(others);
  return {
    look,
    rest:
      others.length === 0
        ? null
        : {
            words:
              inside && look.length > 0 ? `In the project: ${words}` : words.charAt(0).toUpperCase() + words.slice(1),
            lines: lines(others, roots),
          },
    steps: kept.length,
  };
}
