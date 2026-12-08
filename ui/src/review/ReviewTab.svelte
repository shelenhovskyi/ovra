<script lang="ts">
// A task's Review tab (docs/specs/redesign-board.md, R2): the file list is
// always in view beside one file or the Summary. The list goes repository,
// group, file, with the file's name first and its folder cut in the middle
// below it; generated files and others' files fold into one row. The file
// and scroll last seen come back when the person returns to the task.
// Alt+Down and Alt+Up go to the next and previous file (in a code editor
// those keys stay the editor's: it handles them first).
// In a narrow side a small review (under BIG_REVIEW files) reads as one
// stream instead: the Summary, then every file's diff one under another, so
// nothing sits in a list squeezed over a file. Folded groups stay folded.
import { tick, untrack } from "svelte";
import { registerBoardCommand } from "../keys/board-commands";
import Cut from "../kit/Cut.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { BIG_REVIEW } from "./decision";
import FilePane from "./FilePane.svelte";
import { readLine, sizeLine } from "./model";
import type { OpenReview } from "./open-review.svelte";
import Summary from "./Summary.svelte";

/** The widest side that streams a small review: the side beside the folded list (ListShell) still gives each diff its whole width. */
const STREAM_WIDTH = 720;

let { review }: { review: OpenReview } = $props();

const { transport } = useOvra();
$effect(() => {
  void review.items.length;
  untrack(() => void review.load(transport));
});

// The changes are on screen: Keep in the decision bar may act on them as they are now. A big
// change counts once a file's diff was shown, not only its summary (DEV-11).
$effect(() => {
  const files = review.list.files;
  if (files.length >= BIG_REVIEW && review.file === null) return;
  untrack(() => review.sawChanges());
});

/** Typing in a field (the Ask for changes box) never moves to another file. */
function typing(): boolean {
  const at = document.activeElement;
  return (
    at instanceof HTMLTextAreaElement ||
    at instanceof HTMLInputElement ||
    (at as HTMLElement | null)?.isContentEditable === true
  );
}

$effect(() => {
  const off = [
    registerBoardCommand("review.next_file", () => {
      if (!typing()) review.step(1);
    }),
    registerBoardCommand("review.prev_file", () => {
      if (!typing()) review.step(-1);
    }),
  ];
  return () => {
    for (const f of off) f();
  };
});

const list = $derived(review.list);
const file = $derived(review.file);
const read = $derived(review.read);
/** Folded groups the person opened, by repository and kind. */
let unfolded = $state<string[]>([]);

let pane = $state<HTMLElement>();
let width = $state(0);
/** Keeps `width` as the frame's; where nothing lays out (no ResizeObserver), it stays 0: no stream. */
function measure(node: HTMLElement): (() => void) | undefined {
  if (typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => {
    width = node.clientWidth;
  });
  observer.observe(node);
  width = node.clientWidth;
  return () => observer.disconnect();
}
/** The side is narrow and the review small: one stream instead of a list over one file. */
const stream = $derived(width > 0 && width <= STREAM_WIDTH && list.files.length < BIG_REVIEW);
/** The files the stream shows: all but those of folded groups the person did not open. */
const streamed = $derived(
  list.repos.flatMap((repo) =>
    repo.groups.flatMap((group) =>
      !group.folded || unfolded.includes(`${repo.project}\n${group.kind}`) ? group.files : [],
    ),
  ),
);
/** Folded groups the stream leaves out, as one line each. */
const foldedOut = $derived(
  list.repos.flatMap((repo) =>
    repo.groups
      .filter((group) => group.folded && !unfolded.includes(`${repo.project}\n${group.kind}`))
      .map((group) => ({ fold: `${repo.project}\n${group.kind}`, label: group.label, count: group.files.length })),
  ),
);
// A file, or the summary, opens where the person left it.
$effect(() => {
  void file?.key;
  const to = untrack(() => review.scroll);
  void tick().then(() => {
    if (pane) pane.scrollTop = to;
  });
});
</script>

