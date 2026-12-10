<script lang="ts">
// One file's git diff in the main area, unstaged (index to working tree) or
// staged (HEAD to index), with "Stage hunk" or "Unstage hunk" on each hunk of
// a modified file. It reloads when the panel's model sees a change, so the
// panel's calls, this view's calls and `fs.git_changed` all keep it current.
// It is the selected tab while it shows: Escape and the close-tab shortcut
// close it, next / previous tab go to the file tabs, and closing puts focus
// back on the panel row it was opened from.
import { tick, untrack } from "svelte";
import { highlightLines, type Segment } from "../editor/highlight/static";
import { languageFor } from "../editor/languages";
import { focusMain, show, tabs } from "../editor/open-files.svelte";
import { listCommands } from "../keys/commands";
import { inBrowserTab, isApple, liveKeys, matchesShortcut, parseShortcut } from "../keys/shortcut";
import type { FileDiff, Hunk } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { GitDiffTarget } from "../shell/workspace.svelte";
import { columns } from "../viewers/lines";
import { diffLayout, SIDE_MIN_PX, type SideRow, sideRows, watchWidth } from "../viewers/side-by-side.svelte";
import { drawnLines, type Span, WINDOW_FROM, windowSpans } from "./diff-window";
import { focusDiffRow } from "./focus";
import { gitModel, message, showsStaging } from "./model.svelte";
import { openFromGit } from "./open";

let { target }: { target: GitDiffTarget } = $props();
const { transport, workspace } = useOvra();

/** Diff lines rendered at first and added by "Show more". */
const PAGE = 2000;

const model = $derived(gitModel(target.project));
const which = $derived(`${target.path}\n${target.staged}\n`);
const key = $derived(`${which}${model?.version ?? 0}`);
let loaded = $state<{ key: string; data: FileDiff | null; error: string | null } | null>(null);
let shownLines = $state(PAGE);
let announcement = $state("");
let heading = $state<HTMLElement>();
let view = $state<HTMLElement>();
/** The hunk whose button was pressed, to keep focus there once the diff reloads. */
let refocus: number | null = null;
/** This file and side had changes since it was chosen, and so may run out of them. */
let hadHunks = false;
/** The side switched by itself: focus stays where the person works. */
let followed = false;
/** The file had staged changes when last seen in the status. */
let wasStaged = $state(false);

/** The diff shown: the latest load of this file and side; an older one stays up while it reloads. */
const shown = $derived(loaded?.key.startsWith(which) ? loaded : null);
const file = $derived(
  model?.state.kind === "ready" ? model.state.status.files.find((f) => f.path === target.path) : undefined,
);
const change = $derived(target.staged ? file?.staged : file?.unstaged);
/** Without staging in the panel, the diff is the changes since the last commit: no staging words. */
const staging = $derived(model?.state.kind === "ready" && showsStaging(model.state.status, model.choosing));
const hunks = $derived(shown?.data?.hunks ?? []);
/** Hunks cannot be staged one by one: the whole file goes at once. */
const wholeFile = $derived.by(() => {
  const data = shown?.data;
  if (!data || data.binary || hunks.length === 0) return false;
  return data.truncated || change !== "modified";
});
/**
 * Why, said only where it is not plain: a new file's row already stages it whole, and without
 * staging in the panel there is nothing to stage by hunk.
 */
const noHunks = $derived(
  wholeFile && staging && shown?.data?.truncated
    ? "This diff is too long to stage by hunk: stage the whole file from the Git panel."
    : wholeFile && staging && change !== "untracked"
      ? "Hunks of an added, deleted or renamed file go with the whole file."
      : null,
);
/** Hunks rendered: all whose first line is within `shownLines`. */
const visible = $derived.by(() => {
  const out: Hunk[] = [];
  let lines = 0;
  for (const hunk of hunks) {
    if (lines >= shownLines) break;
    out.push(hunk);
    lines += hunk.lines.length;
  }
  return out;
});
/** The rendered hunks' lines, numbered. */
const hunkLines = $derived(visible.map(numbered));
/** The pane's width: side by side needs room for two columns. */
let width = $state(0);
/** Side by side, each hunk's lines paired into rows (old | new); null inline. */
const rows = $derived(diffLayout.fits(width) ? hunkLines.map(sideRows) : null);
/** Syntax colour of `hunkLines`, all hunks highlighted as one text once the worker answers. */
let painted = $state.raw<{ lines: Line[][]; segments: Segment[][][] } | null>(null);
$effect(() => {
  const lines = hunkLines;
  let live = true;
  const texts = lines.flatMap((hunk) => hunk.map((line) => (line.kind === "note" ? "" : line.text)));
  void highlightLines(languageFor(target.path), texts).then((flat) => {
    if (!live) return;
    let at = 0;
    const segments = lines.map((hunk) => {
      at += hunk.length;
      return flat?.slice(at - hunk.length, at) ?? [];
    });
    painted = flat && { lines, segments };
  });
  return () => {
    live = false;
  };
});

