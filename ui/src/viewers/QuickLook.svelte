<script lang="ts">
// A file over the conversation (viewers/peek.svelte.ts): read-only, raised
// above the window like Quick Look. Space or Esc closes it, a click beside it
// too; "Open beside" moves it into the side. Focus goes back where it was.
// With several (what an agent looked at), ← and → or the arrows in its header
// page through them, "2 of 9" says where; a video plays in it.
// The sheet takes its file's size (owner picked variant A, 2026-12-09): text
// as tall as it is up to most of the window, a picture as large as it is; a
// list of pictures and a video get one steady stage, so the arrows at its
// sides stay put while it pages.
// Copy takes what it shows (⌘C too, unless words are selected), More the
// rest (LookActions.svelte); a press on a picture shows it at its actual
// size and back; the kind tile drags the project's file out to other apps.
import { tick } from "svelte";
import { showCode } from "../code/show";
import { highlightLines, type Segment } from "../editor/highlight/static";
import { languageFor } from "../editor/languages";
import { editorPrefs } from "../editor/prefs.svelte";
import { isApple } from "../keys/shortcut";
import { filesOut } from "../lib/files-out.svelte";
import { CoreError } from "../lib/transport";
import { openInDefaultApp } from "../menu/file-items";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import ImageView from "./ImageView.svelte";
import { type View, viewFor } from "./kind";
import Lines from "./Lines.svelte";
import LookActions from "./LookActions.svelte";
import { formatSize } from "./load";
import MarkdownView from "./MarkdownView.svelte";
import PatchView from "./PatchView.svelte";
import PdfView from "./PdfView.svelte";
import { type Peek, peeking, peekOutside, videoOf } from "./peek.svelte";
import TextLine from "./TextLine.svelte";
import VideoView from "./VideoView.svelte";

const { transport, workspace } = useOvra();

let dialog = $state<HTMLDialogElement>();
let content = $state<HTMLElement>();
let lines = $state<Lines<string>>();
let notice = $state("");
let actions = $state<LookActions>();
/** A picture at its actual size, scrolled, rather than fitting the window. */
let actual = $state(false);
/** The pointer is on a picture a press would resize. */
let zooms = $state(false);

const peek = $derived(peeking.shown);
/** A video plays in the look, wherever its link came from (round 13, 6A). */
const video = $derived(peek ? videoOf(peek, transport, workspace.project?.id ?? null) : undefined);
const name = $derived(peek ? peek.path.slice(peek.path.lastIndexOf("/") + 1) : "");
const folder = $derived(peek?.path.includes("/") ? peek.path.slice(0, peek.path.lastIndexOf("/")) : "");

/** Hands the shown file to its own app, when it has one to go to (a PDF the look cannot show). */
const openOwn = $derived.by(() => {
  const now = peek;
  if (now?.project) {
    const project = now.project;
    return () => void openInDefaultApp({ transport, project, fail: (m) => (notice = m) }, now.path);
  }
  const outside = now?.outside;
  return outside ? () => act(outside.open) : undefined;
});

let loaded = $state<{ view: View; size: number } | { error: string; missing?: true } | null>(null);
/** A link to a file the project does not have (an agent named one it never wrote): one plain line, nothing to open. */
const missing = $derived(loaded !== null && "missing" in loaded);
$effect(() => {
  const now = peek;
  loaded = null;
  notice = "";
  actual = false;
  if (!now || video) return;
  let live = true;
  now
    .read()
    .then((file) => {
      if (live) loaded = { view: viewFor(now.path, file.body), size: file.size };
    })
    .catch((err: unknown) => {
      if (!live) return;
      if (err instanceof CoreError && err.code === "not_found")
        loaded = { error: now.outside ? "This file is gone." : "This file is not in the project.", missing: true };
      else if (err instanceof CoreError && now.outside)
        loaded = { error: `Can't show this file: ${err.error.message}.` };
      else if (err instanceof CoreError) loaded = { error: `Could not read ${now.path}: ${err.error.message}` };
      else loaded = { error: `Not connected to Ovra's core, so ${now.path} cannot be read right now.` };
    });
  return () => {
    live = false;
  };
});

const textLines = $derived(
  loaded && "view" in loaded && loaded.view.kind === "text" ? loaded.view.text.split(/\r?\n/) : [],
);
let painted = $state.raw<{ lines: string[]; segments: Segment[][] } | null>(null);
$effect(() => {
  const all = textLines;
  const language = peek ? languageFor(peek.path) : null;
  let live = true;
  void highlightLines(language, all).then((segments) => {
    if (live) painted = segments && { lines: all, segments };
  });
  return () => {
    live = false;
  };
});
const rowHeight = $derived(editorPrefs.fontSize * 1.65);

