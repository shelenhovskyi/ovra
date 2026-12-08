<script lang="ts" module>
import { registerContextKeys } from "../keys/context-keys";
import { isApple } from "../keys/shortcut";
import { renameKeys, trashKeys } from "./ops";

// This panel's own keys, for Settings > Keyboard; the panel handles them itself.
registerContextKeys(
  [
    { keys: isApple() ? "Mod+Down" : "Enter", title: "Open the file, or keep its tab when it is shown" },
    { keys: renameKeys(), title: "Rename" },
    { keys: "Mod+D", title: "Duplicate" },
    { keys: trashKeys(), title: "Move to the trash" },
    { keys: "Shift+Up/Down", title: "Select a range of rows (Mod+click adds one)" },
    { keys: "Shift+Home/End/PageUp/PageDown", title: "Select up to the first or last row, or by a page" },
    { keys: "Mod+A", title: "Select every shown row" },
    { keys: "Mod+X", title: "Cut" },
    { keys: "Mod+C", title: "Copy the files (in the app, for other apps too)" },
    { keys: "Alt+Mod+C", title: "Copy path" },
    { keys: "Alt+Shift+Mod+C", title: "Copy relative path" },
    { keys: "Mod+V", title: "Paste into the folder" },
    { keys: "Escape", title: "Clear the selection and the cut" },
    { keys: "Mod+Z", title: "Undo the last file operation" },
    { keys: "Mod+Shift+Z", title: "Redo the file operation" },
    { keys: "Shift+F10", title: "Open the row's menu (also the Menu key)" },
  ].map((key) => ({ ...key, where: "Files" })),
);
</script>

<script lang="ts">
// Virtualized file tree: only the rows in view (plus a few) are in the DOM,
// so a project with 100k files scrolls like one with ten. Focus stays on the
// tree and `aria-activedescendant` names the active row, which is always
// rendered. Folders load lazily; fs events mark listings stale and only the
// ones on screen reload.
import { untrack } from "svelte";
import { secretLooking } from "../agents/attach";
import { listCommands, registerCommand } from "../keys/commands";
import type { GitStatus, ProjectId } from "../lib/protocol";
import { PATHS_DRAG_TYPE } from "../lib/drag";
import { filesOut } from "../lib/files-out.svelte";
import type { Transport } from "../lib/transport";
import { isMenuKey, openContextMenu } from "../menu/context-menu.svelte";
import EmptyState from "../shell/EmptyState.svelte";
import Icon from "../shell/Icon.svelte";
import type { MainMode } from "../shell/workspace.svelte";
import { FileActions } from "./actions.svelte";
import { folderFor, registerFileCommands } from "./commands";
import DropQuestion from "./DropQuestion.svelte";
import { DropImporter } from "./drop-import.svelte";
import { HoverExpander } from "./hover-expand";
import { rootMenu, rowMenu, selectionMenu } from "./menu";
import { ancestorsOf, type Filter, isGone, parentOf, type Row, TreeModel, typeaheadMatch, visibleRange } from "./model";
import NameInput from "./NameInput.svelte";
import { keyAction, moveTarget, stemRange } from "./ops";
import FileIcon from "../shell/file-icons/FileIcon.svelte";
import { ExpandedSaver, loadExpanded } from "./persist";
import { clickKind, rangeOf, toggled, topLevel } from "./selection";
import WatchLimitNotice from "./WatchLimitNotice.svelte";

let {
  transport,
  project,
  root = "",
  openPath = null,
  onopen,
  onkeep,
  onreveal,
  onmoved,
  ontrashed,
  onsearch,
}: {
  transport: Transport;
  project: ProjectId;
  /** The project folder on disk, for Copy Path. */
  root?: string;
  openPath?: string | null;
  /** Opens a file; a file the person just made opens in `"edit"`. */
  onopen: (path: string, mode?: MainMode) => void;
  /** A double click on a file: keep its tab instead of letting the next file replace it. */
  onkeep?: (path: string) => void;
  /** Before a reveal: make the tree visible (the sidebar may show another view). */
  onreveal?: () => void;
  /** A file or folder was renamed or moved by the person. */
  onmoved?: (from: string, to: string) => void;
  ontrashed?: (paths: string[]) => void;
  /** Search in the files: the button that takes the search's place beside New file (the side has no Search tab). */
  onsearch?: () => void;
} = $props();

const ROW_HEIGHT = 32;
const OVERSCAN = 8;
const TYPEAHEAD_RESET_MS = 700;
const ID = `tree-${Math.random().toString(36).slice(2, 8)}`;

const GIT_LETTER: Record<GitStatus, string> = {
  modified: "M",
  added: "A",
  deleted: "D",
  renamed: "R",
  untracked: "U",
  conflicted: "C",
};

let rows = $state.raw<Row[]>([]);
let error = $state<string | null>(null);
let rootLoading = $state(true);
let filter = $state<Filter>("all");
/** Folders the core polls instead of watching (`fs.watch_limited`). */
let unwatched = $state(0);
/** Path of the active row; survives rebuilds. */
let selected = $state<string | null>(null);
/** Rows chosen with Mod or Shift, in the order chosen; empty when only the active row is selected. */
let picked = $state.raw<string[]>([]);
/** Where a Shift range starts. */
let anchor: string | null = null;
let scrollTop = $state(0);
let height = $state(0);
let viewport: HTMLDivElement | undefined = $state();
// A tree moved to another place in the page (the side's Files tab lends the project's Code a place and gives
// it back) or hidden on the way loses its scroll position, while the rows drawn still follow the old one: the
// place came back empty. When it shows again, its scroll goes back to the rows it draws. This waits on a change of
// height: every move goes through the hidden home of the Code (code/host.svelte.ts), where the height is 0.
$effect(() => {
  if (height <= 0 || !viewport) return;
  const node = viewport;
  untrack(() => {
    if (node.scrollTop === scrollTop) return;
    node.scrollTop = scrollTop;
    scrollTop = node.scrollTop;
  });
});
let typed = { text: "", at: 0 };
/** A selected path whose row went away, and the row the selection moved to; restored if it comes back. */
let lost: { path: string; movedTo: string | null } | null = null;

