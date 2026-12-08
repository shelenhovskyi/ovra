<script lang="ts">
// One list of the git panel: "Conflicts", "Staged", "Changes", or without staging the one list of every change.
// A row shows its diff (a conflict opens its file); its hover slot stages,
// unstages or opens it, and its context menu (right click, Shift+F10, the
// Menu key) has every action, Discard last. The list is one Tab stop: arrows,
// Home and End move between rows, and keys named under the list (while a row
// has focus) and in each row's description run its actions; a key that does
// nothing on a row says why. Discard asks first, in the row, starting on Cancel.
import { tick } from "svelte";
import { absolutePath } from "../editor/context-menu";
import { PATHS_DRAG_TYPE } from "../lib/drag";
import { filesOut } from "../lib/files-out.svelte";
import type { GitChange, StatusFile } from "../lib/protocol";
import { isMenuKey, type MenuEntry, type MenuItem, openContextMenu } from "../menu/context-menu.svelte";
import {
  copyNameItem,
  type FileHost,
  ignoreItem,
  openElsewhereItems,
  previewItem,
  revealItem,
} from "../menu/file-items";
import { useOvra } from "../shell/context";
import FileIcon from "../shell/file-icons/FileIcon.svelte";
import Icon from "../shell/Icon.svelte";
import { taskItem } from "../tree/menu";
import { type KeyAction, keyAction, revealLabel } from "../tree/ops";
import { rowOf } from "./focus";
import { CHANGE_LABEL, CHANGE_LETTER, type GitModel } from "./model.svelte";
import { commonFolder } from "./whose";

type Kind = "conflicts" | "staged" | "changes";

let {
  model,
  kind,
  title,
  files,
  shownDiff,
  onopen,
  ondiff,
  onfocuslost,
  simple = false,
  owner = () => undefined,
}: {
  model: GitModel;
  kind: Kind;
  title: string;
  files: StatusFile[];
  /** The path whose diff of this list's side is shown, if any. */
  shownDiff: string | null;
  onopen: (path: string) => void;
  ondiff: (path: string, staged: boolean) => void;
  /** Focus had nowhere to go in this list after an action. */
  onfocuslost: () => void;
  /** The one list of every change, without staging: no Stage, no count, the title says it. */
  simple?: boolean;
  /** The task that changed a file in the project's folder; none for the person's own changes. */
  owner?: (path: string) => string | undefined;
} = $props();

const { transport, workspace } = useOvra();

let list = $state<HTMLElement>();
let confirming = $state<string | null>(null);
/** The row that is the list's Tab stop. */
let current = $state<string | null>(null);
/** A row or one of its buttons has focus: the keys show under the list. */
let focused = $state(false);
const stop = $derived(files.some((f) => f.path === current) ? current : (files[0]?.path ?? null));

const SIMPLE_KEYS = "Enter: show the diff. Delete: discard. O: open the file.";

const KEYS: Record<Kind, string> = {
  conflicts: "Enter or O: open the file. S: mark resolved.",
  staged: "Enter: show the diff. U: unstage. O: open the file.",
  changes: "Enter: show the diff. S: stage. Delete: discard. O: open the file.",
};

/** Why a row key does nothing in this list, said instead of silence. */
const NO_KEY: Record<Kind, Partial<Record<string, string>>> = {
  conflicts: {
    KeyU: "This file is not staged: there is nothing to unstage.",
    Delete: "Resolve the conflict in the editor (Enter), then mark it resolved (S).",
  },
  staged: {
    KeyS: "This file is staged already.",
    Delete: "Unstage the file first (U), then discard it under Changes.",
  },
  changes: { KeyU: "This file is not staged: there is nothing to unstage." },
};

const change = (file: StatusFile): GitChange =>
  (kind === "staged" ? file.staged : simple ? (file.unstaged ?? file.staged) : file.unstaged) ?? "modified";