const view = $derived(loaded && "view" in loaded ? loaded.view : null);
/** How the sheet takes its size: a steady stage while paging or playing, a picture's own size, or its text's height. */
const shape = $derived(
  video || view?.kind === "pdf" || (peeking.list.length > 1 && view?.kind === "image")
    ? "stage"
    : view?.kind === "image"
      ? "picture"
      : "text",
);
/** The file's kind beside its name. */
const glyph = $derived(
  video
    ? "play"
    : view?.kind === "image"
      ? "image"
      : view?.kind === "markdown"
        ? "text"
        : view?.kind === "patch"
          ? "changes"
          : "file",
);

// Opens as a modal dialog while there is a file, and remembers what had the focus to give it back.
let before: HTMLElement | null = null;
$effect(() => {
  const open = peek !== null;
  if (!dialog) return;
  if (open && !dialog.open) {
    before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.showModal();
  } else if (!open && dialog.open) {
    dialog.close();
  }
});

// Once the file is drawn, the keyboard scrolls it: focus on its text, on the linked line if there is one.
$effect(() => {
  if (!peek || (!loaded && !video)) return;
  const line = peek.line;
  void tick().then(() => {
    if (lines) {
      if (line) lines.scrollToIndex(Math.max(0, line - 4));
      lines.focus();
    } else content?.focus();
  });
});

function onclose(): void {
  peeking.close();
  const back = before;
  before = null;
  if (back?.isConnected) back.focus();
}

/**
 * Space closes, as in Quick Look, unless a control has the focus and takes
 * Space itself; ← and → go to the one before or after, as in Quick Look.
 */
function onkeydown(event: KeyboardEvent): void {
  if (copyKey(event)) return;
  if (event.shiftKey || event.altKey || event.ctrlKey || event.metaKey) return;
  const at = event.target as HTMLElement | null;
  if ((event.code === "ArrowLeft" || event.code === "ArrowRight") && peeking.list.length > 1) {
    // A video's own controls seek with the arrows; a text field moves its caret.
    if (at?.closest("input, textarea, select, video, [contenteditable]")) return;
    event.preventDefault();
    peeking.move(event.code === "ArrowLeft" ? -1 : 1);
    return;
  }
  if (event.code !== "Space") return;
  if (at?.closest("button, a[href], input, textarea, select, summary, video, [contenteditable]")) return;
  event.preventDefault();
  dialog?.close();
}

/**
 * ⌘C (Ctrl+C) copies the words selected in the file, else all it shows;
 * ⌥⌘C its path, as in the file tree. True when the key was one of these.
 */
function copyKey(event: KeyboardEvent): boolean {
  const mod = isApple() ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (event.code !== "KeyC" || !mod || event.shiftKey) return false;
  event.preventDefault();
  if (event.altKey) {
    actions?.copyPath();
    return true;
  }
  const selection = window.getSelection();
  const words = selection && content?.contains(selection.anchorNode) ? selection.toString() : "";
  if (words !== "") void navigator.clipboard?.writeText(words).catch(() => (notice = "Could not copy."));
  else actions?.copy();
  return true;
}

/** A press on the dimmed window around the file closes it; one on a picture larger than its room shows it at its actual size, and back. */
function onclick(event: MouseEvent): void {
  if (event.target === dialog) dialog?.close();
  else if (event.target instanceof HTMLImageElement && content?.contains(event.target) && canZoom(event.target))
    actual = !actual;
}

/** Whether `img` is shown smaller than it is (or at its actual size now), so a press changes its size. */
function canZoom(img: HTMLImageElement): boolean {
  return actual || img.naturalWidth > img.clientWidth + 1 || img.naturalHeight > img.clientHeight + 1;
}

/** The kind tile of the project's own file drags the file out to another app, where the app can. */
function ondragtile(event: PointerEvent): void {
  if (!peek?.project) return;
  filesOut.arm(
    event,
    transport,
    peek.project,
    [peek.path],
    () => {},
    (message) => (notice = message),
  );
}

/** Runs an Open or Show for a file outside the project; a refusal shows above the file. */
function act(run: () => Promise<unknown>): void {
  notice = "";
  run().catch((err: unknown) => {
    notice = err instanceof CoreError ? `${err.error.message}.` : "Not connected to Ovra's core.";
  });
}

