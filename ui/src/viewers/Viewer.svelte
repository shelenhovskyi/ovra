<script lang="ts">
// Shows workspace.openPath in view mode: markdown, images, diffs, plain text.
// The bar above the file has Edit, so it is always in sight; typing into the
// view says that it is read-only and how to edit. With code navigation on for
// the file's language, Mod+click on a word (or its menu) goes to its
// definition or lists its references: the file opens in Edit at that word.
import { toggle } from "../editor/commands";
import { pathEntries } from "../editor/context-menu";
import { highlightLines, type Segment } from "../editor/highlight/static";
import { languageFor } from "../editor/languages";
import type { LspAction } from "../editor/lsp/actions";
import { serverLanguageFor } from "../editor/lsp/server-languages";
import { forgetTabs, requestClose, tabs, unsavedText } from "../editor/open-files.svelte";
import { editorPrefs } from "../editor/prefs.svelte";
import { clearFacts, detectIndent, lineEndingOf, publishFacts } from "../editor/status.svelte";
import ExtScreen from "../extensions/ExtScreen.svelte";
import { choose, chosen, TEXT } from "../extensions/screen-choice";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import type { ExtViewer } from "../lib/protocol/ext";
import { CoreError } from "../lib/transport";
import { languageServers } from "../lsp/servers.svelte";
import { commandItem, isMenuKey, openContextMenu } from "../menu/context-menu.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import ImageView from "./ImageView.svelte";
import Lines from "./Lines.svelte";
import { formatSize, type Loaded, loadView, touches } from "./load";
import MarkdownView from "./MarkdownView.svelte";
import PatchView from "./PatchView.svelte";
import PdfView from "./PdfView.svelte";
import StartPanel from "./StartPanel.svelte";
import TextLine from "./TextLine.svelte";

const { transport, workspace } = useOvra();
const lsp = languageServers(transport);
/** Whether code navigation is on for the open file: its language's server may start in a trusted project. */
const navigable = $derived.by(() => {
  const language = workspace.openPath ? serverLanguageFor(workspace.openPath) : null;
  return !!language && lsp.on.has(language) && lsp.status?.trusted === true;
});
const editKeys = formatShortcut(liveKeys("Alt+Mod+E", inBrowserTab()), isApple());

/** The editor's text size and line height (1.65, editor/theme.ts). */
const fontSize = $derived(editorPrefs.fontSize);
const rowHeight = $derived(fontSize * 1.65);

let loaded = $state<Loaded | null>(null);
// Unsaved editor text wins over the file on disk, so the preview matches what will be saved.
let unsaved = $derived(
  workspace.project && workspace.openPath ? unsavedText(workspace.project.id, workspace.openPath) : null,
);
let shown = $derived.by(() => {
  if (!loaded || !("view" in loaded)) return loaded;
  const { view } = loaded;
  const textual = view.kind === "markdown" || view.kind === "patch" || view.kind === "text";
  return unsaved !== null && textual ? { ...loaded, view: { ...view, text: unsaved } } : loaded;
});
const textLines = $derived(
  shown && "view" in shown && shown.view.kind === "text" ? shown.view.text.split(/\r?\n/) : [],
);
/** Highlighted `textLines`, once the worker has answered for them. */
let painted = $state.raw<{ lines: string[]; segments: Segment[][] } | null>(null);
$effect(() => {
  const lines = textLines;
  const language = workspace.openPath ? languageFor(workspace.openPath) : null;
  let live = true;
  void highlightLines(language, lines).then((segments) => {
    if (live) painted = segments && { lines, segments };
  });
  return () => {
    live = false;
  };
});
// A file of a language with a server: the status bar may offer to install a missing one.
$effect(() => {
  const view = shown && "view" in shown ? shown.view : null;
  const language = workspace.openPath ? serverLanguageFor(workspace.openPath) : null;
  if (view?.kind === "text" && language) lsp.needServer(language);
});
// Plain text tells the status bar its language, indentation and line endings; no cursor here.
const facts = {};
$effect(() => {
  const view = shown && "view" in shown ? shown.view : null;
  const path = workspace.openPath;
  // With two editor groups, the focused one's file speaks for the status bar.
  if (view?.kind !== "text" || !path || !workspace.focused) return;
  publishFacts(facts, {
    cursor: null,
    language: languageFor(path)?.name ?? "Plain text",
    // What Edit would insert (editor/buffers.svelte.ts): the file's own indentation, else the preferences.
    indent: detectIndent(textLines, editorPrefs.insertSpaces ? `Spaces: ${editorPrefs.tabSize}` : "Tab"),
    lineEnding: lineEndingOf(view.text),
  });
  return () => clearFacts(facts);
});
let notice = $state("");