/** A file of the simple list with nothing left to stage: its changes are on the staged side. */
const stagedOnly = (file: StatusFile) => kind === "staged" || (simple && file.unstaged === null);
const name = (path: string) => path.slice(path.lastIndexOf("/") + 1);
const folder = (path: string) => path.slice(0, Math.max(path.lastIndexOf("/"), 0));
/** The one folder of every row, said once over them instead of on each. */
const common = $derived(files.length > 1 ? commonFolder(files.map((f) => f.path)) : null);
const rows = () => [...(list?.querySelectorAll<HTMLElement>("[data-row]") ?? [])];

/** Runs an action of the row at `index`, then focuses the row now there. */
async function run(index: number, call: () => Promise<boolean>): Promise<void> {
  if (model.busy || files.length === 0) return;
  await call();
  await tick();
  const left = rows();
  const target = left[Math.min(index, left.length - 1)];
  if (target) target.focus();
  else onfocuslost();
}

async function askDiscard(path: string): Promise<void> {
  if (model.busy) return;
  confirming = path;
  await tick();
  list?.querySelector<HTMLElement>("[data-cancel-discard]")?.focus();
}

async function cancelDiscard(): Promise<void> {
  const path = confirming;
  confirming = null;
  await tick();
  if (path !== null) rowOf(list, path)?.focus();
}

/** The row's main action: its diff, or for a conflict its file in the editor. */
function primary(file: StatusFile): void {
  if (kind === "conflicts") onopen(file.path);
  else ondiff(file.path, stagedOnly(file));
}

const stage = (file: StatusFile, i: number) => run(i, () => model.stage([file.path]));
const unstage = (file: StatusFile, i: number) =>
  run(i, () => model.unstage(file.from ? [file.path, file.from] : [file.path]));

/** Copy (the file itself, where the app can), Copy path and Copy relative path, as in the file tree; by the tree's key action. */
function copies(file: StatusFile): Partial<Record<KeyAction, MenuItem>> {
  const out = transport.filesOut;
  const board = typeof navigator !== "undefined" ? navigator.clipboard : undefined;
  const root = workspace.project?.root;
  const text = (value: string) => () => void board?.writeText(value).catch(() => (model.notice = "Could not copy"));
  const items: Partial<Record<KeyAction, MenuItem>> = {};
  if (out && change(file) !== "deleted")
    items.copy = {
      label: "Copy",
      keys: "Mod+C",
      run: () =>
        void filesOut.copy(transport, model.project, [file.path]).catch(() => (model.notice = "Could not copy")),
    };
  if (board && root)
    items.copy_path = { label: "Copy path", keys: "Alt+Mod+C", run: text(absolutePath(root, file.path)) };
  if (board) items.copy_relative_path = { label: "Copy relative path", keys: "Alt+Shift+Mod+C", run: text(file.path) };
  return items;
}

function copyItems(file: StatusFile): MenuEntry[] {
  const items = copies(file);
  return [items.copy, copyNameItem(host, file.path), items.copy_path, items.copy_relative_path];
}

const host: FileHost = {
  transport,
  get project() {
    return model.project;
  },
  fail: (message) => (model.notice = message),
};

/** The page's own drag, where the app cannot drag files out (`filesOut`). */
function ondragstart(event: DragEvent, file: StatusFile): void {
  event.dataTransfer?.setData(PATHS_DRAG_TYPE, file.path);
}

/** The button went down on a row: the app drags the file itself out if the pointer moves. */
function onpointerdown(event: PointerEvent, file: StatusFile): void {
  if (change(file) === "deleted") return;
  filesOut.arm(
    event,
    transport,
    model.project,
    [file.path],
    () => {},
    (message) => (model.notice = message),
  );
}

/**
 * The row's menu: show and open first (here, in another app, in Finder), then
 * the agent, stage or unstage, copy, Discard last.
 */