// svelte-ignore state_referenced_locally
const model = new TreeModel(
  async (path) => (await transport.call({ method: "fs.list_dir", params: { project, path } })).data.entries,
  () => update(model.rows),
);
let saver: ExpandedSaver | null = null;

// svelte-ignore state_referenced_locally
const actions = new FileActions({
  transport,
  project,
  model,
  root: () => root,
  selected: () => current,
  select: selectPath,
  open: (path) => onopen(path, "edit"),
  moved: (from, to) => onmoved?.(from, to),
  trashed: (paths) => ontrashed?.(paths),
});

/** Takes new rows, keeping the selection and the rows under the user's eyes in place. */
function update(next: Row[]): void {
  const prev = rows;
  const anchorIndex = Math.floor(scrollTop / ROW_HEIGHT);
  const anchor = scrollTop > 0 ? prev[anchorIndex]?.path : undefined;
  if (lost && selected === lost.movedTo && next.some((r) => r.path === lost?.path)) {
    selected = lost.path; // a regenerated file or folder came back: select it again
    lost = null;
  } else if (selected !== null && !next.some((r) => r.path === selected)) {
    const movedTo = fallback(prev, next, selected);
    lost = { path: selected, movedTo };
    selected = movedTo;
  }
  if (picked.length > 0) {
    const present = new Set(next.map((r) => r.path));
    picked = picked.filter((p) => present.has(p));
  }
  rows = next;
  error = model.error;
  rootLoading = model.isLoading("");
  filter = model.filter;
  saver?.update(model.expandedDirs());
  if (anchor && viewport) {
    const moved = next.findIndex((r) => r.path === anchor);
    if (moved >= 0 && moved !== anchorIndex) {
      viewport.scrollTop += (moved - anchorIndex) * ROW_HEIGHT;
      scrollTop = viewport.scrollTop;
    }
  }
}

/** Where the selection goes when its row disappears: the collapsed folder hiding it, else the row now at its place. */
function fallback(prev: Row[], next: Row[], path: string): string | null {
  for (const dir of ancestorsOf(path).reverse()) {
    const row = next.find((r) => r.path === dir);
    if (row) {
      if (!row.expanded) return dir;
      break;
    }
  }
  const at = prev.findIndex((r) => r.path === path);
  if (at < 0 || next.length === 0) return null;
  return next[Math.min(at, next.length - 1)]?.path ?? null;
}

$effect(() => {
  void loadExpanded(transport, project).then((expanded) => {
    // Save only once restored, so the first rebuilds cannot overwrite the saved shape.
    void model.start(expanded).then(() => {
      started = true;
      saver = new ExpandedSaver(transport, project, expanded);
      saver.update(model.expandedDirs());
    });
  });
  viewport?.focus();
  const off = transport.onEvent((event) => {
    if (event.type === "fs.changed" && event.data.project === project) void model.invalidatePaths(event.data.paths);
    if (event.type === "fs.git_changed" && event.data.project === project) {
      void model.invalidateAll();
      if (model.filter === "week") void showWeek();
    }
    if (event.type === "fs.watch_limited" && event.data.project === project) unwatched = event.data.unwatched;
    // Events may have been dropped while this client lagged behind.
    if (event.type === "info.resync") void model.invalidateAll();
  });
  // After a reconnect nothing tells us what changed during the outage: re-read what is shown.
  let wasClosed = false;
  const offStatus = transport.onStatus?.((status) => {
    if (status === "closed") wasClosed = true;
    else if (status === "open" && wasClosed) {
      wasClosed = false;
      void model.invalidateAll();
    }
  });
  // The core does not watch ignored folders; re-list the shown ones when the window comes back.
  const onfocus = () => void model.invalidateIgnored();
  // Closing or reloading the window does not unmount the tree; save then too.
  // The save is one message sent synchronously, so it leaves before the socket closes.
  const flush = () => void saver?.flush();
  window.addEventListener("focus", onfocus);
  window.addEventListener("pagehide", flush);
  const commands = [
    registerCommand({ id: "tree.collapse_all", title: "Collapse all folders", run: collapseAll }),
    registerCommand({ id: "tree.reveal", title: "Reveal open file in the tree", run: reveal }),
    registerCommand({ id: "tree.changed_only", title: "Show changed files only (toggle)", run: toggleChanged }),
    registerCommand({ id: "tree.next_change", title: "Go to next changed file in the tree", run: () => nextChange(1) }),
    registerCommand({
      id: "tree.previous_change",
      title: "Go to previous changed file in the tree",
      run: () => nextChange(-1),
    }),
    registerFileCommands(
      actions,
      activeRow,
      () => onDisk,
      () => onreveal?.(),
      isDir,
    ),
  ];
  return () => {
    off();
    offStatus?.();
    for (const unregister of commands) unregister();
    window.removeEventListener("focus", onfocus);
    window.removeEventListener("pagehide", flush);
    flush();
  };
});

