<script lang="ts">
// One file's diff in Reviews, hunk by hunk: each hunk can be marked kept,
// discarded from the agent's work, or commented on line by line. Nothing
// here acts on its own: discard is one call made for a person's press, and
// line comments wait in the draft until the person sends the comment.
import { flushSync, tick } from "svelte";
import { highlightLines, type Segment } from "../editor/highlight/static";
import { languageFor } from "../editor/languages";
import type { Hunk, LineComment } from "../lib/protocol";
import PatchView from "../viewers/PatchView.svelte";
import { diffLayout, sideRows, watchWidth } from "../viewers/side-by-side.svelte";
import { CHUNK, type Chunk, chunksOf, estimate, FIRST_CHUNKS, MARGIN_PX, type Metrics, WINDOW_FROM } from "./chunks";
import { commentLine, type HunkLine, hunkPlace, type ParsedHunk, parseHunks } from "./hunks";
import type { Step } from "./steps";

/** Longer diffs are shown whole, without per-part actions. */
const MAX_LINES = 10000;

let {
  patch,
  path,
  discard,
  busy,
  kept,
  comments,
  onkeep,
  ondiscard,
  oncomment,
  onuncomment,
  stepOf = () => null,
}: {
  patch: string;
  path: string;
  /** Whether parts can be discarded; or why not, in words. */
  discard: true | string;
  busy: boolean;
  /** Keys of the hunks marked kept. */
  kept: ReadonlySet<string>;
  /** The draft's line comments on this file. */
  comments: readonly LineComment[];
  onkeep: (key: string) => void;
  ondiscard: (hunk: Hunk) => void;
  oncomment: (comment: LineComment) => void;
  onuncomment: (comment: LineComment) => void;
  /** The agent's step that wrote a part, when it can be told. */
  stepOf?: (part: ParsedHunk) => Step | null;
} = $props();

function stepText(step: Step): string {
  const said = step.said ? `: “${step.said}”` : "";
  return `Step ${step.number} (${step.tool})${said}`;
}

/** The last patch parsed: a reload that brings the same text keeps the same parts, so nothing is drawn again. */
let parsed: { patch: string; hunks: ParsedHunk[] } | null = null;
const hunks = $derived.by(() => {
  if (parsed?.patch !== patch) parsed = { patch, hunks: parseHunks(patch) };
  return parsed.hunks;
});
const size = $derived(hunks.reduce((n, h) => n + h.lines.length, 0));
const shownWhole = $derived(hunks.length === 0 || size > MAX_LINES);
/** The pane's width: side by side needs room for two columns. */
let width = $state(0);
/** Side by side, each part's lines paired into rows (old | new), by part; null inline. */
const pairs = $derived(diffLayout.fits(width) ? new Map(hunks.map((h) => [h.key, sideRows(h.lines)] as const)) : null);
/** Side by side, the row each line of a part is in. */
const rowOfLine = $derived.by(() => {
  if (!pairs) return null;
  return new Map(
    [...pairs].map(([key, rows]) => {
      const at: number[] = [];
      rows.forEach((row, r) => {
        if (row.left !== null) at[row.left] = r;
        if (row.right !== null) at[row.right] = r;
      });
      return [key, at] as const;
    }),
  );
});

/** Syntax colour per line, the file highlighted as one text once the worker answers. */
let painted = $state.raw(new WeakMap<HunkLine, Segment[]>());
/** The file's name: a derived, so a review reload with the same path does not colour it again. */
const name = $derived(path.split("/").pop() ?? path);
$effect(() => {
  const lines = hunks.flatMap((h) => h.lines.filter((l) => l.kind !== "note"));
  let live = true;
  void highlightLines(
    languageFor(name),
    lines.map((l) => l.text),
  ).then((segments) => {
    if (!live) return;
    const next = new WeakMap<HunkLine, Segment[]>();
    lines.forEach((line, i) => {
      const found = segments?.[i];
      if (found) next.set(line, found);
    });
    painted = next;
  });
  return () => {
    live = false;
  };
});