/** Extensions' screens for the open file; only where the app can show them. */
let viewers = $state<ExtViewer[]>([]);
/** Bumped when the person picks in the switch, so `screen` reads the choice again. */
let picked = $state(0);
$effect(() => {
  const project = workspace.project?.id;
  const path = workspace.openPath;
  viewers = [];
  if (!transport.screens || !project || !path) return;
  let live = true;
  const load = () =>
    void transport
      .call({ method: "ext.viewers", params: { project, path } })
      .then((reply) => {
        if (live) viewers = reply.data;
      })
      .catch(() => {
        if (live) viewers = [];
      });
  load();
  const off = transport.onEvent((event) => {
    if (event.type === "ext.changed") load();
  });
  return () => {
    live = false;
    off();
  };
});
/** A text file read: the one kind a screen shows, and the switch offers. */
const textual = $derived(!!loaded && "view" in loaded && ["markdown", "patch", "text"].includes(loaded.view.kind));
const screen = $derived.by(() => {
  void picked;
  const path = workspace.openPath;
  return path && textual ? chosen(path, viewers) : null;
});

function pick(choice: string): void {
  if (workspace.openPath) choose(workspace.openPath, choice);
  picked++;
}

/** The screen's new text of its file: an edit of the file's buffer the person can undo and saves as any edit. */
async function screenChanged(project: string, path: string, text: string): Promise<void> {
  const current = tabs.current;
  if (current?.project !== project) return;
  const buffer = current.buffers.open(path);
  await buffer.loaded;
  const doc = buffer.doc;
  if (!doc || doc.toString() === text) return;
  buffer.edit({ changes: { from: 0, to: doc.length, insert: text }, userEvent: "input.screen" });
}

let root = $state<HTMLElement | null>(null);
let content = $state<HTMLElement | null>(null);
// Whether keyboard focus was in the viewer, so it can follow to the next file
// (the focused link or button is gone once the content changes).
let hadFocus = false;

$effect(() => {
  const project = workspace.project?.id;
  const path = workspace.openPath;
  loaded = null;
  notice = "";
  if (!project || !path) return;
  let latest = 0;
  // Shown once and gone since (an agent, git or another app deleted it): its tab closes by itself, as
  // after Move to Trash, unless the editor holds unsaved text for it.
  let wasThere = false;
  const load = () => {
    const seq = ++latest;
    void loadView(transport, project, path).then((result) => {
      if (seq !== latest) return;
      if ("view" in result) wasThere = true;
      else if (result.missing && wasThere && unsavedText(project, path) === null) {
        forgetTabs(workspace, [path]);
        if (workspace.openPath !== path) return;
      }
      loaded = result;
    });
  };
  load();
  const off = transport.onEvent((event) => {
    if (touches(event, project, path)) load();
  });
  return () => {
    latest = -1;
    off();
  };
});

$effect(() => {
  if (!loaded || !content || !hadFocus) return;
  const active = document.activeElement;
  if (active === null || active === document.body || !root?.contains(active)) {
    const target = content.querySelector<HTMLElement>("[tabindex='0']") ?? content;
    target.focus();
  }
});

/** A tab whose file is not there: it offers Close tab, not Edit. */
const missing = $derived(!!loaded && "error" in loaded && loaded.missing === true);
/** Text kinds open in the editor; images and files too big or binary do not. */
const editable = $derived(
  !loaded || ("error" in loaded ? !missing : ["markdown", "patch", "text"].includes(loaded.view.kind)),
);

/**
 * Mod+A in the view selects the file's text alone: the browser's own Select all, with focus on this
 * non-editable area, takes the whole window (the Files title, the panels beside it).
 */
function selectAll(event: KeyboardEvent): boolean {
  if (event.code !== "KeyA" || event.altKey || event.shiftKey || !(isApple() ? event.metaKey : event.ctrlKey))
    return false;
  if (event.target instanceof HTMLElement && event.target.closest("input, textarea, select, [contenteditable]"))
    return false;
  if (!content) return false;
  event.preventDefault();
  window.getSelection()?.selectAllChildren(content);
  return true;
}

/** A printable key typed into the read-only view: say so instead of dropping it. */
function ontyping(event: KeyboardEvent): void {
  if (event.key.length !== 1 || event.key === " " || event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.target instanceof HTMLElement && event.target.closest("input, textarea, select, [contenteditable]")) return;
  notice = editable
    ? `This is a read-only view. Press Edit (${editKeys}) to change this file.`
    : "This file cannot be edited here.";
}