let range = $derived(visibleRange(scrollTop, height, ROW_HEIGHT, rows.length, OVERSCAN));
let current = $derived(selected ?? openPath);
let activeIndex = $derived(current === null ? -1 : rows.findIndex((r) => r.path === current));
/** The selected paths: the picked rows, or else the active one. */
let chosen = $derived(picked.length > 0 ? picked : current !== null && activeIndex >= 0 ? [current] : []);
let chosenSet = $derived(new Set(chosen));
let gonePaths = $derived(new Set(rows.filter(isGone).map((r) => r.path)));
/** The selected paths file actions work on: a deleted file is not on disk. */
let onDisk = $derived(chosen.filter((path) => !gonePaths.has(path)));
/** Rows cut and not pasted yet: they look dimmed, and so does what is in a cut folder. */
let cutPaths = $derived(actions.clip?.cut ? actions.clip.paths : []);
const isCut = (path: string) => cutPaths.some((p) => path === p || path.startsWith(`${p}/`));
/** Rendered rows: the window, plus the active row wherever it is, so `aria-activedescendant` always resolves. */
let shown = $derived.by(() => {
  const indexes = [];
  for (let i = range.start; i < range.end; i++) indexes.push(i);
  if (activeIndex >= 0 && (activeIndex < range.start || activeIndex >= range.end)) indexes.push(activeIndex);
  return indexes;
});

// Only listings with rows on screen reload after fs events, and restored folders load
// when their row comes on screen; the rest wait until scrolled to.
$effect(() => {
  void model.setView(new Set(rows.slice(range.start, range.end).map((r) => r.path)));
});

// Show the open file in the tree (after a restore, a tab switch or the palette), without taking focus.
let started = $state(false);
$effect(() => {
  const path = openPath;
  if (!started || !path) return;
  // While filtered to changed files, do not undo the filter just to show a file.
  const shown = model.filter === "all" ? model.reveal(path) : Promise.resolve();
  void shown.then(() => {
    if (openPath === path) select(rows.findIndex((r) => r.path === path));
  });
});

function rowId(index: number): string {
  return `${ID}-${index}`;
}

function describe(row: Row): string {
  const parts = [];
  if (row.git) parts.push(row.kind === "dir" ? `contains ${row.git} files` : row.git);
  if (row.commits) parts.push(`${row.commits} ${row.commits === 1 ? "commit" : "commits"} this week`);
  if (row.renamedFrom) parts.push(`from ${row.renamedFrom}`);
  if (row.ignored) parts.push("ignored");
  if (row.loading) parts.push("loading");
  if (row.failed) parts.push("could not load, collapse and expand to retry");
  return parts.join(", ");
}

/** The row's path and description; a file's git letter leads, so the dot's colour is not the only sign. */
function tooltip(row: Row): string {
  const description = describe(row);
  if (!description) return row.path;
  const letter = row.git && row.kind !== "dir" ? `${GIT_LETTER[row.git]}: ` : "";
  return `${row.path} (${letter}${description})`;
}

/** The paths being dragged inside the tree, and the folder they would drop into (`""` is the project folder). */
let dragging: string[] | null = null;
let dropDir = $state<string | null>(null);
const DRAG_TYPE = PATHS_DRAG_TYPE;
const hoverExpand = new HoverExpander((path) => void model.expand(path));
$effect(() => () => hoverExpand.cancel());

/** The folder a drop on `target` moves into: the row's folder, or the project folder below the rows. */
function dropDirAt(target: EventTarget | null): string | null {
  const el = target instanceof Element ? target.closest<HTMLElement>("[data-path]") : null;
  const path = el?.dataset.path;
  if (path?.endsWith("/")) return null; // the draft row
  const dir = !el || !path ? "" : el.hasAttribute("aria-expanded") ? path : parentOf(path);
  if (dragging === null) return null;
  // Not into one of the dragged folders, and somewhere at least one of them is not already.
  if (dragging.some((p) => dir === p || dir.startsWith(`${p}/`))) return null;
  return dragging.some((p) => moveTarget(p, dir) !== null) ? dir : null;
}

/** The rows a drag from the row at `path` carries: the selection when the row is in it, else the row. */
function dragged(path: string): string[] {
  return picked.length > 1 && chosenSet.has(path) ? topLevel(picked) : [path];
}

/** The page's own drag, where the app cannot drag files out (`filesOut`). */
function ondragstart(e: DragEvent): void {
  const path = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-path]")?.dataset.path : undefined;
  if (!path) return;
  dragging = dragged(path);
  e.dataTransfer?.setData(DRAG_TYPE, dragging.join("\n"));
  if (e.dataTransfer) e.dataTransfer.effectAllowed = "copyMove";
}

/** The button went down on a row: the app drags the files themselves out if the pointer moves. */
function onpointerdown(e: PointerEvent): void {
  if (!transport.filesOut || actions.edit !== null) return;
  const path = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-path]")?.dataset.path : undefined;
  // The draft of a new entry ends in "/" and is not on disk yet.
  if (!path || path.endsWith("/")) return;
  // A deleted file is not on disk to hand over.
  const paths = dragged(path).filter((p) => !gonePaths.has(p));
  filesOut.arm(
    e,
    transport,
    project,
    paths,
    () => (dragging = paths),
    (message) => actions.fail(new Error(message)),
  );
}