/** A link inside a Markdown file: the project's file it points to, in the same place. */
function openLinked(path: string): void {
  // A link in a file outside the project resolves from that file's absolute path.
  if (peek?.outside) {
    peekOutside(transport, /^~?\//.test(path) ? path : `/${path}`, null);
    return;
  }
  const project = workspace.project?.id;
  if (!project) return;
  peeking.show({
    path,
    line: null,
    read: async () => (await transport.call({ method: "fs.read_file", params: { project, path } })).data,
    project,
    beside: () => {
      showCode(workspace, "files");
      workspace.openFile(path, "view");
    },
  } satisfies Peek);
}
</script>

<dialog
  class="quick-look {shape}"
  class:paging={peeking.list.length > 1}
  aria-labelledby="quick-look-title"
  data-testid="quick-look"
  bind:this={dialog}
  {onclose}
  {onkeydown}
  {onclick}
  data-page-keys="c"
>
  {#if peek}
    <header>
      {#if peek.project && transport.filesOut && !missing}
        <!-- Drag only, as a Mac window's title icon: the menu's Copy file does the same by keyboard. -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <span class="kind drags" aria-hidden="true" title="Drag the file to another app" onpointerdown={ondragtile}
          ><Icon name={glyph} small /></span
        >
      {:else}
        <span class="kind" aria-hidden="true"><Icon name={glyph} small /></span>
      {/if}
      <h2 id="quick-look-title"><span class="name">{name}</span>{#if folder}<span class="folder">{folder}</span>{/if}</h2>
      {#if peeking.list.length > 1}
        <span class="count" data-testid="quick-look-count">{peeking.at + 1} of {peeking.list.length}</span>
      {/if}
      {#if !missing && peek.beside}<button type="button" class="btn quiet" onclick={() => peeking.openBeside()}
          ><Icon name="panel-right" small />Open beside</button
        >{/if}
      {#if peek.outside && loaded && "view" in loaded}
        {@const outside = peek.outside}
        <button type="button" class="btn quiet" onclick={() => act(outside.open)}>Open</button>
      {/if}
      {#if !missing && loaded !== null || video}
        <LookActions
          bind:this={actions}
          {peek}
          view={video ? null : view}
          bind:actual
          onnotice={(message) => (notice = message)}
        />
      {/if}
      <button type="button" class="btn quiet icon" aria-label="Close" title="Close (Space)" onclick={() => dialog?.close()}
        ><Icon name="close" small /></button
      >
    </header>
    {#if peeking.list.length > 1}
      <button
        type="button"
        class="btn icon lg page before"
        aria-label="Previous"
        title="Previous (←)"
        disabled={peeking.at === 0}
        onclick={() => peeking.move(-1)}><Icon name="chevron-left" /></button
      >
      <button
        type="button"
        class="btn icon lg page after"
        aria-label="Next"
        title="Next (→)"
        disabled={peeking.at >= peeking.list.length - 1}
        onclick={() => peeking.move(1)}><Icon name="chevron-right" /></button
      >
    {/if}
    {#if notice}<p class="notice" role="status">{notice}</p>{/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="content"
      class:actual
      class:zooms
      onpointerover={(event) => (zooms = event.target instanceof HTMLImageElement && canZoom(event.target))}
      bind:this={content}
      tabindex="0"
      role="document"
      aria-label="{name}, read-only"
      style:height={view?.kind === "text" ? `calc(${textLines.length * rowHeight}px + var(--sp-3))` : null}
    >
      {#if video}
        <VideoView path={peek.path} read={video} />
      {:else if !loaded}
        <p class="note">Loading {peek.path}…</p>
      {:else if "error" in loaded}
        <p class="note" class:error={!missing} data-testid="quick-look-error">{loaded.error}</p>
      {:else if loaded.view.kind === "markdown"}
        <MarkdownView text={loaded.view.text} path={peek.path} open={openLinked} notify={(m) => (notice = m)} />
      {:else if loaded.view.kind === "image"}
        <ImageView src={loaded.view.src} path={peek.path} />
      {:else if loaded.view.kind === "pdf"}
        <PdfView base64={loaded.view.base64} path={peek.path} onopen={openOwn} />
      {:else if loaded.view.kind === "patch"}
        <PatchView text={loaded.view.text} />
      {:else if loaded.view.kind === "text"}
        <div class="code" style:--digits={String(textLines.length).length} style:--editor-font-size="{editorPrefs.fontSize}px">
          <Lines bind:this={lines} items={textLines} label="File text" testid="quick-look-text" {rowHeight} wrap={editorPrefs.wordWrap}>
            {#snippet row(line, i)}
              <TextLine
                {line}
                number={i + 1}
                linked={peek.line === i + 1}
                segments={painted?.lines === textLines ? painted.segments[i] : null}
              />
            {/snippet}
          </Lines>
        </div>
      {:else if loaded.view.kind === "binary"}
        <p class="note">Binary file ({loaded.view.mime}, {formatSize(loaded.size)}): not shown.</p>
      {:else}
        <p class="note">Too large to show ({formatSize(loaded.size)}).</p>
      {/if}
    </div>
  {/if}
</dialog>

<style>
  /* Raised well clear of the window under it (owner: floating panels must not
     blend into the background): one sheet, the strongest shadow with an edge,
     and the window around it dimmed and blurred. Its size follows its file
     (variant A, 2026-12-09): text up to the reading width and as tall as it
     is, a picture its own size, a stage while paging. */
  dialog {
    --look-room: calc(100vw - 2 * var(--sp-6));
    width: min(760px, var(--look-room));
    /* A modal dialog stretches between the window's top and bottom unless it fits its content. */
    height: fit-content;
    max-width: none;
    max-height: min(880px, calc(100vh - 2 * var(--sp-6)));
    padding: 0;
    color: var(--text);
    background: var(--s2);
    border: 0;
    border-radius: var(--r-xl);
    box-shadow: var(--shadow), 0 0 0 1px var(--separator);
    /* The arrows sit beside the sheet, outside it. */
    overflow: visible;
  }
  dialog.paging {
    /* Room for the arrows on both sides. */
    --look-room: calc(100vw - 2 * (var(--ctl-lg) + 2 * var(--sp-4)));
  }
  dialog.picture {
    width: fit-content;
    min-width: min(420px, var(--look-room));
    max-width: min(1040px, var(--look-room));
  }
  dialog.stage {
    width: min(1040px, var(--look-room));
    height: min(760px, calc(100vh - 2 * var(--sp-6)));
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
  }
  dialog::backdrop {
    background: var(--scrim);
    backdrop-filter: blur(3px);
    -webkit-backdrop-filter: blur(3px);
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    padding: var(--sp-3) var(--sp-3) var(--sp-2) var(--sp-4);
  }
  .kind {
    flex: none;
    display: grid;
    place-items: center;
    width: var(--ctl);
    height: var(--ctl);
    border-radius: var(--r-sm);
    background: var(--s3);
    color: var(--text-2);
  }
  h2 {
    flex: 1;
    min-width: 0;
    margin: 0 0 0 var(--sp-1);
    display: flex;
    flex-direction: column;
    font: var(--t-headline);
    white-space: nowrap;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .folder {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font: var(--t-caption);
    font-weight: 400;
    color: var(--text-2);
  }
  .count {
    color: var(--text-2);
    font-size: var(--fs-ui);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  /* Previous and Next: round, raised, at the middle of the sheet's sides. */
  .page {
    position: absolute;
    top: 50%;
    translate: 0 -50%;
    border-radius: var(--r-pill);
    background: var(--s2);
    box-shadow: var(--shadow), 0 0 0 1px var(--separator);
  }
  .page:hover:not(:disabled) {
    background: var(--s3);
  }
  .page:disabled {
    opacity: 0.5;
    background: var(--s2);
  }
  .before {
    right: calc(100% + var(--sp-4));
  }
  .after {
    left: calc(100% + var(--sp-4));
  }
  .notice {
    margin: 0;
    padding: var(--sp-1) var(--sp-5);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .content {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    outline: none;
    /* The sheet does not clip (its arrows sit outside), so its content keeps to its corners. */
    border-radius: 0 0 var(--r-xl) var(--r-xl);
  }
  .text .content {
    padding-bottom: var(--sp-3);
  }
  /* A picture its own size, up to the window; a stage fills the sheet. */
  .picture .content :global(.image) {
    height: auto;
  }
  .picture .content :global(.image img) {
    max-height: calc(100vh - 2 * var(--sp-6) - 7rem);
  }
  /* A press on a picture: its actual size, scrolled within the sheet, and back. */
  .content.zooms :global(.image img) {
    cursor: zoom-in;
  }
  .content.actual :global(.image) {
    width: max-content;
    min-width: 100%;
    height: auto;
    min-height: 100%;
  }
  .content.actual :global(.image img),
  .picture .content.actual :global(.image img) {
    max-width: none;
    max-height: none;
    cursor: zoom-out;
  }
  .drags {
    cursor: grab;
  }
  .note {
    margin: 0;
    padding: var(--sp-2) var(--sp-5) var(--sp-4);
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
    dialog,
    .page {
      border: 1px solid CanvasText;
    }
  }
</style>