// Windowing (diff-window.ts): a long diff draws only the lines near the screen.
let scroller = $state<HTMLElement>();
let viewHeight = $state(0);
/** The scroll position the drawn lines were picked for; it moves in steps of a few lines. */
let pickedAt = $state(0);
/** Where each hunk's lines start in the scroller's content, once laid out. */
let tops = $state.raw<number[] | null>(null);
/** One line's height: null before layout, 0 where nothing lays out. */
let rowPx = $state<number | null>(null);
/** The ends of a selection in the diff, kept drawn so the selection holds while it scrolls. */
let pinned = $state.raw<{ hunk: number; line: number }[]>([]);
/** Rows drawn per hunk: its lines inline, its pairs side by side. */
const counts = $derived(rows ? rows.map((pairs) => pairs.length) : hunkLines.map((lines) => lines.length));
/** Where each hunk's lines start in the diff as a whole. */
const starts = $derived.by(() => {
  let at = 0;
  return counts.map((n) => {
    const start = at;
    at += n;
    return start;
  });
});
const windowed = $derived(counts.reduce((sum, n) => sum + n, 0) > WINDOW_FROM);
const spans = $derived(windowSpans(counts, tops, rowPx, pickedAt, viewHeight));
const drawn = $derived(
  spans.map((span: Span, i) =>
    drawnLines(
      span,
      pinned.filter((p) => p.hunk === i).map((p) => p.line),
    ),
  ),
);
/** The widest line in columns: drawn lines are placed, so they do not stretch the diff themselves. */
const widest = $derived(
  windowed || rows
    ? hunkLines.reduce((most, lines) => lines.reduce((m, line) => Math.max(m, columns(line.text)), most), 0)
    : 0,
);

/** A span of `cls` holding `text` (set as text, never as HTML). */
function span(cls: string, text: string, hidden = true): HTMLSpanElement {
  const el = document.createElement("span");
  el.className = cls;
  el.textContent = text;
  if (hidden) el.setAttribute("aria-hidden", "true");
  return el;
}

/**
 * Fills one diff line: its two numbers, what a screen reader says first, its
 * sign and its code, coloured once highlighted. Built with the DOM rather
 * than a component per part: a long diff draws lines every few scrolled
 * frames, and this is several times cheaper.
 */
function drawLine(line: Line, segments: readonly Segment[] | null | undefined) {
  return (node: HTMLElement): void => {
    const code = span("text", "", false);
    if (segments) code.replaceChildren(...segments.map(({ text, cls }) => (cls ? span(cls, text, false) : text)));
    else code.textContent = line.text;
    node.replaceChildren(
      span("num", String(line.old ?? "")),
      span("num", String(line.new ?? "")),
      ...(line.said ? [span("visually-hidden said", line.said, false)] : []),
      span("sign", line.sign),
      code,
    );
  };
}

/** Fills one side of a side-by-side row: the line's number on that side, its sign and code; nothing for a gap. */
function drawHalf(line: Line | null, side: "old" | "new", segments: readonly Segment[] | null | undefined) {
  return (node: HTMLElement): void => {
    if (!line) {
      node.replaceChildren();
      return;
    }
    const code = span("text", "", false);
    if (segments) code.replaceChildren(...segments.map(({ text, cls }) => (cls ? span(cls, text, false) : text)));
    else code.textContent = line.text;
    node.replaceChildren(
      span("num", String((side === "old" ? line.old : line.new) ?? "")),
      ...(line.said ? [span("visually-hidden said", line.said, false)] : []),
      span("sign", line.sign),
      code,
    );
  };
}