// Files dragged in from the system's file manager: the window reports them
// (`onDragOver`, `onDrop`), not the page's drag events.
// svelte-ignore state_referenced_locally
const importer = new DropImporter({
  transport,
  project,
  dirAt: outsideDirAt,
  secretNames: (paths) => secretLooking(transport, project, paths),
  copied: (paths) => void showImported(paths),
  fail: (message) => actions.fail(new Error(message)),
  tell: (message) => actions.tell(message),
});
$effect(() => {
  if (!importer.available) return;
  const offOver = transport.onDragOver?.((at) => {
    if (ownDrag()) overOwn(at);
    else importer.hover(filesOut.own()?.project === project ? null : at);
  });
  const offDrop = transport.onDrop?.((drop) => {
    if (ownDrag()) dropOwn(drop);
    // This project's own files from another list (Changes): they are here already.
    else if (filesOut.own()?.project === project) importer.hover(null);
    else void importer.drop(drop);
  });
  return () => {
    offOver?.();
    offDrop?.();
  };
});
/** Whether our own rows are being dragged out as files (`filesOut`): a drop of them moves, as the page's drag did. */
function ownDrag(): boolean {
  return dragging !== null && filesOut.own()?.project === project;
}

/** The folder a drop of the dragged rows at `at` moves into, as `dropDirAt` decides. */
function ownDirAt(at: { x: number; y: number }): string | null {
  const dir = outsideDirAt(at);
  if (dir === null || dragging === null) return null;
  if (dragging.some((p) => dir === p || dir.startsWith(`${p}/`))) return null;
  return dragging.some((p) => moveTarget(p, dir) !== null) ? dir : null;
}

function overOwn(at: { x: number; y: number } | null): void {
  dropDir = at === null ? null : ownDirAt(at);
  const row = dropDir ? viewport?.querySelector<HTMLElement>(`[data-path="${CSS.escape(dropDir)}"]`) : null;
  hoverExpand.over(row?.getAttribute("aria-expanded") === "false" ? dropDir : null);
}

function dropOwn(at: { x: number; y: number }): void {
  const from = dragging;
  const dir = ownDirAt(at);
  ondragend();
  if (from !== null && dir !== null) void actions.move(from, dir);
}

// The drag went out and ended elsewhere (or was cancelled): forget it.
$effect(() => {
  if (filesOut.current === null && dragging !== null) untrack(ondragend);
});

/** Where the drag lands: from inside the tree, else from outside the window. */
const dropShown = $derived(dropDir ?? importer.over);

/** The folder a drop from outside at `at` goes into: the row's folder, the project folder below the rows, or null off the tree. */
function outsideDirAt(at: { x: number; y: number }): string | null {
  const el = document.elementFromPoint?.(at.x, at.y);
  if (!el || !viewport?.contains(el)) return null;
  const row = el.closest<HTMLElement>("[data-path]");
  const path = row?.dataset.path;
  if (path?.endsWith("/")) return null; // the draft row
  return !row || !path ? "" : row.hasAttribute("aria-expanded") ? path : parentOf(path);
}

/** Selects and shows what a drop copied. */
async function showImported(paths: string[]): Promise<void> {
  const last = paths.at(-1);
  if (last === undefined) return;
  await model.reload(parentOf(last));
  for (const path of paths) await model.reveal(path);
  selectPath(last);
  if (paths.length > 1) picked = paths;
}

function ondragover(e: DragEvent): void {
  if (dragging === null) return;
  dropDir = dropDirAt(e.target);
  const el = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-path]") : null;
  const collapsed = el?.getAttribute("aria-expanded") === "false" && el.dataset.path === dropDir;
  hoverExpand.over(collapsed ? dropDir : null);
  if (dropDir === null) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
}

function ondrop(e: DragEvent): void {
  const from = dragging;
  if (from === null) return;
  e.preventDefault();
  const dir = dropDirAt(e.target);
  ondragend();
  if (dir !== null) void actions.move(from, dir);
}

/** The drag ended, dropped or not (Escape cancels it). */
function ondragend(): void {
  dragging = null;
  dropDir = null;
  hoverExpand.cancel();
}

function ondragleave(e: DragEvent): void {
  if (e.relatedTarget instanceof Node && viewport?.contains(e.relatedTarget)) return;
  dropDir = null;
  hoverExpand.cancel();
}

/** A right-click on a row (which it selects), below the rows or on the header. */
function oncontextmenu(e: MouseEvent): void {
  if (e.target instanceof HTMLInputElement) return; // the name field keeps its own menu
  // The Menu key or Shift+F10 fires this too, on the focused tree: the active row's menu.
  if (e.button !== 2 && e.target === viewport) {
    e.preventDefault();
    menuForActive();
    return;
  }
  const el = e.target instanceof Element ? e.target.closest<HTMLElement>("[data-path]") : null;
  const path = el?.dataset.path;
  e.preventDefault();
  if (path?.endsWith("/")) return; // the draft row
  const at = { x: e.clientX, y: e.clientY, returnFocus: viewport ?? null };
  if (!el || !path) {
    openContextMenu(at, rootMenu(actions, collapseAll));
    return;
  }
  if (picked.length > 1 && chosenSet.has(path)) {
    openContextMenu(at, selectionMenu(actions, picked, isDir));
    return;
  }
  selectPath(path);
  const row = rows.find((r) => r.path === path);
  openContextMenu(at, rowMenu(actions, row ?? { path, kind: el.hasAttribute("aria-expanded") ? "dir" : "file" }));
}