<div class="frame" {@attach measure}>
  <div class="review" class:stream data-testid="review-tab">
    {#if list.files.length === 0 && review.items.every((i) => i.git_changes.length === 0)}
      <p class="empty">No changes to review.</p>
    {:else if stream}
      <section
        class="pane"
        aria-label="Summary and changes"
        bind:this={pane}
        onscroll={(e) => review.scrolled(e.currentTarget.scrollTop)}
      >
        <Summary {review} flat />
        {#each streamed as entry (entry.key)}
          <FilePane {review} file={entry} stream />
        {/each}
        {#each foldedOut as group (group.fold)}
          <button type="button" class="row fold out" aria-expanded="false" onclick={() => (unfolded = [...unfolded, group.fold])}>
            <Icon name="chevron-right" small /><span class="label">{group.label}</span>
            <span class="count">{group.count}</span>
          </button>
        {/each}
      </section>
    {:else}
      <nav class="files" aria-label="Changed files">
        <button
          type="button"
          class="row summary"
          aria-current={file === null ? "true" : undefined}
          onclick={() => review.show(null)}
        >
          <Icon name="text" small /><span class="label">Summary</span>
          <span class="count">{readLine(list, read) ?? ""}</span>
        </button>
        {#each list.repos as repo (repo.project)}
          {#if repo.name}
            <h3 class="repo"><Icon name="folder" small /><Cut text={repo.name} /><span class="count">{repo.count}</span></h3>
          {/if}
          {#each repo.groups as group (group.kind)}
            {@const fold = `${repo.project}\n${group.kind}`}
            {@const open = !group.folded || unfolded.includes(fold)}
            {#if group.folded}
              <button
                type="button"
                class="row fold"
                aria-expanded={open}
                onclick={() => (unfolded = open ? unfolded.filter((f) => f !== fold) : [...unfolded, fold])}
              >
                <Icon name={open ? "chevron" : "chevron-right"} small /><span class="label">{group.label}</span>
                <span class="count">{group.files.length}</span>
              </button>
            {:else if group.label}
              <h4 class="group">{group.label}</h4>
            {/if}
            {#if open}
              <ul>
                {#each group.files as entry (entry.key)}
                  <li>
                    <button
                      type="button"
                      class="row file"
                      aria-current={file?.key === entry.key ? "true" : undefined}
                      title={entry.file.path}
                      onclick={() => review.show(entry.key)}
                    >
                      <span class="tick">
                        {#if read.has(entry.key)}<Icon name="check" small /><span class="visually-hidden">Read:</span>{/if}
                      </span>
                      <span class="name"><Cut text={entry.name} middle /></span>
                      <span class="size">{sizeLine(entry.file)}</span>
                      {#if entry.folder}<span class="folder"><Cut text={entry.folder} middle /></span>{/if}
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          {/each}
        {/each}
      </nav>
      <section
        class="pane"
        aria-label={file ? file.file.path : "Summary"}
        bind:this={pane}
        onscroll={(e) => review.scrolled(e.currentTarget.scrollTop)}
      >
        {#if file}
          <FilePane {review} {file} />
        {:else}
          <Summary {review} />
        {/if}
      </section>
    {/if}
  </div>
</div>

<style>
  /* The side beside a task can be as narrow as its tabs: there the list sits
     above the file instead of beside it, so neither is squeezed to a sliver. */
  .frame {
    height: 100%;
    min-height: 0;
    container: review / inline-size;
  }
  .review {
    display: grid;
    grid-template-columns: minmax(calc(var(--sp-16) * 3), 30%) minmax(0, 1fr);
    height: 100%;
    min-height: 0;
  }
  .empty {
    grid-column: 1 / -1;
    margin: 0;
    padding: var(--pad-dialog);
    color: var(--text-2);
    font: var(--t-body);
  }
  .files {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    min-width: 0;
    overflow: auto;
    padding: var(--sp-2) var(--sp-2) var(--scroll-end);
    border-right: 1px solid var(--separator);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: grid;
    grid-template-columns: var(--icon-sm) minmax(0, 1fr) auto;
    align-items: center;
    gap: 0 var(--sp-2);
    width: 100%;
    min-height: var(--row);
    padding: var(--sp-1) var(--sp-2);
    font: var(--t-small);
    color: var(--text);
    text-align: left;
    background: transparent;
    border: 0;
    border-radius: var(--r-xs);
  }
  .row:hover {
    background: var(--s3);
  }
  .row[aria-current="true"] {
    background: var(--sel);
  }
  .summary .label {
    font-weight: 600;
  }
  .count,
  .size {
    color: var(--text-2);
    font: var(--t-caption);
    font-variant-numeric: tabular-nums;
  }
  .label,
  .name {
    display: flex;
    min-width: 0;
  }
  .name {
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
  }
  .folder {
    display: flex;
    grid-column: 2 / -1;
    min-width: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .tick {
    display: flex;
    color: var(--text-2);
  }
  .repo {
    display: grid;
    grid-template-columns: var(--icon-sm) minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--sp-2);
    margin: var(--sp-2) 0 0;
    padding: var(--sp-1) var(--sp-2);
    font: var(--t-headline);
  }
  .group {
    margin: var(--sp-2) 0 0;
    padding: 0 var(--sp-2);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
  }
  .pane {
    min-width: 0;
    overflow: auto;
  }
  .review.stream {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .out {
    width: auto;
    margin: var(--sp-2) var(--pad-panel) var(--pad-panel);
  }
  @container review (max-width: 560px) {
    .review {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(0, 35%) minmax(0, 1fr);
    }
    .files {
      border-right: 0;
      border-bottom: 1px solid var(--separator);
    }
  }
</style>