/** Notes where the hunks' lines are, once laid out. */
function measure(): void {
  const el = scroller;
  if (!el || !windowed) return;
  const boxes = [...el.querySelectorAll<HTMLElement>(".lines")];
  const k = counts.findIndex((n) => n > 0);
  const box = boxes[k];
  if (!box || boxes.length !== counts.length) return;
  const height = box.getBoundingClientRect().height;
  if (height === 0) {
    rowPx = 0;
    return;
  }
  const base = el.getBoundingClientRect().top - el.scrollTop;
  tops = boxes.map((b) => b.getBoundingClientRect().top - base);
  rowPx = height / (counts[k] ?? 1);
  viewHeight = el.clientHeight;
  pickedAt = el.scrollTop;
}
$effect(() => {
  void [hunkLines, windowed];
  void tick().then(measure);
});
// The pane changes size with the window and the side's width.
$effect(() => {
  const el = scroller;
  if (!el || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => measure());
  observer.observe(el);
  return () => observer.disconnect();
});

function onscroll(): void {
  const el = scroller;
  if (!el || !rowPx) return;
  if (Math.abs(el.scrollTop - pickedAt) >= rowPx * 3) pickedAt = el.scrollTop;
}

/** The diff line `node` is in, or null. */
function rowOf(node: Node | null): HTMLElement | null {
  const el = node instanceof Element ? node : (node?.parentElement ?? null);
  const row = el?.closest<HTMLElement>("[data-at]") ?? null;
  return row && scroller?.contains(row) ? row : null;
}
const place = (row: HTMLElement) => ({ hunk: Number(row.dataset.hunk), line: Number(row.dataset.line) });

$effect(() => {
  if (!windowed) return;
  const onchange = (): void => {
    const selection = document.getSelection();
    const ends =
      selection && !selection.isCollapsed
        ? [selection.anchorNode, selection.focusNode]
            .map(rowOf)
            .filter((r) => r !== null)
            .map(place)
        : [];
    const same =
      ends.length === pinned.length && ends.every((e, k) => e.hunk === pinned[k]?.hunk && e.line === pinned[k]?.line);
    if (!same) pinned = ends;
  };
  document.addEventListener("selectionchange", onchange);
  return () => document.removeEventListener("selectionchange", onchange);
});

/** How many characters of `row`'s code come before `node`/`offset`, or null when that is outside its code. */
function codeOffset(row: HTMLElement, node: Node, offset: number): number | null {
  const code = row.querySelector(".text");
  if (!code?.contains(node)) return null;
  const before = document.createRange();
  before.setStart(code, 0);
  before.setEnd(node, offset);
  return before.toString().length;
}