/** The active row's menu (the project's without one), under the row. */
function menuForActive(): void {
  const row = activeRow();
  const box = (row ? document.getElementById(rowId(activeIndex)) : viewport)?.getBoundingClientRect();
  const at = {
    x: (box?.left ?? 0) + 24,
    y: row ? (box?.bottom ?? 0) : (box?.top ?? 0) + 8,
    returnFocus: viewport ?? null,
  };
  if (picked.length > 1) openContextMenu(at, selectionMenu(actions, picked, isDir));
  else openContextMenu(at, row ? rowMenu(actions, row) : rootMenu(actions, collapseAll));
}

/** Whether a listed row is a folder, for Add to task. */
function isDir(path: string): boolean {
  return rows.find((r) => r.path === path)?.kind === "dir";
}

/** The active row, unless it is the draft of a new entry. */
function activeRow(): Row | null {
  const row = rows[activeIndex];
  return row && !row.draft ? row : null;
}

/** Selects the row at `path` (or nothing) and gives focus back to the tree. */
function selectPath(path: string | null): void {
  const index = path === null ? -1 : rows.findIndex((r) => r.path === path);
  if (index >= 0) select(index);
  else selected = path;
  picked = [];
  lost = null;
  viewport?.focus();
}

function activate(row: Row): void {
  if (row.draft) return;
  selected = row.path;
  picked = [];
  anchor = row.path;
  lost = null;
  viewport?.focus(); // a click focuses the row itself; focus belongs on the tree
  if (row.kind === "dir") void model.toggle(row.path);
  // A deleted file is listed so the change is visible, but there is nothing on disk to open.
  else if (row.git !== "deleted") onopen(row.path);
}

/** A click with Mod toggles the row, with Shift takes the range to it; a plain one opens it. */
function onrowclick(e: MouseEvent, row: Row): void {
  if (row.draft) return;
  const kind = clickKind(e);
  if (kind === "single") return activate(row);
  if (kind === "toggle") {
    picked = toggled(chosen, row.path);
    anchor = row.path;
  } else {
    const from = anchor ?? current ?? row.path;
    picked = rangeOf(rows, from, row.path);
    anchor = from;
  }
  selected = row.path;
  lost = null;
  viewport?.focus();
}

/** Mod+A: selects every shown row, keeping the active one. */
function selectAll(): void {
  picked = rows.filter((r) => !r.draft).map((r) => r.path);
  anchor = current;
}

/** Shift+Arrow: moves the active row and selects the range from the anchor to it. */
function extendTo(index: number): void {
  const row = rows[index];
  if (!row) return;
  const from = anchor ?? current ?? row.path;
  select(index);
  anchor = from;
  picked = rangeOf(rows, from, row.path);
}

function select(index: number, center = false): void {
  const row = rows[index];
  if (!row) return;
  selected = row.path;
  picked = [];
  anchor = row.path;
  lost = null;
  scrollTo(index, center);
}

/** Scrolls the row at `index` into view, or to the middle. */
function scrollTo(index: number, center = false): void {
  if (!viewport) return;
  const top = index * ROW_HEIGHT;
  const view = viewport.clientHeight;
  if (center) viewport.scrollTop = Math.max(0, top - view / 2);
  else if (top < viewport.scrollTop) viewport.scrollTop = top;
  else if (top + ROW_HEIGHT > viewport.scrollTop + view) viewport.scrollTop = top + ROW_HEIGHT - view;
  scrollTop = viewport.scrollTop;
}

/** Selects the next (or previous) changed file among the loaded rows, wrapping around. */
function nextChange(step: 1 | -1): void {
  const n = rows.length;
  for (let k = 1; k <= n; k++) {
    const i = (((activeIndex + step * k) % n) + n) % n;
    const row = rows[i];
    if (row?.git && row.kind !== "dir") {
      select(i, true);
      viewport?.focus();
      return;
    }
  }
}

function collapseAll(): void {
  model.collapseAll();
  viewport?.focus();
}

async function reveal(): Promise<void> {
  if (!openPath) return;
  const path = openPath;
  onreveal?.();
  await model.reveal(path);
  select(
    rows.findIndex((r) => r.path === path),
    true,
  );
  viewport?.focus();
}

let moreButton = $state<HTMLElement>();

/** The header's More menu: what only some people need, out of the way. */
function more(): void {
  const box = moreButton?.getBoundingClientRect();
  openContextMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0, returnFocus: moreButton }, [
    { label: "Reveal the open file", run: reveal, disabled: !openPath },
    { label: filter === "changed" ? "Show all files" : "Show changed files only", run: toggleChanged },
    { label: filter === "week" ? "Show all files" : "Show files changed this week", run: toggleWeek },
    { label: "Collapse all folders", run: collapseAll },
  ]);
}

function toggleChanged(): void {
  void model.setFilter(model.filter === "changed" ? "all" : "changed");
}

function toggleWeek(): void {
  void (model.filter === "week" ? model.setFilter("all") : showWeek());
}

/** The files commits changed most in the last seven days; none outside a git repository. */
async function showWeek(): Promise<void> {
  const files = await transport
    .call({ method: "git.hot_files", params: { project } })
    .then(({ data }) => data.files)
    .catch(() => []);
  await model.showWeek(new Map(files.map((f) => [f.path, f.commits])));
}

function newTask(): void {
  void listCommands()
    .find((c) => c.id === "agents.new_session")
    ?.run();
}

function onfocus(): void {
  if (current === null && rows.length > 0) selected = rows[0]?.path ?? null;
}

/** Keys pressed on their own while typing a prefix (a capital, a dead key, an input method). */
const TYPING_KEYS = new Set(["Shift", "CapsLock", "AltGraph", "Dead", "Process", "Compose"]);