/** The line a comment is being written for, and in which hunk. */
let writing = $state<{ hunk: string; line: number; old: boolean } | null>(null);
let draft = $state("");

function lineKey(c: { line: number; old?: boolean }): string {
  return `${c.old ? "old" : "new"}:${c.line}`;
}

function open(hunk: string, at: { line: number; old: boolean }): void {
  writing = { hunk, ...at };
  draft = comments.find((c) => lineKey(c) === lineKey(at))?.text ?? "";
  queueMicrotask(() => document.getElementById(`line-comment-${lineKey(at)}`)?.focus());
}

function save(): void {
  if (!writing || !draft.trim()) return;
  const old = comments.find((c) => lineKey(c) === lineKey(writing ?? { line: 0, old: false }));
  if (old) onuncomment(old);
  oncomment({ path, line: writing.line, ...(writing.old ? { old: true } : {}), text: draft.trim() });
  back(writing);
  writing = null;
  draft = "";
}

/** Gives the focus back to the line a comment was written for, so the next key goes on reading. */
function back(at: { hunk: string; line: number; old: boolean }): void {
  const key = `${at.hunk}|${lineKey(at)}`;
  queueMicrotask(() => diff?.querySelector<HTMLElement>(`[data-line-no="${CSS.escape(key)}"]`)?.focus());
}

let diff = $state<HTMLElement | null>(null);

/** Up and Down walk a part's line numbers (one Tab stop per part); Enter or Space opens the comment. */
function onLineKeydown(event: KeyboardEvent): void {
  if (event.code !== "ArrowDown" && event.code !== "ArrowUp") return;
  const all = [...(diff?.querySelectorAll<HTMLElement>("[data-line-no]") ?? [])];
  const at = all.indexOf(event.currentTarget as HTMLElement);
  const next = all[at + (event.code === "ArrowDown" ? 1 : -1)];
  if (!next) return;
  event.preventDefault();
  next.focus();
}

function onDraftKeydown(event: KeyboardEvent): void {
  if (event.code === "Enter" && (event.ctrlKey || event.metaKey)) {
    event.preventDefault();
    save();
  } else if (event.code === "Escape") {
    // Leaves the comment, not the whole view.
    event.preventDefault();
    event.stopPropagation();
    if (writing) back(writing);
    writing = null;
  }
}

/** The first changed line of a hunk: where its Comment button starts. */
function firstChanged(lines: HunkLine[]): { line: number; old: boolean } | null {
  const line = lines.find((l) => l.kind === "added" || l.kind === "removed") ?? lines[0];
  return line ? commentLine(line) : null;
}

// Windowing (chunks.ts): a long diff draws only the chunks of lines near the screen.
/** Where each part's lines start in the diff as a whole. */
const starts = $derived.by(() => {
  let at = 0;
  return new Map(
    hunks.map((h) => {
      const start = at;
      at += h.lines.length;
      return [h.key, start] as const;
    }),
  );
});
const windowed = $derived(!shownWhole && size > WINDOW_FROM && typeof IntersectionObserver !== "undefined");
/** Each part's chunks, named by the part's place: a part's key is its whole text. */
const chunks = $derived(
  new Map(hunks.map((h, i) => [h.key, chunksOf(String(i), pairs?.get(h.key)?.length ?? h.lines.length)] as const)),
);
const partAt = $derived(new Map(hunks.map((h, i) => [h.key, i] as const)));
/** Chunks near the screen. */
let near = $state.raw(new Set<string>());
/** Chunks holding the focus or a selection's ends. */
let held = $state.raw(new Set<string>());
let metrics = $state.raw<Metrics | null>(null);
/** Heights of chunks as last drawn; `measuredAt` changes with it. */
const measured = new Map<string, number>();
let measuredAt = $state(0);
let probe = $state<HTMLElement | null>(null);

/** The chunk of part `key` that holds line `index`. */
const chunkAt = (key: string, index: number): string =>
  `${partAt.get(key) ?? 0}#${Math.floor((rowOfLine?.get(key)?.[index] ?? index) / CHUNK)}`;