/** A selection over lines not drawn: copy them from the diff itself, code only. */
function oncopy(event: ClipboardEvent): void {
  const selection = document.getSelection();
  if (!windowed || rows || !scroller || !selection || selection.rangeCount === 0 || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const [first, last] = [rowOf(range.startContainer), rowOf(range.endContainer)];
  if (!first || !last) return;
  const [from, to] = [Number(first.dataset.at), Number(last.dataset.at)];
  const shown = [...scroller.querySelectorAll<HTMLElement>("[data-at]")].filter((row) => {
    const at = Number(row.dataset.at);
    return at >= from && at <= to;
  });
  if (shown.length === to - from + 1) return;
  const texts = hunkLines
    .flat()
    .slice(from, to + 1)
    .map((line) => line.text);
  const end = codeOffset(last, range.endContainer, range.endOffset);
  if (end !== null) texts[texts.length - 1] = (texts.at(-1) ?? "").slice(0, end);
  const start = codeOffset(first, range.startContainer, range.startOffset);
  if (start !== null) texts[0] = (texts[0] ?? "").slice(start);
  event.preventDefault();
  event.clipboardData?.setData("text/plain", texts.join("\n"));
}

const hiddenLines = $derived(hunks.slice(visible.length).reduce((sum, h) => sum + h.lines.length, 0));

$effect(() => {
  const [mine, file] = [key, which];
  const { project, path, staged } = target;
  let live = true;
  transport.call({ method: "git.diff", params: { project, path, staged } }).then(
    (reply) => {
      // The same diff again (a change elsewhere in the project): the lines stay as drawn, so a
      // selection in them and the scroll hold while agents work.
      const same =
        loaded?.key.startsWith(file) &&
        loaded.error === null &&
        JSON.stringify($state.snapshot(loaded.data)) === JSON.stringify(reply.data);
      if (live && !same) loaded = { key: mine, data: reply.data, error: null };
      void keepFocus();
    },
    (err: unknown) => {
      if (live) loaded = { key: mine, data: null, error: message(err) };
    },
  );
  return () => {
    live = false;
  };
});

// A newly chosen file or side: start at the top, with focus on the heading
// unless the diff followed the file by itself.
$effect(() => {
  void which;
  shownLines = PAGE;
  hadHunks = false;
  if (followed) followed = false;
  else void tick().then(() => heading?.focus());
});

$effect(() => {
  if (hunks.length > 0) hadHunks = true;
  if (file) wasStaged = file.staged !== null;
});

// The side shown ran out of changes (all staged, or all unstaged): follow
// the file to the side that has them.
$effect(() => {
  if (!shown?.data || shown.data.binary || hunks.length > 0 || !hadHunks) return;
  const other = target.staged ? file?.unstaged : file?.staged;
  if (!other) return;
  untrack(() => {
    followed = true;
    announcement = target.staged
      ? "No staged changes are left in this file: showing its unstaged changes."
      : "All changes in this file are staged: showing them.";
    workspace.gitDiff = { ...target, staged: !target.staged };
  });
});

/** What an empty diff says: a file with no changes left says where they went, when known. */
const emptyText = $derived.by(() => {
  if (file) return target.staged ? "No staged changes in this file." : "No unstaged changes in this file.";
  const made = model?.committed?.commit;
  return wasStaged && made
    ? `No changes left in this file: they were committed as ${made.id.slice(0, 7)} (${made.summary}).`
    : "No changes left in this file.";
});

/** After staging a hunk, focus the button now in its place, or the heading when none is left. */
async function keepFocus(): Promise<void> {
  if (refocus === null) return;
  const at = refocus;
  refocus = null;
  await tick();
  if (view?.contains(document.activeElement) && document.activeElement !== view) return;
  const buttons = [...(view?.querySelectorAll<HTMLElement>("[data-hunk-action]") ?? [])];
  (buttons[Math.min(at, buttons.length - 1)] ?? heading)?.focus();
}

async function stageHunk(hunk: Hunk, index: number): Promise<void> {
  if (!model || model.busy) return;
  refocus = index;
  const ok = await model.stageHunk(target.path, hunk, target.staged);
  // Said once, here: the panel stays quiet about hunks, and a failure is in the alert below.
  announcement = ok ? (target.staged ? "Hunk unstaged." : "Hunk staged.") : "";
}

/** Closes the diff; focus goes back to the panel row (see the effect below). */
function close(): void {
  workspace.gitDiff = null;
}

/** Opens the file; focus moves into the main area, which shows it. */
function openFile(): void {
  document.getElementById("ovra-tabpanel")?.focus();
  openFromGit(workspace, target.path);
  void focusMain();
}

// The diff last shown, for the focus to return to its row once it closes.
let shownTarget: GitDiffTarget | null = null;
$effect.pre(() => {
  shownTarget = target;
});
$effect(() => () => {
  const closed = shownTarget;
  void tick().then(() => {
    const active = document.activeElement;
    if (!closed || (active && active !== document.body && active.isConnected)) return;
    if (!focusDiffRow(closed)) void focusMain();
  });
});

/** Which tab command `event` is, by the shortcuts the editor registered. */
function tabCommand(event: KeyboardEvent): string | undefined {
  const ids = ["editor.close_tab", "editor.next_tab", "editor.previous_tab"];
  return listCommands().find((command) => {
    if (!command.keys || !ids.includes(command.id)) return false;
    const shortcut = parseShortcut(liveKeys(command.keys, inBrowserTab()), isApple());
    return shortcut !== null && matchesShortcut(event, shortcut);
  })?.id;
}

// Before the window's shortcuts: while the diff is the selected tab, tab keys act on it, not on the file under it.
$effect(() => {
  const onkeydown = (event: KeyboardEvent): void => {
    if (event.defaultPrevented || event.isComposing) return;
    const active = document.activeElement;
    const inDiff = !!active && (view?.contains(active) || active.matches("[data-diff-tab]"));
    const command = event.code === "Escape" && inDiff ? "editor.close_tab" : tabCommand(event);
    if (!command) return;
    event.preventDefault();
    if (command === "editor.close_tab") {
      close();
      return;
    }
    // The diff is the last tab: next is the first file, previous the last one.
    const files = tabs.current?.files ?? [];
    const next = command === "editor.next_tab" ? files[0] : files.at(-1);
    if (!next) return;
    document.querySelector<HTMLElement>(`[role="tab"][data-path="${CSS.escape(next)}"]`)?.focus();
    show(workspace, next);
  };
  document.addEventListener("keydown", onkeydown);
  return () => document.removeEventListener("keydown", onkeydown);
});

type Line = { sign: string; text: string; kind: string; old: number | null; new: number | null; said: string };

/**
 * Old and new line numbers of each line of `hunk`, its sign apart from its
 * text, and what a screen reader says before an added or removed line (a
 * leading "+" or "-" is often not read out).
 */
function numbered(hunk: Hunk): Line[] {
  let old = hunk.old_start;
  let now = hunk.new_start;
  return hunk.lines.map((line) => {
    const sign = line.slice(0, 1);
    const text = line.slice(1);
    if (sign === "+") {
      const at = now++;
      return { sign, text, kind: "added", old: null, new: at, said: `added line ${at}: ` };
    }
    if (sign === "-") {
      const at = old++;
      return { sign, text, kind: "removed", old: at, new: null, said: `removed line ${at}: ` };
    }
    if (sign === "\\") return { sign: "", text: line, kind: "note", old: null, new: null, said: "" };
    return { sign, text, kind: "context", old: old++, new: now++, said: "" };
  });
}

const sentence = (text: string) => `${text.charAt(0).toUpperCase()}${text.slice(1)}`;

const range = (hunk: Hunk) =>
  hunk.new_lines === 0
    ? `removed after line ${hunk.new_start}`
    : `lines ${hunk.new_start} to ${hunk.new_start + hunk.new_lines - 1}`;
</script>

<section
  class="diff"
  aria-labelledby="git-diff-title"
  data-testid="git-diff"
  bind:this={view}
  {@attach watchWidth((w) => (width = w))}
>
  <header>
    <!-- Narrow, the diff takes Git's place (code/CodeSheet.svelte): Back (also Esc) returns to the list. -->
    <button class="btn quiet sm back" type="button" data-testid="git-diff-back" onclick={close}
      ><Icon name="chevron-left" small />Back</button
    >
    <h2 id="git-diff-title" tabindex="-1" bind:this={heading} title={target.path}>
      <!-- The name, then its folder and, with staging, which side: as a task's file is headed. -->
      <span class="path">{target.path.slice(target.path.lastIndexOf("/") + 1)}</span>
      <span class="side"
        >{[target.path.slice(0, Math.max(target.path.lastIndexOf("/"), 0)), staging ? (target.staged ? "staged" : "not staged yet") : ""]
          .filter(Boolean)
          .join(" · ")}</span
      >
    </h2>
    <!-- One action: the tab closes the diff, and each side opens from its list in the panel. -->
    {#if width >= SIDE_MIN_PX}
      <button
        class="btn quiet sm"
        type="button"
        aria-pressed={diffLayout.side}
        title="Old and new side by side, for every diff"
        data-testid="diff-side-by-side"
        onclick={() => (diffLayout.side = !diffLayout.side)}>Side by side</button
      >
    {/if}
    <button class="btn sm" type="button" onclick={openFile}>Open file</button>
  </header>
  <p class="visually-hidden" role="status">{announcement}</p>
  {#if model?.error?.scope === "diff"}
    <p class="error" role="alert">{model.error.message}</p>
  {/if}
  {#if !shown}
    <p class="hint">Loading the diff…</p>
  {:else if shown.error}
    <p class="error" role="alert">The diff did not load: {shown.error}</p>
  {:else if shown.data?.binary}
    <p class="hint">Binary file: no text diff.</p>
  {:else if hunks.length === 0}
    <p class="hint" data-testid="git-diff-empty">{emptyText}</p>
  {:else}
    <!-- Only with staging: without it Commit takes whole files, and there is nothing to stage here. -->
    {#if noHunks && staging}
      <p class="hint" data-testid="git-diff-no-hunks">{noHunks}</p>
    {/if}
    {#if shown.data?.truncated}
      <p class="hint">Showing the first 20,000 lines.</p>
    {/if}
    <div
      class="hunks"
      class:side={rows}
      bind:this={scroller}
      {onscroll}
      {oncopy}
      style:--half={rows ? `max(50cqi, calc(7ch + var(--sp-2) + ${widest}ch))` : null}
    >
      {#each visible as hunk, i (i)}
        <!-- A group, not a section: a region landmark per hunk would crowd the landmark list. -->
        <div class="hunk" role="group" aria-label={`Hunk ${i + 1} of ${hunks.length}, ${range(hunk)}`}>
          <div class="hunk-head">
            <h3 title={`@@ -${hunk.old_start},${hunk.old_lines} +${hunk.new_start},${hunk.new_lines} @@`}>
              {sentence(range(hunk))}{#if hunk.header}{" "}<code>{hunk.header}</code>{/if}
            </h3>
            {#if !wholeFile}
              <button
                class="btn sm"
                type="button"
                data-hunk-action
                aria-label={`${target.staged ? "Unstage" : "Stage"} hunk ${i + 1}, ${range(hunk)}`}
                aria-disabled={model?.busy}
                onclick={() => stageHunk(hunk, i)}>{target.staged ? "Unstage hunk" : "Stage hunk"}</button
              >
            {/if}
          </div>
          <div
            class="lines"
            class:windowed
            style:height={windowed ? `calc(${counts[i] ?? 0} * var(--row))` : null}
            style:min-width={windowed
              ? rows
                ? "calc(2 * var(--half))"
                : `calc(12ch + 2 * var(--sp-2) + ${widest}ch)`
              : null}
          >
            {#each drawn[i] ?? [] as j (j)}
              {#if rows}
                {@const row = rows[i]?.[j] as SideRow}
                <div
                  class="pair"
                  data-hunk={i}
                  data-line={j}
                  data-at={(starts[i] ?? 0) + j}
                  style:top={windowed ? `calc(${j} * var(--row))` : null}
                >
                  {@render half(i, row.left, "old", false)}
                  <!-- An unchanged line is said once, on the left. -->
                  {@render half(i, row.right, "new", row.left === row.right)}
                </div>
              {:else}
              {@const line = hunkLines[i]?.[j] as Line}
              <div
                class="line {line.kind}"
                data-hunk={i}
                data-line={j}
                data-at={(starts[i] ?? 0) + j}
                style:top={windowed ? `calc(${j} * var(--row))` : null}
                {@attach drawLine(
                  line,
                  painted?.lines === hunkLines && line.kind !== "note" ? painted.segments[i]?.[j] : null,
                )}
              ></div>
              {/if}
            {/each}
          </div>
        </div>
      {/each}
      {#if hiddenLines > 0}
        <button type="button" class="btn quiet more" onclick={() => (shownLines += PAGE)}
          >Show {hiddenLines.toLocaleString("en-US")} more lines</button
        >
      {/if}
    </div>
  {/if}
</section>

{#snippet half(i: number, at: number | null, side: "old" | "new", hidden: boolean)}
  {@const line = at === null ? null : (hunkLines[i]?.[at] ?? null)}
  <div
    class="line {line ? line.kind : 'gap'}"
    aria-hidden={hidden || !line ? "true" : undefined}
    {@attach drawHalf(
      line,
      side,
      line && line.kind !== "note" && painted?.lines === hunkLines ? painted.segments[i]?.[at ?? 0] : null,
    )}
  ></div>
{/snippet}

<style>
  .diff {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    box-sizing: border-box;
    background: var(--s2);
  }
  .back {
    display: none;
    margin-inline-start: calc(-1 * var(--btn-pad));
  }
  @container code-place (max-width: 640px) {
    .back {
      display: inline-flex;
    }
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2) var(--sp-3);
    padding: var(--sp-3) var(--sp-4);
  }
  /* The name over its folder, so a narrow side keeps both on one row with the buttons. */
  h2 {
    display: flex;
    flex-direction: column;
    gap: 0;
    align-items: stretch;
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: 14px;
    font-weight: 500;
  }
  .path {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .side {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-ui);
    font-weight: 400;
    color: var(--text-2);
  }
  /* Stage hunk on demand: on the pointed-at hunk, or while it has focus. */
  .hunk-head [data-hunk-action] {
    opacity: 0;
  }
  .hunk:hover [data-hunk-action],
  [data-hunk-action]:focus-visible,
  [data-hunk-action]:focus {
    opacity: 1;
  }
  @media (hover: none), (forced-colors: active) {
    .hunk-head [data-hunk-action] {
      opacity: 1;
    }
  }
  h2:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .hint,
  .error {
    margin: var(--sp-2) var(--sp-4);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  /* Long lines scroll sideways inside the hunks; the hunk's title and the line
     numbers stay put, so where a line starts is always in sight. */
  .hunks {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 0 var(--scroll-end);
    container-type: inline-size;
    /* Lines drawn as it scrolls lay out the diff only, not the window around it. */
    contain: strict;
  }
  .hunk-head {
    position: sticky;
    top: 0;
    left: 0;
    z-index: 2;
    box-sizing: border-box;
    width: 100cqi;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-1) var(--sp-4);
    background: var(--s3);
  }
  .hunk-head h3 {
    display: flex;
    gap: var(--sp-2);
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: var(--fs-ui);
    font-weight: 500;
    white-space: nowrap;
    color: var(--text-2);
  }
  .hunk-head code {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-2);
  }
  /* As wide as the longest line, so a line's colour runs under all of its text
     and the hunk's title has room to stay in sight while the lines scroll. */
  .hunk {
    width: max-content;
    min-width: 100%;
  }
  .lines {
    --row: calc(var(--fs-ui) * 1.6);
    font-family: var(--mono);
    font-size: var(--fs-ui);
    line-height: var(--row);
  }
  /* A long diff draws only the lines near the screen, each at its own place. */
  .lines.windowed {
    position: relative;
  }
  .windowed > .line,
  .windowed > .pair {
    position: absolute;
    left: 0;
    right: 0;
    height: var(--row);
  }
  /* Copying takes the code, not the numbers or what is said to a screen reader. */
  .line :global(.num),
  .line :global(.said) {
    user-select: none;
  }
  .line {
    --line-bg: transparent;
    display: flex;
    white-space: pre;
    background: var(--line-bg);
  }
  .line :global(.num) {
    position: sticky;
    left: 0;
    z-index: 1;
    flex: none;
    width: 5ch;
    /* Opaque: the text scrolled under the numbers never shows through. */
    background: linear-gradient(var(--line-bg), var(--line-bg)), var(--s2);
    padding-right: var(--sp-2);
    text-align: right;
    /* 6.5:1 on the background, about 5.4:1 on a removed line. */
    color: var(--text-2);
  }
  .line :global(.num + .num) {
    left: 5ch;
  }
  /* The bar: solid for added, dashed for removed, so the kind never rests on
     hue alone. On the sticky first number, so it stays when the code scrolls. */
  .added :global(.num:first-child)::before,
  .removed :global(.num:first-child)::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    border-left: 3px solid var(--ok);
  }
  .removed :global(.num:first-child)::before {
    border-left: 3px dashed var(--danger);
  }
  /* The sign in a column of its own, as the review diff draws it. */
  .line :global(.sign) {
    flex: none;
    width: 2ch;
    text-align: center;
    user-select: none;
  }
  .added {
    --line-bg: var(--ok-soft);
  }
  .removed {
    --line-bg: var(--danger-soft);
  }
  .note {
    color: var(--text-2);
  }
  /* Side by side: two columns as wide as the longest line or half the pane; the new side's numbers scroll with it. */
  .pair {
    display: flex;
  }
  .pair > .line {
    flex: none;
    width: var(--half);
  }
  .pair > .line + .line {
    border-left: 1px solid var(--separator);
  }
  .pair > .line + .line :global(.num) {
    position: relative;
  }
  .gap {
    --line-bg: var(--s3);
  }
  .more {
    margin: var(--sp-2) var(--sp-4);
  }
  .visually-hidden,
  .line :global(.visually-hidden) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