const typesText = (e: KeyboardEvent) => e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey;

function typeahead(e: KeyboardEvent): boolean {
  if (!typesText(e)) return false;
  const now = Date.now();
  const fresh = now - typed.at > TYPEAHEAD_RESET_MS;
  if (fresh && e.key === " ") return false;
  typed = { text: fresh ? e.key : typed.text + e.key, at: now };
  // A new search starts after the active row; a longer prefix may still match it.
  const from = Math.max(0, activeIndex) + (fresh ? 1 : 0);
  const match = typeaheadMatch(rows, from % Math.max(1, rows.length), typed.text);
  if (match >= 0) select(match);
  return true;
}

/**
 * Copy, Cut and Paste from the window's Edit menu, and the keys when the
 * window's menu takes them before the page sees them: the same file actions.
 */
function onclipboard(e: ClipboardEvent): void {
  if (e.target instanceof HTMLInputElement) return;
  const real = activeRow();
  if (e.type === "paste") void actions.paste(folderFor(real));
  else if (!real) return;
  else if (onDisk.length === 0) actions.tell("Deleted. Restore it in Git.");
  else if (e.type === "copy") void actions.copy(onDisk);
  else actions.cut(onDisk);
  e.preventDefault();
}

function onkeydown(e: KeyboardEvent): void {
  // Any key that types nothing ends the prefix (the ARIA tree pattern), so "car Enter rea" finds README.
  if (!typesText(e) && !TYPING_KEYS.has(e.key)) typed = { text: "", at: 0 };
  const index = activeIndex;
  const row = rows[index];
  const page = Math.max(1, Math.floor(height / ROW_HEIGHT) - 1);
  const real = row && !row.draft ? row : null;
  const asked = e.target instanceof HTMLInputElement ? null : keyAction(e);
  // Return renames one row on a Mac; on several, or none, it opens as Enter does elsewhere.
  const action = asked === "rename" && e.code !== "F2" && (!real || picked.length > 1) ? null : asked;
  // A deleted file is not on disk: file actions skip it.
  const acts = action === "rename" || action === "duplicate" || action === "trash" || action === "cut" || action === "copy";
  if (acts && real && onDisk.length === 0) actions.tell("Deleted. Restore it in Git.");
  // Rename works on one row only.
  else if (action === "rename" && real && picked.length <= 1) actions.startRename(real.path);
  else if (action === "duplicate" && real && picked.length <= 1) void actions.duplicate(real.path);
  else if (action === "open" && row) {
    if (row.kind !== "dir" && row.path === openPath) onkeep?.(row.path);
    activate(row);
  }
  else if (action === "trash" && real) void actions.trash(onDisk);
  else if (action === "cut" && real) actions.cut(onDisk);
  else if (action === "copy" && real) void actions.copy(onDisk);
  // A deleted file still has its path.
  else if (action === "copy_path" && real) void actions.copyPaths(chosen, false);
  else if (action === "copy_relative_path" && real) void actions.copyPaths(chosen, true);
  else if (action === "paste") void actions.paste(folderFor(real));
  else if (action === "undo") void actions.undo();
  else if (action === "redo") void actions.redo();
  else if (action === "select_all") selectAll();
  if (action) {
    e.preventDefault();
    return;
  }
  if (isMenuKey(e)) {
    e.preventDefault();
    menuForActive();
    return;
  }
  switch (e.key) {
    case "ArrowDown":
      (e.shiftKey ? extendTo : select)(index < 0 ? 0 : Math.min(rows.length - 1, index + 1));
      break;
    case "ArrowUp":
      (e.shiftKey ? extendTo : select)(Math.max(0, index - 1));
      break;
    case "Escape":
      if (!actions.dropCut() && picked.length === 0) return;
      picked = [];
      anchor = current;
      break;
    case "PageDown":
      (e.shiftKey ? extendTo : select)(Math.min(rows.length - 1, Math.max(0, index) + page));
      break;
    case "PageUp":
      (e.shiftKey ? extendTo : select)(Math.max(0, index - page));
      break;
    case "Home":
      (e.shiftKey ? extendTo : select)(0);
      break;
    case "End":
      (e.shiftKey ? extendTo : select)(rows.length - 1);
      break;
    case "ArrowRight":
      if (row?.kind !== "dir") return;
      if (row.expanded) select(index + 1);
      else void model.expand(row.path);
      break;
    case "ArrowLeft":
      if (row?.kind === "dir" && row.expanded) model.collapse(row.path);
      else if (row) select(rows.findIndex((r) => r.path === parentOf(row.path)));
      break;
    case "Enter":
      // Enter on the file already shown keeps its preview tab, as a double click does.
      if (row && row.kind !== "dir" && row.path === openPath) onkeep?.(row.path);
      if (row) activate(row);
      break;
    default:
      if (!typeahead(e)) return;
  }
  e.preventDefault();
}
</script>