/** Chunks always drawn: comments, the one written, and each part's first changed line (its Tab stop). */
const pinned = $derived.by(() => {
  const out = new Set<string>(held);
  if (!windowed) return out;
  const said = new Set(comments.map(lineKey));
  for (const part of hunks) {
    const first = part.lines.findIndex((l) => l.kind === "added" || l.kind === "removed");
    out.add(chunkAt(part.key, Math.max(0, first)));
    const open = writing?.hunk === part.key ? lineKey(writing) : null;
    if (said.size === 0 && open === null) continue;
    part.lines.forEach((line, i) => {
      const at = commentLine(line);
      if (at && (said.has(lineKey(at)) || lineKey(at) === open)) out.add(chunkAt(part.key, i));
    });
  }
  return out;
});

const isDrawn = (id: string): boolean => !windowed || near.has(id) || pinned.has(id);

function heightOf(part: ParsedHunk, chunk: Chunk): number {
  void measuredAt;
  const rows = pairs?.get(part.key);
  const lines = rows
    ? rows.slice(chunk.start, chunk.start + chunk.count).flatMap((r) => part.lines[r.left ?? r.right ?? -1] ?? [])
    : part.lines.slice(chunk.start, chunk.start + chunk.count);
  // Side by side, a line has half the columns.
  const fit = metrics ?? { line: 18, row: 20, cols: 100 };
  return (
    measured.get(chunk.id) ?? estimate(lines, rows ? { ...fit, cols: Math.max(1, Math.floor(fit.cols / 2)) } : fit)
  );
}

// A newly loaded diff starts with its first chunks drawn.
$effect(() => {
  const first = new Set<string>();
  for (const part of hunks)
    for (const chunk of chunks.get(part.key) ?? []) if (first.size < FIRST_CHUNKS) first.add(chunk.id);
  near = first;
  measured.clear();
});

/** The nearest box that scrolls `el` up and down, `el` itself included. */
function scrollerOf(el: HTMLElement): HTMLElement | null {
  for (let at: HTMLElement | null = el; at; at = at.parentElement)
    if (/auto|scroll/.test(getComputedStyle(at).overflowY) && at.scrollHeight > at.clientHeight) return at;
  return null;
}

/** How tall a code line is and how many columns fit, for chunks not drawn yet. */
function measure(): void {
  const code = diff?.querySelector<HTMLElement>(".code");
  if (!probe || !code) return;
  const box = probe.getBoundingClientRect();
  if (box.width === 0) return;
  const next = { line: box.height, row: 20, cols: Math.max(1, Math.floor(code.clientWidth / (box.width / 10))) };
  // Only a new width changes it: chunks drawn and not drawn change the diff's height, not this.
  if (metrics?.line !== next.line || metrics.cols !== next.cols) metrics = next;
}
$effect(() => {
  const el = diff;
  if (!windowed || !el) return;
  void tick().then(measure);
  if (typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => measure());
  observer.observe(el);
  return () => observer.disconnect();
});

// Chunks come into reach of the screen and leave it. One drawn above the
// screen grows from its estimate to its real height: the scroll moves by as
// much, so what the person reads stays put.
$effect(() => {
  const el = diff;
  void chunks;
  if (!windowed || !el) return;
  const root = scrollerOf(el);
  const observer = new IntersectionObserver(
    (entries) => {
      // Read once: a derived read outside an effect is worked out again at each read.
      const [keep, was] = [pinned, near];
      let next: Set<string> | null = null;
      const grew: { el: Element; old: number }[] = [];
      for (const entry of entries) {
        const id = (entry.target as HTMLElement).dataset.chunk ?? "";
        const has = (next ?? was).has(id);
        if (entry.isIntersecting && !has) {
          next ??= new Set(was);
          next.add(id);
          if (!keep.has(id) && entry.boundingClientRect.bottom <= (entry.rootBounds?.top ?? 0))
            grew.push({ el: entry.target, old: entry.boundingClientRect.height });
        } else if (!entry.isIntersecting && has) {
          next ??= new Set(was);
          next.delete(id);
          measured.set(id, entry.boundingClientRect.height);
        }
      }
      if (!next) return;
      measuredAt++;
      near = next;
      flushSync();
      const moved = grew.reduce((sum, g) => sum + g.el.getBoundingClientRect().height - g.old, 0);
      if (moved && root) root.scrollTop += moved;
    },
    { root, rootMargin: `${MARGIN_PX}px 0px` },
  );
  for (const node of el.querySelectorAll("[data-chunk]")) observer.observe(node);
  return () => observer.disconnect();
});