function rowMenu(file: StatusFile, i: number): MenuEntry[] {
  const what = change(file);
  const there = what !== "deleted";
  // An untracked folder git lists whole, as `out/`.
  const folder = file.path.endsWith("/");
  return [
    kind !== "conflicts" && { label: "Show diff", run: () => primary(file) },
    there && { label: "Open file", keys: "O", run: () => onopen(file.path) },
    there && !folder && previewItem(file.path),
    ...(there && !folder ? openElsewhereItems(host, file.path) : []),
    there && revealItem(host, file.path, revealLabel()),
    "separator",
    there && taskItem([file.path], () => folder),
    "separator",
    kind === "changes" && !simple && { label: "Stage", keys: "S", disabled: model.busy, run: () => stage(file, i) },
    kind === "conflicts" && { label: "Mark resolved", keys: "S", disabled: model.busy, run: () => stage(file, i) },
    kind === "staged" && { label: "Unstage", keys: "U", disabled: model.busy, run: () => unstage(file, i) },
    what === "untracked" && ignoreItem(host, file.path, folder),
    "separator",
    ...copyItems(file),
    "separator",
    kind === "changes" &&
      !stagedOnly(file) && {
        label: "Discard changes…",
        keys: "Delete",
        danger: true,
        disabled: model.busy,
        run: () => askDiscard(file.path),
      },
  ];
}

function menu(event: MouseEvent | KeyboardEvent, file: StatusFile, i: number): void {
  const row = rowOf(list, file.path);
  row?.focus();
  openContextMenu(event, rowMenu(file, i));
}

function onrowkeydown(event: KeyboardEvent, file: StatusFile, i: number): void {
  if (isMenuKey(event)) {
    menu(event, file, i);
    return;
  }
  // Copy, Copy path and Copy relative path on the tree's keys.
  const copy = keyAction(event);
  if (copy === "copy" || copy === "copy_path" || copy === "copy_relative_path") {
    event.preventDefault();
    void copies(file)[copy]?.run();
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: files.length - 1 }[event.code];
  const code = event.code === "Backspace" ? "Delete" : event.code;
  const action = {
    KeyS: kind !== "staged" && !simple ? () => stage(file, i) : null,
    KeyU: kind === "staged" ? () => unstage(file, i) : null,
    Delete: kind === "changes" && !stagedOnly(file) ? () => askDiscard(file.path) : null,
    KeyO: change(file) !== "deleted" ? () => onopen(file.path) : null,
  }[code];
  const why =
    code === "KeyO"
      ? "This file is deleted: there is nothing to open."
      : simple
        ? code === "Delete"
          ? "This file's changes are staged: choose files to commit (in the More menu) to unstage them."
          : undefined
        : NO_KEY[kind][code];
  if (to !== undefined) {
    event.preventDefault();
    rows()[Math.max(0, Math.min(to, files.length - 1))]?.focus();
  } else if (action) {
    event.preventDefault();
    if (!event.repeat) void action();
  } else if (action === null && why) {
    event.preventDefault();
    model.notice = why;
  }
}

const all = $derived(files.flatMap((f) => (kind === "staged" && f.from ? [f.path, f.from] : [f.path])));
</script>