<div class="panel">
  <div class="toolbar" {oncontextmenu} role="presentation">
    <span class="title" aria-hidden="true">Files</span>
    {#if onsearch}
      <button type="button" class="icon" onclick={onsearch} aria-label="Search in files" title="Search in files">
        <Icon name="search" small />
      </button>
    {/if}
    <button
      type="button"
      class="icon"
      onclick={() => void actions.startNew(folderFor(activeRow()), "file")}
      aria-label="New file"
      title="New file"
    >
      <Icon name="new-file" small />
    </button>
    <button
      type="button"
      class="icon"
      onclick={() => void actions.startNew(folderFor(activeRow()), "dir")}
      aria-label="New folder"
      title="New folder"
    >
      <Icon name="folder" small />
    </button>
    <!-- Only while the filter is on: it says why files are missing, and turns it off. -->
    {#if filter === "changed"}
      <button
        type="button"
        class="icon"
        onclick={toggleChanged}
        aria-pressed="true"
        aria-label="Changed only"
        title="Showing changed files only: show all"
      >
        <Icon name="filter" small />
      </button>
    {:else if filter === "week"}
      <button
        type="button"
        class="icon"
        onclick={toggleWeek}
        aria-pressed="true"
        aria-label="Changed this week"
        title="Showing files changed this week: show all"
      >
        <Icon name="filter" small />
      </button>
    {/if}
    <button
      type="button"
      class="icon"
      onclick={more}
      aria-label="More"
      title="More"
      aria-haspopup="menu"
      bind:this={moreButton}
    >
      <Icon name="more" small />
    </button>
  </div>
  <WatchLimitNotice {unwatched} />
  {#if importer.asking}
    <DropQuestion
      kind={importer.asking.kind}
      question={importer.asking.text}
      onanswer={(answer) => void importer.answer(answer)}
    />
  {/if}
  {#if importer.over !== null}
    <!-- Not a target itself: the drop goes to the row under it. -->
    <p class="drop-hint" role="status">Copy into {importer.over || "the project folder"}</p>
  {/if}
  {#if actions.notice}<p class="note error" role="alert">{actions.notice}</p>{/if}
  {#if actions.info}<p class="note" role="status">{actions.info}</p>{/if}
  <!-- Outside the tree, whose children are its rows. -->
  {#if !error && !rootLoading && rows.length === 0}
    {#if filter !== "all"}
      <EmptyState
        headline={filter === "week" ? "No files changed this week" : "No changed files"}
        actions={[{ label: "Show all files", run: () => void model.setFilter("all") }]}
      />
    {:else}
      <EmptyState
        headline="This folder is empty"
        line="Ask an agent to set up a project here, or add files."
        actions={[{ label: "Describe a task", run: newTask }]}
      />
    {/if}
  {/if}
  <div
    class="viewport"
    role="tree"
    aria-label="Files"
    aria-multiselectable="true"
    aria-activedescendant={activeIndex >= 0 ? rowId(activeIndex) : undefined}
    tabindex="0"
    data-testid="file-tree"
    data-page-keys="acvxz"
    bind:this={viewport}
    bind:clientHeight={height}
    onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
    {onkeydown}
    oncopy={onclipboard}
    oncut={onclipboard}
    onpaste={onclipboard}
    {onfocus}
    {ondragstart}
    {onpointerdown}
    {ondragover}
    {ondrop}
    {ondragend}
    {ondragleave}
    {oncontextmenu}
    class:drop-root={dropShown === ""}
  >
    {#if error}
      <p class="note error" role="alert">{error}</p>
    {:else if rows.length === 0 && rootLoading}
      <p class="note">Loading files…</p>
    {/if}
    <div class="spacer" style:height="{rows.length * ROW_HEIGHT}px">
      {#each shown as index (rows[index]?.path ?? index)}
        {@const row = rows[index]}
        {#if row}
          <!-- Keys are handled once on the tree, which tracks the active row. -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            id={rowId(index)}
            class="row"
            class:selected={chosenSet.has(row.path)}
            class:active={index === activeIndex}
            class:ignored={row.ignored}
            class:cut={isCut(row.path)}
            class:drop={dropShown === row.path}
            draggable={!transport.filesOut && !row.draft && actions.edit === null}
            role="treeitem"
            aria-label={row.draft ? (row.kind === "dir" ? "New folder" : "New file") : row.name}
            tabindex="-1"
            aria-describedby={describe(row) ? `${rowId(index)}-d` : undefined}
            aria-level={row.depth + 1}
            aria-expanded={row.kind === "dir" ? row.expanded : undefined}
            aria-selected={chosenSet.has(row.path)}
            aria-posinset={row.posinset}
            aria-setsize={row.setsize}
            data-path={row.path}
            data-git={row.git ?? undefined}
            data-ignored={row.ignored || undefined}
            title={tooltip(row)}
            style:top="{index * ROW_HEIGHT}px"
            style:padding-left="{10 + row.depth * 16}px"
            onclick={(e) => onrowclick(e, row)}
            ondblclick={() => row.kind !== "dir" && row.git !== "deleted" && onkeep?.(row.path)}
          >
            <span class="twisty" class:open={row.expanded} aria-hidden="true"
              >{#if row.kind === "dir"}<Icon name="chevron-right" small />{/if}</span
            >
            {#if row.draft || (actions.edit?.kind === "rename" && actions.edit.path === row.path)}
              <NameInput
                value={row.name}
                range={stemRange(row.name, row.kind === "dir")}
                problem={actions.problem}
                label={row.draft ? (row.kind === "dir" ? "Folder name" : "File name") : "New name"}
                oncheck={(name) => actions.check(name)}
                oncommit={(name, blur) => void actions.commit(name, blur)}
                oncancel={() => actions.cancel()}
              />
            {:else}
              <FileIcon name={row.name} kind={row.kind} open={row.expanded} />
              <span class="name git-{row.git ?? 'clean'}">{row.name}</span>
            {/if}
            {#if row.loading}<span class="hint" aria-hidden="true">…</span>{/if}
            {#if row.failed}<span class="failed" aria-hidden="true">!</span>{/if}
            {#if describe(row)}<span id="{rowId(index)}-d" class="visually-hidden">{describe(row)}</span>{/if}
            {#if row.commits}<span class="commits" aria-hidden="true">{row.commits}</span>{/if}
            {#if row.git && row.kind === "dir"}
              <span class="dot git-{row.git}" aria-hidden="true" title={describe(row)}></span>
            {:else if row.git}
              <span class="mark git-{row.git}" aria-hidden="true" title={`${GIT_LETTER[row.git]}: ${describe(row)}`}
                >{GIT_LETTER[row.git]}</span
              >
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  </div>
</div>

<style>
  .panel {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--s1);
  }
  /* The shell's panel header: 44 px, the title 16 px in (Shell.svelte `.head`). */
  .toolbar {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    box-sizing: border-box;
    height: 44px;
    /* In the side, its expand and close sit at the bar's end (side/Side.svelte, --corner-room). */
    padding: 0 calc(var(--sp-2) + var(--corner-room, 0px)) 0 var(--pad-panel);
  }

  /* The panel's name is chrome: Select all in the viewer beside it never takes it in. */
  .title {
    flex: 1;
    font-weight: 600;
    -webkit-user-select: none;
    user-select: none;
  }
  /* Secondary chrome: muted until the panel is hovered or a button is focused. */
  .icon {
    display: grid;
    place-items: center;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    padding: 0;
    border: 0;
    border-radius: var(--r-control);
    background: transparent;
    color: var(--text-3);
  }
  .panel:hover .icon,
  .icon:focus-visible {
    color: var(--text-2);
  }
  .icon:hover:not(:disabled),
  .icon[aria-pressed="true"] {
    background: var(--s3);
    color: var(--text);
  }
  .icon[aria-pressed="true"] {
    color: var(--accent);
  }
  .icon:disabled {
    opacity: 0.45;
  }

  .viewport {
    position: relative;
    flex: 1;
    min-height: 0;
    padding-bottom: var(--scroll-end);
    overflow: auto;
    outline: none;
    contain: strict;
  }
  /* The whole tree rings only while no row can: else the row's own ring is enough. */
  .viewport:focus-visible:not(:has(.row.active)) {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .spacer {
    position: relative;
  }
  /* A 4 px inset, so the selection reads as a pill. 32 px, the theme's --row
     and the script's ROW_HEIGHT: the shell uses the name --row for its grid,
     which hides the token here. */
  .row {
    position: absolute;
    left: var(--sp-1);
    right: var(--sp-1);
    height: 32px;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding-right: var(--sp-3);
    border-radius: var(--r-xs);
    color: var(--text-2);
    white-space: nowrap;
    cursor: default;
    user-select: none;
  }
  .row:hover {
    background: var(--s3);
  }
  .row.selected {
    background: var(--sel);
    color: var(--text);
    font-weight: 500;
  }
  .viewport:focus-within .row.selected {
    background: var(--sel-focus);
  }
  /* Where a dragged file or folder would land. */
  .viewport .row.drop,
  .viewport.drop-root {
    background: var(--accent-soft);
  }
  .viewport:focus-visible .row.active {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  /* Cut and waiting for Paste. */
  .row.cut > :not(.dot, .mark) {
    opacity: 0.5;
  }
  .ignored .name {
    color: var(--text-2);
    font-style: italic;
  }
  .ignored :global(.file-icon) {
    opacity: 0.55;
  }
  /* A 12 px chevron in a 16 px column, turned down while the folder is open. */
  .twisty {
    display: grid;
    place-items: center;
    width: var(--icon-sm);
    flex: none;
    color: var(--text-2);
  }
  .twisty :global(svg) {
    width: 12px;
    height: 12px;
    transition: transform var(--dur-2) var(--ease-out);
  }
  .twisty.open :global(svg) {
    transform: rotate(90deg);
  }
  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* A file's git status: its name and a letter at the end in the change's
     colour (the word in the row's description). A folder holding changes
     gets the colour and a 6 px dot. */
  .mark {
    flex: none;
    width: 1ch;
    margin-right: var(--sp-1);
    font-size: 11px;
    font-weight: 600;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  /* Under "Changed this week": how many commits changed the file. */
  .commits {
    flex: none;
    margin-right: var(--sp-1);
    color: var(--text-2);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .dot {
    flex: none;
    width: 6px;
    height: 6px;
    margin-right: var(--sp-1);
    box-sizing: border-box;
    /* A border, not a fill: forced colours keep borders and drop backgrounds. */
    border: 3px solid currentColor;
    border-radius: var(--r-pill);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .hint,
  .note {
    color: var(--text-2);
  }
  .note {
    margin: 0;
    padding: var(--sp-3) var(--pad-panel);
  }
  /* Says where files dragged in from outside will be copied. */
  .drop-hint {
    position: absolute;
    z-index: 1;
    right: 8px;
    bottom: 8px;
    left: 8px;
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--s4);
    box-shadow: var(--card-shadow);
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }
  .error,
  .failed {
    color: var(--danger);
  }
  .failed {
    flex: none;
    font-weight: 600;
  }
  .git-modified {
    color: var(--warn);
  }
  .git-added,
  .git-untracked {
    color: var(--ok);
  }
  .name.git-deleted {
    text-decoration: line-through;
  }
  .git-deleted,
  .git-conflicted {
    color: var(--danger);
  }
  .git-renamed {
    color: var(--accent);
  }
  @media (forced-colors: active) {
    .row.selected {
      outline: 1px solid Highlight;
    }
  }
</style>
