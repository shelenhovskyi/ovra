// One task's review in the task sheet (docs/specs/redesign-board.md, R1):
// the task's review items, one per repository, as one list of files to walk.
// The list goes repository, then group, then file: files that can run code
// or change agent rules first, then the ones worth a careful look, then the
// rest, files others changed apart, and generated files folded at the end.
// Pure: read marks and the place last seen are in `read.svelte.ts`.

import { othersOf, PROTECTED_MARKER } from "../inbox/describe";
import { byRisk, riskReason } from "../inbox/risk";
import type { FileChange, ProjectId, ReviewItem, SessionId } from "../lib/protocol";

/** One file in the list: the file, the item it belongs to and its name cut into two lines. */
export type ReviewFile = {
  /** Unique in a task: repository and path. */
  key: string;
  item: ReviewItem;
  file: FileChange;
  /** The last part of the path, shown first. */
  name: string;
  /** The folder it is in, "" at the top. */
  folder: string;
};

type GroupKind = "protected" | "risky" | "changes" | "outside" | "generated";

type FileGroup = {
  kind: GroupKind;
  /** The group's heading; null when it is the only group of its repository. */
  label: string | null;
  files: ReviewFile[];
  /** Shown as one row until opened: generated files, and others' files beside the agent's. */
  folded: boolean;
};

type RepoSection = {
  item: ReviewItem;
  project: ProjectId;
  /** The repository's name; null for a task in one repository (no heading then). */
  name: string | null;
  groups: FileGroup[];
  /** Files in the section, folded ones included. */
  count: number;
};

export type TaskReview = {
  /** The task's items, the main repository first. */
  items: ReviewItem[];
  repos: RepoSection[];
  /** Every file in list order, folded ones included: Next and Previous walk this. */
  files: ReviewFile[];
};

const HEADINGS: Record<GroupKind, string> = {
  protected: PROTECTED_MARKER,
  risky: "Worth a careful look",
  changes: "Other changes",
  outside: "",
  generated: "Generated files",
};

/**
 * Files a program wrote, not a person: snapshots, minified and bundled
 * output, generated code. Lock files are not among them: they decide what
 * gets installed, so they stay with the files worth a careful look.
 */
const GENERATED =
  /(^|\/)(dist|build|out|target|coverage|__generated__|__snapshots__)\/|\.(min\.(js|css)|snap|map)$|\.(generated|gen|pb)\.[a-z]+$|_pb2\.py$/i;

/** Data and pictures a script made are its results, not build output, even under `out/` or `build/`. */
const RESULTS = /\.(csv|tsv|parquet|xlsx|png|jpe?g|gif|webp|pdf)$/i;

/** Whether `file` was written by a program; a protected file, or a result like a table or a plot, never counts as one. */
export function isGenerated(file: FileChange): boolean {
  return !file.protected && GENERATED.test(file.path) && !RESULTS.test(file.path);
}

/**
 * The review items of `session`, one per repository: the newest of each
 * (the core lists newest first), in the task's order of repositories.
 */
export function taskItems(session: SessionId, items: readonly ReviewItem[]): ReviewItem[] {
  const newest = new Map<ProjectId, ReviewItem>();
  for (const item of items) if (item.session === session && !newest.has(item.project)) newest.set(item.project, item);
  const found = [...newest.values()];
  const order = found.find((i) => (i.task_repos?.length ?? 0) > 1)?.task_repos ?? [];
  const at = (p: ProjectId) => {
    const i = order.indexOf(p);
    return i < 0 ? order.length : i;
  };
  return found.sort((a, b) => at(a.project) - at(b.project));
}

export function fileKey(project: ProjectId, path: string): string {
  return `${project}\n${path}`;
}

function entry(item: ReviewItem, file: FileChange): ReviewFile {
  const slash = file.path.lastIndexOf("/");
  return {
    key: fileKey(item.project, file.path),
    item,
    file,
    name: file.path.slice(slash + 1),
    folder: slash < 0 ? "" : file.path.slice(0, slash),
  };
}

function kindOf(file: FileChange, outside: ReadonlySet<string>): GroupKind {
  if (file.protected) return "protected";
  if (outside.has(file.path)) return "outside";
  if (isGenerated(file)) return "generated";
  if (riskReason(file) !== null) return "risky";
  return "changes";
}

const ORDER: GroupKind[] = ["protected", "risky", "changes", "outside", "generated"];

function outsideLabel(count: number): string {
  return `${count === 1 ? "1 more file" : `${count} more files`} changed outside the agent's tools`;
}

function section(item: ReviewItem, name: string | null): RepoSection {
  const outside = new Set(othersOf(item).map((f) => f.path));
  const byKind = new Map<GroupKind, ReviewFile[]>();
  for (const file of byRisk(item.files)) {
    const kind = kindOf(file, outside);
    byKind.set(kind, [...(byKind.get(kind) ?? []), entry(item, file)]);
  }
  const kinds = ORDER.filter((k) => byKind.has(k));
  const groups = kinds.map((kind): FileGroup => {
    const files = byKind.get(kind) ?? [];
    const alone = kinds.length === 1;
    const label = kind === "outside" ? outsideLabel(files.length) : alone ? null : HEADINGS[kind];
    // Others' files fold only beside the agent's: alone, they are what there is to see.
    return { kind, label, files, folded: !alone && (kind === "generated" || kind === "outside") };
  });
  return { item, project: item.project, name, groups, count: item.files.length };
}

/** The list of `items` (one task's, from `taskItems`, or a split task's parts); `name` heads each item's section. */
export function taskReview(items: readonly ReviewItem[], name: (item: ReviewItem) => string): TaskReview {
  const many = items.length > 1;
  const repos = items.map((item) => section(item, many ? name(item) : null));
  return {
    items: [...items],
    repos,
    files: repos.flatMap((r) => r.groups.flatMap((g) => g.files)),
  };
}

/** The file after (`by` 1) or before (-1) `key` in the list; null at either end or when `key` is gone. */
export function stepFrom(review: TaskReview, key: string | null, by: 1 | -1): ReviewFile | null {
  const files = review.files;
  if (key === null) return (by === 1 ? files[0] : files.at(-1)) ?? null;
  const at = files.findIndex((f) => f.key === key);
  if (at < 0) return files[0] ?? null;
  return files[at + by] ?? null;
}

/**
 * A file that only moved: renamed with nothing inside changed and the same
 * ending, so a test turned off by renaming it (`a.test.ts` to `a.test.ts.bak`)
 * still waits to be read. It has nothing to read, so it counts as read by itself.
 */
export function onlyMoved(file: FileChange): boolean {
  return (
    file.kind === "renamed" &&
    file.additions === 0 &&
    file.deletions === 0 &&
    file.from !== null &&
    ending(file.from) === ending(file.path)
  );
}

/** A path's file name from its first dot on: `.test.ts` for `src/a.test.ts`. */
function ending(path: string): string {
  const name = path.split("/").pop() ?? path;
  const dot = name.indexOf(".", 1);
  return dot < 0 ? "" : name.slice(dot);
}

/** "4 of 30 read"; null for a review without files. */
export function readLine(review: TaskReview, read: ReadonlySet<string>): string | null {
  const total = review.files.length;
  if (total === 0) return null;
  const done = review.files.filter((f) => read.has(f.key)).length;
  return `${done} of ${total} read`;
}

/** "+41 −6", or "+41" when nothing was removed. */
export function sizeLine(file: FileChange): string {
  return file.deletions > 0 ? `+${file.additions} −${file.deletions}` : `+${file.additions}`;
}
