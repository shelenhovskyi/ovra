<script lang="ts">
// A file over the conversation (viewers/peek.svelte.ts): read-only, raised
// above the window like Quick Look. Space or Esc closes it, a click beside it
// too; "Open beside" moves it into the side. Focus goes back where it was.
// With several (what an agent looked at), ← and → or the arrows in its header
// page through them, "2 of 9" says where; a video plays in it.
import { tick } from "svelte";
import { showCode } from "../code/show";
import { highlightLines, type Segment } from "../editor/highlight/static";
import { languageFor } from "../editor/languages";
import { editorPrefs } from "../editor/prefs.svelte";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { revealLabel } from "../tree/ops";
import ImageView from "./ImageView.svelte";
import { type View, viewFor } from "./kind";
import Lines from "./Lines.svelte";
import { formatSize } from "./load";
import MarkdownView from "./MarkdownView.svelte";
import PatchView from "./PatchView.svelte";
import { type Peek, peeking, peekOutside } from "./peek.svelte";
import TextLine from "./TextLine.svelte";
import VideoView from "./VideoView.svelte";

const { transport, workspace } = useOvra();

let dialog = $state<HTMLDialogElement>();
let content = $state<HTMLElement>();
let lines = $state<Lines<string>>();
let notice = $state("");

const peek = $derived(peeking.shown);
const name = $derived(peek ? peek.path.slice(peek.path.lastIndexOf("/") + 1) : "");
const folder = $derived(peek?.path.includes("/") ? peek.path.slice(0, peek.path.lastIndexOf("/")) : "");

let loaded = $state<{ view: View; size: number } | { error: string; missing?: true } | null>(null);
/** A link to a file the project does not have (an agent named one it never wrote): one plain line, nothing to open. */
const missing = $derived(loaded !== null && "missing" in loaded);
$effect(() => {
  const now = peek;
  loaded = null;
  notice = "";
  if (!now || now.video) return;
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
  if (!peek || (!loaded && !peek.video)) return;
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

/** A press on the dimmed window around the file closes it. */
function onclick(event: MouseEvent): void {
  if (event.target === dialog) dialog?.close();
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
    peekOutside(transport, path.startsWith("/") ? path : `/${path}`, null);
    return;
  }
  const project = workspace.project?.id;
  if (!project) return;
  peeking.show({
    path,
    line: null,
    read: async () => (await transport.call({ method: "fs.read_file", params: { project, path } })).data,
    beside: () => {
      showCode(workspace, "files");
      workspace.openFile(path, "view");
    },
  } satisfies Peek);
}
</script>

<dialog
  class="quick-look"
  class:missing
  aria-labelledby="quick-look-title"
  data-testid="quick-look"
  bind:this={dialog}
  {onclose}
  {onkeydown}
  {onclick}
>
  {#if peek}
    <header>
      <h2 id="quick-look-title"><span class="name">{name}</span>{#if folder}<span class="folder">{folder}</span>{/if}</h2>
      {#if peeking.list.length > 1}
        <span class="count" data-testid="quick-look-count">{peeking.at + 1} of {peeking.list.length}</span>
        <button
          type="button"
          class="btn icon quiet sm"
          aria-label="Previous"
          title="Previous (←)"
          disabled={peeking.at === 0}
          onclick={() => peeking.move(-1)}><Icon name="chevron-left" small /></button
        >
        <button
          type="button"
          class="btn icon quiet sm"
          aria-label="Next"
          title="Next (→)"
          disabled={peeking.at >= peeking.list.length - 1}
          onclick={() => peeking.move(1)}><Icon name="chevron-right" small /></button
        >
      {/if}
      {#if !missing && peek.beside}<button type="button" class="btn sm" onclick={() => peeking.openBeside()}>Open beside</button>{/if}
      {#if peek.outside && loaded && "view" in loaded}
        {@const outside = peek.outside}
        <button type="button" class="btn sm" onclick={() => act(outside.open)}>Open</button>
        <button type="button" class="btn sm" onclick={() => act(outside.reveal)}>{revealLabel()}</button>
      {/if}
      <button type="button" class="btn quiet sm icon" aria-label="Close" title="Close (Space)" onclick={() => dialog?.close()}
        ><Icon name="close" small /></button
      >
    </header>
    {#if notice}<p class="notice" role="status">{notice}</p>{/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="content" bind:this={content} tabindex="0" role="document" aria-label="{name}, read-only">
      {#if peek.video}
        <VideoView path={peek.path} read={peek.video} />
      {:else if !loaded}
        <p class="note">Loading {peek.path}…</p>
      {:else if "error" in loaded}
        <p class="note" class:error={!missing} data-testid="quick-look-error">{loaded.error}</p>
      {:else if loaded.view.kind === "markdown"}
        <MarkdownView text={loaded.view.text} path={peek.path} open={openLinked} notify={(m) => (notice = m)} />
      {:else if loaded.view.kind === "image"}
        <ImageView src={loaded.view.src} path={peek.path} />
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
     blend into the background): the editor's sheet, the strongest shadow and
     a dimmed window around it. */
  dialog {
    width: min(880px, calc(100vw - 2 * var(--sp-6)));
    height: min(820px, calc(100vh - 2 * var(--sp-6)));
    max-width: none;
    max-height: none;
    padding: 0;
    color: var(--text);
    background: var(--s2);
    border: 0;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow);
    overflow: hidden;
  }
  dialog.missing {
    height: auto;
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
  }
  dialog::backdrop {
    background: var(--scrim);
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    padding: var(--sp-2) var(--sp-3) var(--sp-2) var(--sp-5);
    background: var(--s1);
  }
  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    font-weight: 600;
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
    font-weight: 400;
    color: var(--text-2);
  }
  .count {
    color: var(--text-2);
    font-size: var(--fs-ui);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .notice {
    margin: 0;
    padding: var(--sp-1) var(--sp-5);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow: auto;
    outline: none;
  }
  .note {
    margin: 0;
    padding: var(--sp-3) var(--sp-5);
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
    dialog {
      border: 1px solid CanvasText;
    }
  }
</style>