<section class="files" aria-labelledby={`git-${kind}-title`} data-testid={`git-${kind}`}>
  <div class="head">
    <h3 id={`git-${kind}-title`}>{title}{#if !simple}{" "}<span class="count">({files.length})</span>{/if}</h3>
    {#if simple}
      <!-- Nothing to stage here: Commit takes every change. -->
    {:else if kind === "changes"}
      <button class="btn quiet sm" type="button" aria-disabled={model.busy || files.length === 0} onclick={() => run(0, () => model.stage(all))}
        >Stage all</button
      >
    {:else if kind === "staged"}
      <button class="btn quiet sm" type="button" aria-disabled={model.busy || files.length === 0} onclick={() => run(0, () => model.unstage(all))}
        >Unstage all</button
      >
    {/if}
  </div>
  {#if common}
    <p class="common" title={common}><Icon name="folder" small /><span>{common}</span></p>
  {/if}
  {#if files.length === 0}
    <p class="empty">{kind === "staged"
        ? "Nothing staged."
        : "No changes."}</p>
  {/if}
  <ul
    class:under={!!common}
    aria-labelledby={`git-${kind}-title`}
    bind:this={list}
    onfocusin={() => (focused = true)}
    onfocusout={(event) => (focused = !!list?.contains(event.relatedTarget as Node | null))}
  >
    {#each files as file, i (file.path)}
      {@const what = change(file)}
      <li>
        <div
          class="row"
          class:selected={file.path === shownDiff}
          role="presentation"
          oncontextmenu={(event) => menu(event, file, i)}
        >
          <button
            type="button"
            class="name"
            data-row
            data-page-keys="c"
            data-path={file.path}
            tabindex={file.path === stop ? 0 : -1}
            title={`${file.from ? `${file.from} → ${file.path}` : file.path} (${CHANGE_LETTER[what]}: ${CHANGE_LABEL[what]})${owner(file.path) ? `, changed by the task ${owner(file.path)}` : ""}`}
            aria-current={file.path === shownDiff ? "true" : undefined}
            aria-describedby={`git-${kind}-keys`}
            draggable={!transport.filesOut && change(file) !== "deleted"}
            ondragstart={(event) => ondragstart(event, file)}
            onpointerdown={(event) => onpointerdown(event, file)}
            onfocus={() => (current = file.path)}
            onclick={(event) => {
              // A click does not focus a button in WebKit: the row's keys need it.
              event.currentTarget.focus();
              primary(file);
            }}
            onkeydown={(event) => onrowkeydown(event, file, i)}
          >
            <FileIcon name={name(file.path)} />
            <span class="file">{name(file.path)}</span>
            <span class="folder">{common ? "" : folder(file.path)}</span>
            <span class="visually-hidden">{common ? ` in ${common}` : ""}, {CHANGE_LABEL[what]}{kind === "staged" ? ", staged" : ""}</span>
          </button>
          <span class="mark {what}" aria-hidden="true" title={`${CHANGE_LETTER[what]}: ${CHANGE_LABEL[what]}`}
            >{CHANGE_LETTER[what]}</span
          >
          <!-- The hover slot: always laid out, so showing it moves nothing. Discard is in the menu, never here. -->
          <span class="slot" data-testid="git-row-actions">
            {#if simple}
              <!-- Open only: Commit takes every change. -->
            {:else if kind === "staged"}
              <button
                type="button"
                class="icon"
                tabindex="-1"
                title="Unstage (U)"
                aria-label={`Unstage ${file.path}`}
                aria-disabled={model.busy}
                onclick={() => unstage(file, i)}><Icon name="minus" small /></button
              >
            {:else}
              <button
                type="button"
                class="icon"
                tabindex="-1"
                title={kind === "conflicts" ? "Mark resolved (S)" : "Stage (S)"}
                aria-label={kind === "conflicts" ? `Mark ${file.path} resolved (stage)` : `Stage ${file.path}`}
                aria-disabled={model.busy}
                onclick={() => stage(file, i)}><Icon name={kind === "conflicts" ? "check" : "plus"} small /></button
              >
            {/if}
            {#if kind !== "conflicts" && what !== "deleted"}
              <button
                type="button"
                class="icon"
                tabindex="-1"
                title="Open file (O)"
                aria-label={`Open ${file.path}`}
                onclick={() => onopen(file.path)}><Icon name="external" small /></button
              >
            {/if}
          </span>
        </div>
        {#if confirming === file.path}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div
            class="confirm"
            role="group"
            aria-labelledby={`git-discard-${i}`}
            onkeydown={(e) => {
              if (e.code === "Escape") {
                e.preventDefault();
                void cancelDiscard();
              }
            }}
          >
            <p id={`git-discard-${i}`}>
              Discard changes to {name(file.path)}? {what === "untracked"
                ? "The file is deleted."
                : "It goes back to its staged or committed version."} Undo stays until the next discard.
            </p>
            <div class="buttons">
              <button
                type="button"
                class="btn danger sm"
                data-testid="git-confirm-discard"
                aria-disabled={model.busy}
                onclick={() => {
                  confirming = null;
                  void run(i, () => model.discard([file.path]));
                }}>Discard</button
              >
              <button class="btn quiet sm" type="button" data-cancel-discard onclick={cancelDiscard}>Cancel</button>
            </div>
          </div>
        {/if}
      </li>
    {/each}
  </ul>
  <p id={`git-${kind}-keys`} class="keys visually-hidden" data-testid={`git-${kind}-keys`} hidden={!focused}>
    {simple ? SIMPLE_KEYS : KEYS[kind]}
  </p>
</section>

<style>
  .files {
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    margin-top: var(--sp-2);
  }
  h3 {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-ui);
    font-weight: 600;
    color: var(--text-2);
  }
  .count {
    font-weight: 400;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  /* A 28 px row (--ctl: the shell hides --row) with a 4 px inset, so the
     selection (the shown diff) reads as a pill; --sp-2 between the cut name,
     its letter and the actions, so an ellipsis never runs into the letter. */
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    height: var(--ctl);
    /* The pill reaches --sp-1 from the panel's edge; the icon stays on the text line. */
    margin: 0 calc(var(--sp-1) - var(--pad-panel));
    padding-right: var(--sp-1);
    border-radius: var(--r-xs);
    color: var(--text-2);
  }
  .row:hover {
    background: var(--s3);
  }
  .row.selected {
    color: var(--text);
    background: var(--sel);
  }
  ul:focus-within .row.selected {
    background: var(--sel-focus);
  }
  button {
    font: inherit;
    color: inherit;
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--r-control);
    cursor: default;
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  /* A focused row rings as a whole, with its dot and actions, not just its name. */
  .row:has(.name:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .row .name:focus-visible {
    outline: none;
  }
  button[aria-disabled="true"] {
    opacity: 0.6;
  }
  .name {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    align-self: stretch;
    flex: 1;
    min-width: 0;
    padding: 0 calc(var(--pad-panel) - var(--sp-1));
    text-align: left;
    white-space: nowrap;
  }
  /* Under the folder line, the names sit inside it, as in a tree. */
  .under .name {
    padding-inline-start: calc(var(--pad-panel) - var(--sp-1) + var(--sp-4) + var(--sp-2));
  }
  .row.selected .name {
    font-weight: 500;
  }
  /* Git status as a letter in the change's colour, as in the file tree: it
     stays readable without colour and in forced colours. The word is in the
     row's name for screen readers. */
  .mark {
    flex: none;
    width: 1ch;
    font-size: 11px;
    font-weight: 600;
    text-align: center;
    color: var(--warn);
  }
  .mark.added,
  .mark.untracked {
    color: var(--ok);
  }
  .mark.deleted,
  .mark.conflicted {
    color: var(--danger);
  }
  /* The name gives way after the folder, but inside the row: beside its icon it never runs into the letter. */
  .file {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .common {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: 0 calc(var(--pad-panel) - var(--sp-1));
    margin: 0 calc(var(--sp-1) - var(--pad-panel));
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .common span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .folder {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  /* The hover slot: two 24 px actions and a 4 px gap, reserved even while
     hidden. Shown on hover, while the row has focus and on the selected row. */
  .slot {
    flex: none;
    display: flex;
    gap: var(--sp-1);
    width: calc(2 * var(--ctl-sm) + var(--sp-1));
    opacity: 0;
  }
  .row:hover .slot,
  .row:focus-within .slot,
  .row.selected .slot {
    opacity: 1;
  }
  @media (hover: none), (forced-colors: active) {
    .slot {
      opacity: 1;
    }
  }
  /* Targets of at least 24x24 px (WCAG 2.5.8). */
  .icon {
    flex: none;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    padding: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-2);
  }
  .icon:hover {
    color: var(--text);
    background: var(--s4);
  }
  .confirm {
    margin: 2px 0 var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
  }
  .confirm p {
    margin: 0 0 var(--sp-2);
    font-size: var(--fs-ui);
    overflow-wrap: anywhere;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
  .keys {
    margin: var(--sp-1) var(--sp-1) 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .empty {
    margin: 2px var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