/**
 * Copy, Select all, Find and Go to line (in Edit, as the editor's own menu
 * has them) and the file's path; Shift+F10 or the ContextMenu key open it too.
 */
function openMenu(event: MouseEvent | KeyboardEvent): void {
  const path = workspace.openPath;
  const area = content;
  if (!path || !area) return;
  const text = window.getSelection()?.toString() ?? "";
  const board = navigator.clipboard;
  const spot = navigable && event instanceof MouseEvent ? spotAt(event.clientX, event.clientY) : null;
  openContextMenu(event, [
    spot && { label: "Go to definition", keys: "F12", run: () => navigate(spot, "definition") },
    spot && { label: "Find references", keys: "Shift+F12", run: () => navigate(spot, "references") },
    spot && "separator",
    board && text !== "" && { label: "Copy", keys: "Mod+C", run: () => board.writeText(text) },
    { label: "Select all", keys: "Mod+A", run: () => window.getSelection()?.selectAllChildren(area) },
    "separator",
    editable && commandItem("editor.find", "Find"),
    editable && commandItem("editor.go_to_line", "Go to line"),
    "separator",
    ...pathEntries(workspace.project?.root ?? null, path),
  ]);
}

/** The line and column of the file text under a point of the screen, or null off the text. */
function spotAt(x: number, y: number): { line: number; from: number } | null {
  const caret = caretAt(x, y);
  const text = (caret?.node instanceof Element ? caret.node : caret?.node.parentElement)?.closest<HTMLElement>(
    "[data-line] .text",
  );
  const line = Number(text?.parentElement?.dataset.line);
  if (!caret || !text || !Number.isInteger(line)) return null;
  const before = document.createRange();
  before.setStart(text, 0);
  before.setEnd(caret.node, caret.offset);
  return { line, from: before.toString().length };
}

/** The text position under a point: WebKit has `caretRangeFromPoint`, others `caretPositionFromPoint`. */
function caretAt(x: number, y: number): { node: Node; offset: number } | null {
  const position = document.caretPositionFromPoint?.(x, y);
  if (position) return { node: position.offsetNode, offset: position.offset };
  const range = document.caretRangeFromPoint?.(x, y);
  return range ? { node: range.startContainer, offset: range.startOffset } : null;
}

/** Opens the file in Edit at `spot` and runs `action` there once its language server is connected. */
async function navigate(spot: { line: number; from: number }, action: LspAction): Promise<void> {
  const path = workspace.openPath;
  const lspClients = tabs.current?.lsp;
  if (!path || !lspClients) return;
  workspace.openFile(path, "edit", { line: spot.line, from: spot.from, to: spot.from });
  await lspClients.actionAt(path, spot, action);
}

/** Mod+click on a word goes to its definition, as in the editor. */
function onclick(event: MouseEvent): void {
  if (!navigable || event.button !== 0 || !(isApple() ? event.metaKey : event.ctrlKey)) return;
  const spot = spotAt(event.clientX, event.clientY);
  if (!spot) return;
  event.preventDefault();
  void navigate(spot, "definition");
}

async function openExternal() {
  const project = workspace.project?.id;
  const path = workspace.openPath;
  if (!project || !path) return;
  try {
    await transport.call({ method: "open.external", params: { project, path, line: null } });
    notice = `Opened ${path} in its default app.`;
  } catch (err) {
    // The core says why, for example that the file could run as a program.
    const why = err instanceof CoreError ? `: ${err.error.message}` : "";
    notice = `Could not open ${path} in another app${why}.`;
  }
}
</script>

<div
  class="viewer"
  data-panel="Viewer"
  bind:this={root}
  onfocusin={() => (hadFocus = true)}
  onfocusout={(event) => {
    if (event.relatedTarget instanceof Node && !root?.contains(event.relatedTarget)) hadFocus = false;
  }}