// The focus and a selection's ends keep their chunks drawn.
$effect(() => {
  if (!windowed) return;
  const update = (): void => {
    const selection = document.getSelection();
    const ids = [document.activeElement, selection?.anchorNode, selection?.focusNode]
      .map((n) => (n instanceof Element ? n : (n?.parentElement ?? null))?.closest<HTMLElement>("[data-chunk]"))
      .filter((n): n is HTMLElement => !!n && !!diff?.contains(n))
      .map((n) => n.dataset.chunk ?? "");
    const next = new Set(ids);
    if (next.size !== held.size || ids.some((id) => !held.has(id))) held = next;
  };
  document.addEventListener("selectionchange", update);
  document.addEventListener("focusin", update);
  return () => {
    document.removeEventListener("selectionchange", update);
    document.removeEventListener("focusin", update);
  };
});

/** How many characters of `row`'s code come before `node`/`offset`, or null when that is outside its code. */
function codeOffset(row: HTMLElement, node: Node, offset: number): number | null {
  const code = row.querySelector(".code");
  if (!code?.contains(node)) return null;
  const before = document.createRange();
  before.setStart(code, 0);
  before.setEnd(node, offset);
  return before.toString().length;
}

/** A selection over lines not drawn: copy them from the diff itself, code only. */
function oncopy(event: ClipboardEvent): void {
  const selection = document.getSelection();
  if (!windowed || pairs || !diff || !selection || selection.rangeCount === 0 || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const row = (node: Node) =>
    (node instanceof Element ? node : node.parentElement)?.closest<HTMLElement>("[data-at]") ?? null;
  const [first, last] = [row(range.startContainer), row(range.endContainer)];
  if (!first || !last) return;
  const [from, to] = [Number(first.dataset.at), Number(last.dataset.at)];
  const shown = [...diff.querySelectorAll<HTMLElement>("[data-at]")].filter((r) => {
    const at = Number(r.dataset.at);
    return at >= from && at <= to;
  });
  if (shown.length === to - from + 1) return;
  const texts = hunks
    .flatMap((h) => h.lines)
    .slice(from, to + 1)
    .map((line) => line.text);
  const end = codeOffset(last, range.endContainer, range.endOffset);
  if (end !== null) texts[texts.length - 1] = (texts.at(-1) ?? "").slice(0, end);
  const start = codeOffset(first, range.startContainer, range.startOffset);
  if (start !== null) texts[0] = (texts[0] ?? "").slice(start);
  event.preventDefault();
  event.clipboardData?.setData("text/plain", texts.join("\n"));
}

/** Fills a line's code, coloured once highlighted: plain DOM, cheaper than a component per part. */
function codeOf(text: string, segments: readonly Segment[] | undefined) {
  return (node: HTMLElement): void => {
    if (!segments) {
      node.textContent = text;
      return;
    }
    node.replaceChildren(
      ...segments.map(({ text: part, cls }) => {
        if (!cls) return part;
        const span = document.createElement("span");
        span.className = cls;
        span.textContent = part;
        return span;
      }),
    );
  };
}

const SIGN = { context: " ", added: "+", removed: "-" } as const;
const LABEL = { context: "unchanged", added: "added", removed: "removed" } as const;
</script>

{#if shownWhole}
  {#if hunks.length > 0}
    <p class="note" data-testid="hunks-too-long">
      This diff is too long to keep or discard by part; keep or discard the whole review.
    </p>
  {/if}
  <PatchView text={patch} alone />
{:else}
  <div
    class="hunks"
    class:windowed
    data-testid="hunk-diff"
    bind:this={diff}
    {oncopy}
    {@attach watchWidth((w) => (width = w))}
  >
    {#if windowed}<span class="probe" aria-hidden="true" bind:this={probe}>0000000000</span>{/if}
    {#if discard !== true}
      <p class="note" data-testid="hunks-why">{discard}</p>
    {/if}
    {#each hunks as part, index (part.key)}
      {@const isKept = kept.has(part.key)}
      {@const place = hunkPlace(part)}
      {@const step = stepOf(part)}
      <section class="hunk" class:kept={isKept} aria-label="Part {index + 1} of {hunks.length}, {place}" data-testid="hunk">
        <!-- One part: Keep, Discard and Comment would repeat the review's own; lines still take comments. -->
        {#if hunks.length > 1}
        <header>
          <span class="place">Part {index + 1} of {hunks.length}: {place}</span>
          {#if part.hunk.header}<span class="where">{part.hunk.header}</span>{/if}
          <span class="spacer"></span>
          {#if isKept}<span class="state" data-testid="hunk-kept">Looks good</span>{/if}
          <button class="btn sm" type="button" aria-pressed={isKept} data-testid="hunk-keep" onclick={() => onkeep(part.key)}
            >{isKept ? "Show again" : "Keep"}</button
          >
          {#if discard === true}
            <button
              type="button"
              class="btn danger sm"
              data-testid="hunk-discard"
              aria-disabled={busy}
              aria-label="Discard part {index + 1}, {place}"
              onclick={() => {
                if (!busy) ondiscard(part.hunk);
              }}>Discard</button
            >
          {/if}
          <button
            class="btn sm"
            type="button"
            data-testid="hunk-comment"
            onclick={() => {
              const at = firstChanged(part.lines);
              if (at) open(part.key, at);
            }}>Comment</button
          >
        </header>
        {:else}
          <!-- A lone part says only where it starts, quietly, as a task's Files tab does. -->
          <p class="lone" data-testid="hunk-place">
            {place.charAt(0).toUpperCase()}{place.slice(1)}{part.hunk.header ? ` · ${part.hunk.header}` : ""}
          </p>
        {/if}
        <!-- A lone part's step is named only when the agent said what it did. -->
        {#if step && (hunks.length > 1 || step.said)}
          <p class="made" data-testid="hunk-step">{stepText(step)}</p>
        {/if}
        {#if !isKept || writing?.hunk === part.key}
          <div class="lines" role="list" aria-label="Lines of part {index + 1}">
            {#each chunks.get(part.key) ?? [] as chunk (chunk.id)}
            {@const drawn = isDrawn(chunk.id)}
            <div class="chunk" role="none" data-chunk={chunk.id} style:height={drawn ? null : `${heightOf(part, chunk)}px`}>
            {#if drawn}
            {#if pairs}
            {#each (pairs.get(part.key) ?? []).slice(chunk.start, chunk.start + chunk.count) as pair, k (chunk.start + k)}
              {#if pair.note}
                <div class="row note-line" role="listitem">{part.lines[pair.left ?? 0]?.text}</div>
              {:else}
                <div class="pair" role="none">
                  {@render cell(part, pair.left, null, "old")}
                  {@render cell(part, pair.right, null, pair.left === pair.right ? "twin" : "new")}
                </div>
                {#if pair.left !== null}{@render after(part, pair.left)}{/if}
                {#if pair.right !== null && pair.right !== pair.left}{@render after(part, pair.right)}{/if}
              {/if}
            {/each}
            {:else}
            {#each part.lines.slice(chunk.start, chunk.start + chunk.count) as line, k (chunk.start + k)}
              {#if line.kind === "note"}
                <div class="row note-line" role="listitem">{line.text}</div>
              {:else}
                {@render cell(part, chunk.start + k, (starts.get(part.key) ?? 0) + chunk.start + k, null)}
                {@render after(part, chunk.start + k)}
              {/if}
            {/each}
            {/if}
            {/if}
            </div>
            {/each}
          </div>
        {/if}
      </section>
    {/each}
  </div>
{/if}

<!-- One line: its number (a press writes a comment), sign and code. Side by side, `side` says which column it is
     in; an unchanged line's second copy (`twin`) is only seen: the screen reader and the keyboard meet it once. -->
{#snippet cell(part: ParsedHunk, index: number | null, dataAt: number | null, side: "old" | "new" | "twin" | null)}
  {@const line = index === null ? undefined : part.lines[index]}
  {#if !line || line.kind === "note"}
    <div class="row gap" aria-hidden="true"></div>
  {:else}
    {@const at = commentLine(line)}
    {@const first = side !== "twin" && at !== null && lineKey(at) === lineKey(firstChanged(part.lines) ?? { line: -1 })}
    {@const number = side === "old" && line.kind === "context" ? line.old : at?.line}
    {#if side === "twin"}
      <div class="row {line.kind}" aria-hidden="true">
        <span class="no"><span>{number}</span></span>
        <span class="sign">{SIGN[line.kind]}</span>
        <span class="code" {@attach codeOf(line.text, painted.get(line))}></span>
      </div>
    {:else}
      <div class="row {line.kind}" role="listitem" data-at={dataAt ?? undefined}>
        <button
          type="button"
          class="no"
          tabindex={first ? 0 : -1}
          title="Comment on this line (Up and Down move between lines)"
          aria-label="Comment on {LABEL[line.kind]} line {at?.line}"
          data-line-no={at ? `${part.key}|${lineKey(at)}` : undefined}
          onkeydown={onLineKeydown}
          onclick={() => at && open(part.key, at)}
        >
          <span>{number}</span>
        </button>
        <span class="sign" aria-hidden="true">{SIGN[line.kind]}</span>
        <span class="visually-hidden">{LABEL[line.kind]} line {at?.line}:</span>
        <span class="code" {@attach codeOf(line.text, painted.get(line))}></span>
      </div>
    {/if}
  {/if}
{/snippet}

<!-- Under a line: its comment, or the form that writes it. -->
{#snippet after(part: ParsedHunk, index: number)}
  {@const line = part.lines[index]}
  {@const at = line ? commentLine(line) : null}
  {@const said = at ? comments.find((c) => lineKey(c) === lineKey(at)) : undefined}
  {#if said && !(writing && writing.hunk === part.key && lineKey(writing) === lineKey(said))}
    <div class="said" role="listitem" data-testid="line-comment">
      <span>{said.text}</span>
      <button class="btn quiet sm" type="button" onclick={() => at && open(part.key, at)}>Edit</button>
      <button class="btn danger sm" type="button" onclick={() => onuncomment(said)}>Remove</button>
    </div>
  {/if}
  {#if writing && at && writing.hunk === part.key && lineKey(writing) === lineKey(at)}
    <form
      class="write"
      role="listitem"
      onsubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      <label for="line-comment-{lineKey(at)}">
        Comment on {at.old ? "removed line" : "line"}
        {at.line}, sent with your next comment to the agent
      </label>
      <select
        aria-label="Line"
        value={lineKey(at)}
        onchange={(e) => {
          const [side, no] = e.currentTarget.value.split(":");
          open(part.key, { line: Number(no), old: side === "old" });
        }}
      >
        {#each part.lines as other, o (o)}
          {@const there = commentLine(other)}
          {#if there}
            <option value={lineKey(there)}
              >{there.old ? "Removed line" : "Line"} {there.line}: {other.text.slice(0, 40)}</option
            >
          {/if}
        {/each}
      </select>
      <textarea
        id="line-comment-{lineKey(at)}"
        rows="2"
        bind:value={draft}
        aria-keyshortcuts="Control+Enter Meta+Enter"
        onkeydown={onDraftKeydown}
      ></textarea>
      <div class="row-actions">
        <button class="btn primary sm" type="submit" aria-disabled={!draft.trim()} data-testid="line-comment-add">Add comment</button>
        <button class="btn quiet sm" type="button" onclick={() => (writing = null)}>Cancel</button>
      </div>
    </form>
  {/if}
{/snippet}

<style>
  .hunks {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    padding: var(--sp-2) var(--sp-3) var(--scroll-end);
    overflow: auto;
    height: 100%;
    box-sizing: border-box;
  }
  /* Chunks drawn as it scrolls never move what the browser keeps in view: this diff keeps it in place itself. */
  .hunks.windowed {
    overflow-anchor: none;
  }
  .probe {
    position: absolute;
    visibility: hidden;
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
    white-space: pre;
  }
  .note {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  .hunks > .note {
    padding: 0;
  }
  .hunk {
    border: 1px solid var(--separator);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .hunk.kept {
    opacity: 0.8;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2) var(--sp-2);
    padding: var(--sp-1) var(--sp-2);
    background: var(--s2);
    font-size: var(--fs-ui);
  }
  .place {
    font-weight: 600;
  }
  .made {
    margin: 0;
    padding: 2px var(--sp-2) var(--sp-1);
    overflow: hidden;
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
    white-space: nowrap;
    text-overflow: ellipsis;
    background: var(--s2);
  }
  .where {
    color: var(--text-2);
    font-family: var(--mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 40ch;
  }
  .spacer {
    flex: 1;
  }
  .state {
    color: var(--ok);
  }
  .lines {
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
  }
  /* One number (the agent's version; the old one on a removed line), the sign, then the code, wrapped under itself. */
  .row {
    display: grid;
    grid-template-columns: auto 2ch minmax(0, 1fr);
    align-items: baseline;
    min-height: 20px;
    border-left: 3px solid transparent;
    white-space: pre-wrap;
  }
  /* Side by side: the old line on the left, the new on the right, each pair one row as tall as its longer side. */
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  }
  .pair > .row + .row {
    box-shadow: inset 1px 0 var(--separator);
  }
  .gap {
    background: var(--s2);
  }
  .lone {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    margin: 0;
    padding: var(--sp-2) var(--sp-2) var(--sp-1);
    overflow: hidden;
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .lone::after {
    content: "";
    flex: 1;
    min-width: var(--sp-4);
    height: 1px;
    background: var(--separator);
  }
  .added {
    background: var(--ok-soft);
    border-left-color: var(--ok);
  }
  .removed {
    background: var(--danger-soft);
    border-left-color: var(--danger);
  }
  .note-line {
    display: block;
    color: var(--text-2);
    padding-left: 7ch;
  }
  .no {
    all: unset;
    display: inline-flex;
    flex: none;
    cursor: pointer;
    color: var(--text-2);
    user-select: none;
  }
  .no span {
    display: inline-block;
    width: 5ch;
    padding-right: var(--sp-2);
    text-align: right;
  }
  .no:hover {
    color: var(--accent);
  }
  .sign {
    display: inline-block;
    flex: none;
    width: 2ch;
    text-align: center;
    user-select: none;
  }
  .code {
    overflow-wrap: anywhere;
  }
  .said,
  .write {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2) var(--sp-2);
    margin: 2px var(--sp-2) var(--sp-2) 7ch;
    padding: var(--sp-2) var(--sp-2);
    border-left: 3px solid var(--accent);
    background: var(--accent-soft);
    border-radius: var(--radius-sm);
    font-family: var(--font);
    font-size: var(--fs-ui);
    white-space: normal;
  }
  .said span {
    flex: 1;
    min-width: 0;
    white-space: pre-wrap;
  }
  .write {
    flex-direction: column;
    align-items: stretch;
  }
  .write select {
    align-self: flex-start;
    max-width: 100%;
    font: inherit;
    background: var(--s3);
    color: var(--text);
    border: 0;
    border-radius: var(--r-control);
    padding: 2px var(--sp-2);
  }
  .write textarea {
    font: inherit;
    resize: vertical;
  }
  .row-actions {
    display: flex;
    gap: var(--sp-2);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  @media (forced-colors: active) {
    .added {
      border-left: 3px solid CanvasText;
    }
    .removed {
      border-left: 3px dashed CanvasText;
    }
  }
</style>
