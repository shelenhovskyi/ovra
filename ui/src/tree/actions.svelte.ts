// What the person does to files in the tree: new file or folder, rename,
// duplicate, trash, move, cut / copy / paste, copy path, reveal. Holds the
// inline name edit and Ovra's own file clipboard; every
// change goes to the core (`fs.*`), and the tree reloads the folders it
// touched instead of waiting for the watcher.

import { absolutePath } from "../editor/context-menu";
import { filesOut } from "../lib/files-out.svelte";
import type { EntryKind, ProjectId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import type { FileHost } from "../menu/file-items";
import { draftPath, joinPath, parentOf, type TreeModel } from "./model";
import { baseName, copyName, moveTarget, nameProblem } from "./ops";
import { topLevel } from "./selection";

const NOTICE_MS = 5000;
/** How many of the person's own file operations Mod+Z can take back. */
const UNDO_DEPTH = 20;

/** Files cut or copied in the tree, waiting for Paste; kept inside Ovra. */
export type Clip = { cut: boolean; paths: string[] };

type Pair = { from: string; to: string };

/** A file operation the person made in this session, as undo and redo need it. */
type Done =
  | { kind: "create"; path: string; entry: EntryKind }
  | { kind: "copy"; pairs: Pair[] }
  | { kind: "move"; pairs: Pair[] }
  /** A barrier: Ovra cannot take a trash back, so undo stops here instead of reaching past it. */
  | { kind: "trash"; paths: string[] };
/** What undo and redo can take back or do again. */
type Step = Exclude<Done, { kind: "trash" }>;

export type Edit = { kind: "new"; dir: string; entry: EntryKind } | { kind: "rename"; path: string; entry: EntryKind };

export type ActionsHost = {
  transport: Transport;
  project: ProjectId;
  model: TreeModel;
  /** The project folder on disk, for Copy Path. */
  root: () => string;
  selected: () => string | null;
  /** Selects a row and puts focus back on the tree. */
  select: (path: string | null) => void;
  /** Opens a file the person just made, in the editor. */
  open: (path: string) => void;
  moved?: (from: string, to: string) => void;
  trashed?: (paths: string[]) => void;
  copy?: (text: string) => Promise<void>;
};

export class FileActions {
  edit = $state<Edit | null>(null);
  /** Why the typed name cannot be used, shown under the input. */
  problem = $state<string | null>(null);
  clip = $state<Clip | null>(null);
  /** A failed action, shown briefly. */
  notice = $state<string | null>(null);
  /** A brief note that is no failure, such as where trashed files went. */
  info = $state<string | null>(null);
  private future: Done[] = [];
  private history: Done[] = [];
  private before: string | null = null;
  private busy = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private infoTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly host: ActionsHost) {}

  /** What the shared file menu items (`menu/file-items.ts`) act on; their failures show as this tree's notice. */
  get files(): FileHost {
    return {
      transport: this.host.transport,
      project: this.host.project,
      fail: (message) => this.fail(new Error(message)),
    };
  }

  /** Copies `text`, through the host's clipboard when it has one. */
  copyText(text: string): Promise<void> {
    return (this.host.copy ?? ((t: string) => navigator.clipboard.writeText(t)))(text);
  }

  /** Stages the changes of `paths` (`git.stage`); the git panel follows by itself. */
  async stage(paths: string[]): Promise<void> {
    try {
      await this.host.transport.call({ method: "git.stage", params: { project: this.host.project, paths } });
    } catch (err) {
      this.fail(err);
    }
  }

  /** Starts naming a new file or folder in `dir`. */
  async startNew(dir: string, entry: EntryKind): Promise<void> {
    this.dismiss();
    this.cancel(false);
    this.before = this.host.selected();
    if (dir !== "") await this.host.model.expand(dir);
    this.edit = { kind: "new", dir, entry };
    this.host.model.setDraft({ dir, kind: entry });
    this.host.select(draftPath(dir));
  }

  startRename(path: string): void {
    this.dismiss();
    this.cancel(false);
    const name = baseName(path);
    const entry = this.host.model.entries(parentOf(path))?.find((e) => e.name === name);
    if (!entry) return;
    this.before = path;
    this.edit = { kind: "rename", path, entry: entry.kind };
    this.host.select(path);
  }

  /** Checks a typed name; returns (and shows) the problem, or null. */
  check(name: string): string | null {
    const edit = this.edit;
    if (!edit) return null;
    const dir = edit.kind === "new" ? edit.dir : parentOf(edit.path);
    const siblings = this.host.model.entries(dir) ?? [];
    this.problem =
      edit.kind === "new"
        ? nameProblem(name, siblings, { nested: true })
        : nameProblem(name, siblings, { nested: false, current: baseName(edit.path) });
    return this.problem;
  }

  /** Enter (or leaving the input with `blur`) commits; a name that cannot be used cancels on blur. */
  async commit(name: string, blur = false): Promise<void> {
    const edit = this.edit;
    if (!edit || this.busy) return;
    if (edit.kind === "rename" && name === baseName(edit.path)) return this.cancel();
    if (this.check(name)) {
      if (blur) this.cancel();
      return;
    }
    this.busy = true;
    try {
      if (edit.kind === "new") await this.create(edit.dir, name, edit.entry);
      else await this.rename(edit.path, name);
    } catch (err) {
      this.cancel();
      this.fail(err);
    } finally {
      this.busy = false;
    }
  }

  /** Ends the name edit without a change. */
  cancel(refocus = true): void {
    if (!this.edit) return;
    const wasNew = this.edit.kind === "new";
    this.end();
    if (refocus || wasNew) this.host.select(this.before);
  }

  private end(): void {
    if (this.edit?.kind === "new") this.host.model.setDraft(null);
    this.edit = null;
    this.problem = null;
  }

  private async create(dir: string, name: string, entry: EntryKind): Promise<void> {
    const path = joinPath(dir, name);
    const { transport, project, model } = this.host;
    await transport.call({ method: "fs.create", params: { project, path, dir: entry === "dir" } });
    this.record({ kind: "create", path, entry });
    this.end();
    await model.reload(dir);
    await model.reveal(path);
    this.host.select(path);
    if (entry !== "dir") this.host.open(path);
  }

  private async rename(from: string, name: string): Promise<void> {
    const to = joinPath(parentOf(from), name);
    const { transport, project, model } = this.host;
    await transport.call({ method: "fs.rename", params: { project, from, to } });
    this.record({ kind: "move", pairs: [{ from, to }] });
    model.moved(from, to);
    this.end();
    await model.reload(parentOf(from));
    this.host.select(to);
    this.host.moved?.(from, to);
  }

  /** Copies `path` next to itself as `name copy.ext`, then starts renaming the copy. */
  async duplicate(path: string): Promise<void> {
    const { transport, project, model } = this.host;
    const dir = parentOf(path);
    const siblings = model.entries(dir) ?? [];
    const entry = siblings.find((e) => e.name === baseName(path));
    if (!entry) return;
    this.dismiss();
    const to = joinPath(
      dir,
      copyName(
        entry.name,
        entry.kind === "dir",
        siblings.map((e) => e.name),
      ),
    );
    try {
      await transport.call({ method: "fs.copy", params: { project, from: path, to } });
      this.record({ kind: "copy", pairs: [{ from: path, to }] });
      await model.reload(dir);
      this.startRename(to);
    } catch (err) {
      this.fail(err);
    }
  }

  /**
   * Moves `paths` to the trash at once, without a question: the person can
   * restore them from there. Open tabs with unsaved text stay and say so.
   * A folder takes what is selected in it along.
   */
  async trash(paths: string[]): Promise<void> {
    this.dismiss();
    this.cancel(false);
    const top = topLevel(paths);
    if (top.length === 0) return;
    const { transport, project, model } = this.host;
    try {
      await transport.call({ method: "fs.trash", params: { project, paths: top } });
      this.record({ kind: "trash", paths: top });
      model.removed(top);
      for (const dir of new Set(top.map(parentOf))) await model.reload(dir);
      this.host.trashed?.(top);
      // Ovra cannot take a trash back yet; say what went and where.
      const what = top.length === 1 ? `“${baseName(top[0] as string)}”` : `${top.length} items`;
      this.tell(`Moved ${what} to the Trash, where you can restore ${top.length === 1 ? "it" : "them"}.`);
    } catch (err) {
      this.fail(err);
    }
    this.host.select(this.host.selected());
  }

  /** Moves `paths` into the folder `dir` (`""` is the project folder); one already there stays. */
  async move(paths: string[], dir: string): Promise<Pair[]> {
    const moves = topLevel(paths).flatMap((from) => {
      const to = moveTarget(from, dir);
      return to === null ? [] : [{ from, to }];
    });
    if (moves.length === 0) return [];
    this.dismiss();
    const { transport, project, model } = this.host;
    const done: Pair[] = [];
    try {
      for (const { from, to } of moves) {
        await transport.call({ method: "fs.rename", params: { project, from, to } });
        model.moved(from, to);
        this.host.moved?.(from, to);
        done.push({ from, to });
      }
    } catch (err) {
      this.fail(err);
    }
    if (done.length === 0) return done;
    this.record({ kind: "move", pairs: done });
    for (const d of new Set([...moves.map((m) => parentOf(m.from)), dir])) await model.reload(d);
    await this.show(done.at(-1)?.to as string);
    return done;
  }

  private async show(path: string): Promise<void> {
    await this.host.model.reveal(path);
    this.host.select(path);
  }

  /** Marks `paths` to move on the next Paste; the tree dims them until then. */
  cut(paths: string[]): void {
    this.clip = { cut: true, paths: topLevel(paths) };
  }

  /**
   * Marks `paths` to copy on Paste, and puts the files themselves on the
   * system clipboard where the app can, so Finder or a chat pastes them;
   * elsewhere their full paths, as text.
   */
  async copy(paths: string[]): Promise<void> {
    this.clip = { cut: false, paths: topLevel(paths) };
    const out = this.host.transport.filesOut;
    if (!out) return this.copyPaths(this.clip.paths, false);
    try {
      await filesOut.copy(this.host.transport, this.host.project, this.clip.paths);
    } catch {
      this.fail(new Error("Could not copy"));
    }
  }

  /** Forgets a cut (Escape); returns whether there was one. */
  dropCut(): boolean {
    if (!this.clip?.cut) return false;
    this.clip = null;
    return true;
  }

  /** Pastes into the folder `dir`: a cut moves there (once), a copy copies, renaming on a clash. */
  async paste(dir: string): Promise<Pair[]> {
    const clip = this.clip;
    if (!clip) return [];
    this.dismiss();
    if (!clip.cut) return this.copyInto(clip.paths, dir);
    const done = await this.move(clip.paths, dir);
    if (done.length > 0) this.clip = null;
    return done;
  }

  private async copyInto(paths: string[], dir: string): Promise<Pair[]> {
    const { transport, project, model } = this.host;
    const done: Pair[] = [];
    try {
      if (dir !== "") await model.expand(dir);
      const siblings = model.entries(dir) ?? [];
      const taken = siblings.map((e) => e.name);
      for (const from of paths) {
        if (dir === from || dir.startsWith(`${from}/`)) throw new Error("Cannot paste a folder into itself");
        const name = baseName(from);
        const isDir = this.kindOf(from) === "dir";
        const free = taken.some((t) => t.toLowerCase() === name.toLowerCase()) ? copyName(name, isDir, taken) : name;
        const to = joinPath(dir, free);
        await transport.call({ method: "fs.copy", params: { project, from, to } });
        taken.push(free);
        done.push({ from, to });
      }
    } catch (err) {
      this.fail(err);
    }
    if (done.length === 0) return done;
    this.record({ kind: "copy", pairs: done });
    await model.reload(dir);
    await this.show(done.at(-1)?.to as string);
    return done;
  }

  private kindOf(path: string): EntryKind | undefined {
    return this.host.model.entries(parentOf(path))?.find((e) => e.name === baseName(path))?.kind;
  }

  /** Copies the paths, one per line. */
  async copyPaths(paths: string[], relative: boolean): Promise<void> {
    const text = paths.map((path) => (relative ? path : absolutePath(this.host.root(), path))).join("\n");
    const copy = this.host.copy ?? ((t: string) => navigator.clipboard.writeText(t));
    try {
      await copy(text);
    } catch {
      this.fail(new Error("Could not copy"));
    }
  }

  async reveal(path: string): Promise<void> {
    const { transport, project } = this.host;
    try {
      await transport.call({ method: "open.reveal", params: { project, path } });
    } catch (err) {
      this.fail(err);
    }
  }

  /** Takes back the last file operation: made files go to the trash, moved ones move back. */
  async undo(): Promise<void> {
    await this.step(this.history, this.future, "undo");
  }

  async redo(): Promise<void> {
    await this.step(this.future, this.history, "redo");
  }

  private record(op: Done): void {
    this.history.push(op);
    if (this.history.length > UNDO_DEPTH) this.history.shift();
    this.future = [];
  }

  private async step(from: Done[], to: Done[], verb: "undo" | "redo"): Promise<void> {
    this.dismiss();
    const op = from.at(-1);
    if (!op) return this.tell(`Nothing to ${verb}`);
    // Redo never meets a trash: it is no step undo can take.
    if (op.kind === "trash") return this.tell("Can't undo Move to Trash. Restore it from the Trash.");
    from.pop();
    // A failed step is dropped: what it would change has changed since.
    try {
      await (verb === "undo" ? this.revert(op) : this.reapply(op));
      to.push(op);
      this.tell(`${verb === "undo" ? "Undid" : "Redid"} ${describeOp(op)}`);
    } catch (err) {
      this.fail(err, `Could not ${verb}: `);
    }
  }

  private async revert(op: Step): Promise<void> {
    if (op.kind === "move") return this.renameAll(op.pairs.map(({ from, to }) => ({ from: to, to: from })).reverse());
    const paths = op.kind === "create" ? [op.path] : op.pairs.map((p) => p.to);
    const { transport, project, model } = this.host;
    await transport.call({ method: "fs.trash", params: { project, paths } });
    model.removed(paths);
    for (const dir of new Set(paths.map(parentOf))) await model.reload(dir);
    this.host.trashed?.(paths);
  }

  private async reapply(op: Step): Promise<void> {
    const { transport, project, model } = this.host;
    if (op.kind === "move") return this.renameAll(op.pairs);
    if (op.kind === "create") {
      await transport.call({ method: "fs.create", params: { project, path: op.path, dir: op.entry === "dir" } });
      await model.reload(parentOf(op.path));
      return this.show(op.path);
    }
    for (const { from, to } of op.pairs) await transport.call({ method: "fs.copy", params: { project, from, to } });
    for (const dir of new Set(op.pairs.map((p) => parentOf(p.to)))) await model.reload(dir);
    await this.show(op.pairs.at(-1)?.to as string);
  }

  /** Renames each pair in turn, keeping open folders and tabs with them; the core refuses a taken path. */
  private async renameAll(pairs: Pair[]): Promise<void> {
    const { transport, project, model } = this.host;
    try {
      for (const { from, to } of pairs) {
        await transport.call({ method: "fs.rename", params: { project, from, to } });
        model.moved(from, to);
        this.host.moved?.(from, to);
      }
    } finally {
      for (const dir of new Set(pairs.flatMap((p) => [parentOf(p.from), parentOf(p.to)]))) await model.reload(dir);
    }
    await this.show(pairs.at(-1)?.to as string);
  }

  /** The next action clears what the last one said. */
  private dismiss(): void {
    clearTimeout(this.timer);
    clearTimeout(this.infoTimer);
    this.notice = null;
    this.info = null;
  }

  /** Shows a brief note that is no failure. */
  tell(text: string): void {
    this.info = text;
    clearTimeout(this.infoTimer);
    this.infoTimer = setTimeout(() => (this.info = null), NOTICE_MS);
  }

  /** Shows a failure for a while. */
  fail(err: unknown, prefix = ""): void {
    const message = err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err);
    this.notice = prefix + message;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => (this.notice = null), NOTICE_MS);
  }
}

/** What an undo or redo step did, for its notice: "rename of a.ts", "move of 3 items". */
function describeOp(op: Step): string {
  if (op.kind === "create") return `new ${op.entry === "dir" ? "folder" : "file"} ${baseName(op.path)}`;
  const [first] = op.pairs;
  const what = op.pairs.length === 1 && first ? baseName(first.from) : `${op.pairs.length} items`;
  if (op.kind === "copy") return `copy of ${what}`;
  const rename = op.pairs.length === 1 && first && parentOf(first.from) === parentOf(first.to);
  return `${rename ? "rename" : "move"} of ${what}`;
}