>
  {#if !workspace.project}
    <p class="note">Open a project to see its files here.</p>
  {:else if !workspace.openPath}
    <!-- A short place (the side with its terminal open) scrolls the start steps; nothing covers them. -->
    <div class="start"><StartPanel /></div>
  {:else}
    <div class="bar">
      <!-- The tab names the file: the path says more only for a file in a folder. -->
      <span class="path" title={workspace.openPath}>{workspace.openPath.includes("/") ? workspace.openPath : ""}</span>
      {#if viewers.length > 0 && textual}
        <div class="seg" role="radiogroup" aria-label="Show as">
          {#each viewers as viewer (viewer.ext)}
            <button
              type="button"
              role="radio"
              aria-checked={screen?.ext === viewer.ext}
              onclick={() => pick(viewer.ext)}>{viewer.title}</button
            >
          {/each}
          <button type="button" role="radio" aria-checked={!screen} onclick={() => pick(TEXT)}>Text</button>
        </div>
      {/if}
      {#if missing}
        <button
          type="button"
          class="btn sm"
          data-testid="close-missing"
          onclick={() => workspace.openPath && requestClose(workspace, workspace.openPath)}>Close tab</button
        >
      {:else if editable}
        <button
          type="button"
          class="btn sm edit"
          aria-keyshortcuts={isApple() ? "Alt+Meta+E" : "Control+Alt+E"}
          title="Edit this file ({editKeys})"
          onclick={() => toggle(workspace)}>Edit</button
        >
      {/if}
      {#if loaded && "view" in loaded && loaded.view.kind !== "binary" && loaded.view.kind !== "too_large"}
        <button
          type="button"
          class="btn quiet sm icon"
          aria-label="Open in default app"
          title="Open in default app"
          onclick={openExternal}><Icon name="external" small /></button
        >
      {/if}
    </div>
    <p class="notice" role="status">{notice}</p>
    <!-- A scroll area; the key handler only explains why typing does nothing. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="content"
      bind:this={content}
      tabindex="-1"
      data-page-keys="a"
      onkeydown={(event) => (isMenuKey(event) ? openMenu(event) : selectAll(event) || ontyping(event))}
      oncontextmenu={openMenu}
      {onclick}
    >
      {#if unsaved !== null}
        <p class="note unsaved" data-testid="unsaved-preview">Showing unsaved changes from the editor.</p>
      {/if}
      {#if screen && workspace.project && workspace.openPath}
        {@const project = workspace.project.id}
        {@const path = workspace.openPath}
        <ExtScreen
          {project}
          {path}
          ext={screen.ext}
          unsaved={() => unsavedText(project, path)}
          disk={loaded && "view" in loaded && "text" in loaded.view ? loaded.view.text : null}
          onchanged={(text) => void screenChanged(project, path, text)}
          onclosed={() => (viewers = viewers.filter((v) => v.ext !== screen?.ext))}
        />
      {:else if !shown}
        <p class="note">Loading {workspace.openPath}…</p>
      {:else if "error" in shown}
        <p class="note error">{shown.error}</p>
      {:else if shown.view.kind === "markdown"}
        <MarkdownView
          text={shown.view.text}
          path={workspace.openPath}
          open={(path) => workspace.openFile(path)}
          notify={(message) => (notice = message)}
        />
      {:else if shown.view.kind === "image"}
        <ImageView src={shown.view.src} path={workspace.openPath} />
      {:else if shown.view.kind === "pdf"}
        <PdfView base64={shown.view.base64} path={workspace.openPath ?? ""} onopen={openExternal} />
      {:else if shown.view.kind === "patch"}
        <PatchView text={shown.view.text} />
      {:else if shown.view.kind === "text"}
        <!-- Line height, gutter and padding match the editor's, so View and Edit line up. -->
        <div class="code" style:--digits={String(textLines.length).length} style:--editor-font-size="{fontSize}px">
          <Lines items={textLines} label="File text" testid="text-view" {rowHeight} wrap={editorPrefs.wordWrap}>
            {#snippet row(line, i)}
              <TextLine {line} number={i + 1} segments={painted?.lines === textLines ? painted.segments[i] : null} />
            {/snippet}
          </Lines>
        </div>
      {:else if shown.view.kind === "binary"}
        <p class="note">
          Binary file ({shown.view.mime}, {formatSize(shown.size)}): not shown.
          <button class="btn sm" type="button" onclick={openExternal}>Open in default app</button>
        </p>
      {:else}
        <p class="note">
          Too large to show ({formatSize(shown.size)}).
          <button class="btn sm" type="button" onclick={openExternal}>Open in default app</button>
        </p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .viewer {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--s2);
    container-type: inline-size;
  }
  .start {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-1) var(--sp-3) var(--sp-1) var(--sp-4);
    font-size: var(--fs-ui);
  }
  .path {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    color: var(--text-2);
  }
  .notice {
    margin: 0;
    padding: 0 var(--sp-4) var(--sp-1);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .notice:empty {
    display: none;
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow: auto;
    outline: none;
  }
  .note {
    padding: var(--sp-3) var(--sp-4);
    margin: 0;
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  .code {
    height: 100%;
  }
  .code :global(.viewport) {
    padding-top: var(--sp-1);
    font-size: var(--editor-font-size, 13.5px);
  }
  @media (forced-colors: active) {
    button {
      border-color: ButtonText;
    }
  }
</style>
