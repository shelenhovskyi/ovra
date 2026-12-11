<script lang="ts">
// What an agent says, with its Markdown shown: lists, code, emphasis, links.
// `renderChat` sanitizes the agent's text; links never navigate the window,
// a click hands the link to `onlink`. `streaming` skips code colours while
// the text still grows.
import { addCopyButtons } from "../viewers/code-copy";
import { drawDiagrams } from "../viewers/mermaid";
import { paintCodeBlocks } from "../viewers/paint-code";
import { renderChat, renderChatKept } from "./markdown";
import type { CardAct } from "./NeedsCards.svelte";
import type { QuotedAnswer } from "./quote";
import ReportSections from "./ReportSections.svelte";
import { leadsWithResult, reportSections } from "./sections";
import { linkTasks, type NamedTask } from "./task-links";

/**
 * While the text streams in, it is rendered again at most this often (ms)…
 * Each delta would otherwise render the whole text again: a 4 kB answer
 * costs about 8 ms per render in Chromium, and it arrives in hundreds of deltas.
 */
const STREAM_EVERY_MS = 100;
/** …and at most once per this many times the last render took, so long texts stay at about a fifth of the main thread. */
const STREAM_COST_FACTOR = 5;

let {
  text,
  streaming = false,
  onlink,
  onanswer,
  onstart,
  answered,
  typed,
  onsend,
  onreply,
  asks = [],
  settled = false,
  toLead = false,
  asksOnBoard = false,
  fold = false,
  tasks,
  acts,
}: {
  /** Each Needs you card's own press, by its number (`NeedsCards`). */
  acts?: ReadonlyMap<number, CardAct>;
  text: string;
  streaming?: boolean;
  onlink?: (href: string) => void;
  /** A report's "Answer in reply" (`ReportSections`). */
  onanswer?: () => void;
  /** A report's "Start as tasks" (`ReportSections`). */
  onstart?: () => void;
  /** What later messages quoted and said, for a report's Needs you cards. */
  answered?: QuotedAnswer[];
  /** The person's own words since this answer, without a quote: each answers the next Needs you card that waits. */
  typed?: readonly string[];
  /** Sends the answers written on a report's Needs you cards. */
  onsend?: (text: string) => void;
  /** Reply in chat from a Needs you card. */
  onreply?: (quote: string) => void;
  /** What the agent asked on Ovra's own cards: its report's Needs you leaves them out (`reportSections`). */
  asks?: readonly string[];
  /** Its report's Needs you no longer waits for the person (`ReportSections`). */
  settled?: boolean;
  /** Its report's Needs you went to the agent's lead, not the person (`ReportSections`). */
  toLead?: boolean;
  /** Its Needs you is on the task's board, asked by the cards there (`ReportSections`). */
  asksOnBoard?: boolean;
  /**
   * A Coordinator's status answer: any two `##` groups make a report, and
   * each group but the first folds to its line (owner picked "folded
   * report", 2026-12-09).
   */
  fold?: boolean;
  /** The project's tasks by title: a title in quotes links to its task (`task-links.ts`). */
  tasks?: ReadonlyMap<string, NamedTask>;
} = $props();

/** The streamed text as last rendered, and when and how long that took. */
let streamed = $state("");
let renderedAt = -Infinity;
let cost = 0;
$effect.pre(() => {
  if (!streaming) return;
  const value = text;
  const render = () => {
    const start = Date.now();
    streamed = renderChat(value);
    renderedAt = Date.now();
    cost = renderedAt - start;
  };
  const wait = renderedAt + Math.max(STREAM_EVERY_MS, cost * STREAM_COST_FACTOR) - Date.now();
  if (wait <= 0) {
    render();
    return;
  }
  // A newer delta replaces this one; the time of the next render stays.
  const timer = setTimeout(render, wait);
  return () => clearTimeout(timer);
});
/** A finished answer in the report shape shows as sections; while it streams it is text. */
const report = $derived(streaming ? null : reportSections(text, asks, fold));
const lead = $derived(leadsWithResult(text));
const html = $derived(streaming ? streamed : report ? "" : renderChatKept(text));
let root = $state<HTMLElement>();

$effect(() => {
  void html;
  void report;
  if (!root || streaming) return;
  paintCodeBlocks(root);
  addCopyButtons(root);
  drawDiagrams(root);
});

$effect(() => {
  void html;
  void report;
  if (root && tasks && !streaming) linkTasks(root, tasks);
});

function onclick(event: MouseEvent): void {
  const anchor = (event.target as Element).closest("a");
  if (!anchor) return;
  event.preventDefault();
  const href = anchor.getAttribute("href");
  if (href) onlink?.(href);
}
</script>

<!-- Links are buttons for the mouse; the keyboard reaches them as links (Enter clicks). -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="md"
  class:lead
  data-testid="agent-text"
  data-copy-body
  bind:this={root}
  {onclick}
  onauxclick={(event) => {
    // A middle click would open the link in a new window, past onlink.
    if ((event.target as Element).closest("a")) event.preventDefault();
  }}
>
  {#if report}
    <ReportSections {report} {fold} {onanswer} {onstart} {answered} {typed} {onsend} {onreply} {settled} {toLead} {asksOnBoard} {acts} />
  {:else}
    <!-- Safe: renderChat escapes raw HTML and keeps only an allowlist of tags and attributes. -->
    {@html html}
  {/if}
</div>

<style>
  /* Room to read: lines a little apart, blocks a clear step apart, quiet code. */
  .md {
    margin-top: var(--sp-1);
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  .md > :global(:first-child) {
    margin-top: 0;
  }
  .md > :global(:last-child) {
    margin-bottom: 0;
  }
  .md :global(p),
  .md :global(ul),
  .md :global(ol),
  .md :global(.md-code),
  .md :global(blockquote),
  .md :global(.md-table) {
    margin: 0 0 var(--sp-3);
  }
  /* Prose lines stop near 70 characters, easier to follow to their end
     (dyslexia, tired eyes); code and tables keep the column's width. */
  .md :global(:is(p, ul, ol, blockquote, h1, h2, h3, h4, h5, h6)) {
    max-width: 70ch;
  }
  /* The frame (viewers/code-copy.ts) keeps the block's distance; the block itself has none. */
  .md :global(pre) {
    margin: 0;
  }
  .md :global(ul),
  .md :global(ol) {
    padding-left: var(--sp-6);
  }
  /* Where a Reply arrow shows beside list items (ReplyPoint), a list's words stop
     short of its room, so it never covers them; nested lists sit inside it. */
  :global([data-reply-items]) .md :global(:is(ul, ol):not(.md li *)) {
    padding-right: calc(var(--ctl-sm) + var(--sp-1));
  }
  .md :global(ul) {
    list-style: disc;
  }
  .md :global(ul ul) {
    list-style: circle;
  }
  .md :global(li::marker) {
    color: var(--text-2);
  }
  .md :global(ol > li::marker) {
    font-variant-numeric: tabular-nums;
  }
  /* Items of one list read as one thought (owner picked "quiet accent", 2026-12-08). */
  .md :global(li + li) {
    margin-top: var(--sp-1);
  }
  /* The result an answer opens with stands a step above the rest when more
     follows (`leadsWithResult`): 1rem against the 0.9375rem of the text. In
     a report with status chips it is the paragraph in `.first`. */
  .lead > :global(p:first-child),
  .lead > :global(.first > p:first-child) {
    font-size: 1rem;
    font-weight: 500;
    line-height: 1.55;
    margin-bottom: var(--sp-4);
  }
  /* A loose list (items apart by blank lines) keeps the same rhythm as a tight one. */
  .md :global(li > p) {
    margin-bottom: 0;
  }
  .md :global(li > ul),
  .md :global(li > ol),
  .md :global(li > p + p) {
    margin: var(--sp-2) 0 0;
  }
  .md :global(strong) {
    font-weight: 600;
  }
  .md :global(h1),
  .md :global(h2),
  .md :global(h3),
  .md :global(h4),
  .md :global(h5),
  .md :global(h6) {
    margin: var(--sp-5) 0 var(--sp-2);
    font-size: 14px;
    font-weight: 600;
    line-height: 1.4;
  }
  .md :global(.md-h1) {
    font-size: 16px;
  }
  /* Section headings are small grey labels that sort the text, not titles over it. */
  .md :global(:is(.md-h2, .md-h3, .md-h4, .md-h5, .md-h6)) {
    margin-bottom: var(--sp-1);
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
  }
  .md :global(a) {
    color: var(--accent);
    text-decoration-color: color-mix(in srgb, var(--accent) 35%, transparent);
    text-underline-offset: 3px;
  }
  /* Inline code: a faint tint, no edge and no padding above or below, so it
     is no taller than the text around it and a line full of names stays calm.
     The tint is the text's colour, not a surface's, so it shows on whatever it
     sits on: the message, a table cell, the table's header, a card. */
  .md :global(code) {
    font-family: var(--mono);
    font-size: 0.88em;
    background: color-mix(in srgb, var(--text) 11%, transparent);
    padding: 0 var(--sp-1);
    /* --r-xs (8 px) would make a pill of a code span; 4 px is the smallest radius allowed. */
    border-radius: 4px;
  }
  /* --s1: comments in code keep 4.5:1 on it, as in the Markdown viewer. */
  /* A line longer than the column scrolls inside the box: a shadow at the
     edge with more beyond it says so (the covers scroll with the code and
     hide the shadow at the start and the end). */
  .md :global(pre) {
    --cover: var(--s1);
    --shade: color-mix(in srgb, var(--text) 22%, transparent);
    max-height: 360px;
    overflow: auto;
    background:
      linear-gradient(to right, var(--cover) 50%, transparent) left / var(--sp-8) 100% no-repeat local,
      linear-gradient(to left, var(--cover) 50%, transparent) right / var(--sp-8) 100% no-repeat local,
      linear-gradient(to right, var(--shade), transparent) left / var(--sp-4) 100% no-repeat scroll,
      linear-gradient(to left, var(--shade), transparent) right / var(--sp-4) 100% no-repeat scroll,
      var(--s1);
    /* A hairline: on a surface of the same tone (the task sheet) the block still has an edge. */
    box-shadow: inset 0 0 0 1px var(--s3);
    padding: var(--sp-3) var(--sp-3);
    border-radius: var(--radius-sm);
    white-space: pre;
    overflow-wrap: normal;
    line-height: 1.5;
  }
  /* A ```mermaid block drawn (viewers/mermaid.ts): the same box, the whole diagram, no scroll of its own. */
  .md :global(pre.diagram) {
    /* The diagram's labels in the text's font, not the code's. */
    font-family: var(--font);
    max-height: none;
    white-space: normal;
    text-align: center;
  }
  .md :global(.diagram-svg svg) {
    max-width: 100%;
    height: auto;
  }
  .md :global(.diagram-note) {
    display: block;
    margin-bottom: var(--sp-2);
    font-family: var(--font);
    color: var(--text-2);
  }
  .md :global(pre code) {
    font-size: 12.5px;
    background: none;
    box-shadow: none;
    padding: 0;
  }
  .md :global(blockquote) {
    padding-left: var(--sp-3);
    border-left: 3px solid var(--s4);
    color: var(--text-2);
  }
  /* A table is a box of its own: rows apart by hairlines and a faint
     stripe. It shows at its full height, never a scroll inside the
     conversation's (owner, 2026-12-06); a table wider than the column
     scrolls sideways in its frame (markdown.ts), which it fills, so its
     header and stripes reach the box's edge. */
  .md :global(.md-table) {
    overflow-x: auto;
    background: var(--s2);
    /* A border, not an inset shadow: the rows' backgrounds would paint over a shadow. */
    border: 1px solid var(--s3);
    border-radius: var(--r-sm);
  }
  .md :global(table) {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-ui-sm);
    line-height: 1.45;
  }
  /* Cells break between words only; a table wider than the column scrolls sideways
     instead of splitting "Before" into "Befo re". */
  .md :global(th),
  .md :global(td) {
    padding: var(--sp-1) var(--sp-3);
    text-align: left;
    vertical-align: top;
    overflow-wrap: normal;
  }
  .md :global(td) {
    border-top: 1px solid var(--s3);
  }
  .md :global(th) {
    background: var(--s3);
    color: var(--text-2);
    font-weight: 600;
    white-space: nowrap;
  }
  /* The header's surface is darker: a stronger tint keeps code on it in sight (paper look, light). */
  .md :global(th code) {
    background: color-mix(in srgb, var(--text) 16%, transparent);
  }
  .md :global(th[align="right"]),
  .md :global(td[align="right"]) {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .md :global(tbody tr:nth-child(even)) {
    background: color-mix(in srgb, var(--s3) 35%, transparent);
  }
  /* A file the agent names: its name and line as a link in the accent, as
     every link (owner, 2026-12-06: links stand out from the text), the path
     on hover. No capsule: a line of names stays calm (owner, 2026-12-02). */
  .md :global(.file) {
    color: var(--accent);
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, var(--accent) 35%, transparent);
    text-underline-offset: 3px;
    white-space: nowrap;
  }
  /* A folder is no link. */
  .md :global(span.file) {
    color: inherit;
    text-decoration: none;
  }
  .md :global(a.file:hover) {
    text-decoration-color: currentColor;
  }
  .md :global(.file .line) {
    color: var(--text-2);
  }
  /* A ticket's number as a link: a small tinted chip in the code font, a row of them reads as tickets. */
  .md :global(a.ticket) {
    font-family: var(--mono);
    font-size: 0.88em;
    text-decoration: none;
    white-space: nowrap;
    padding: 0 var(--sp-1);
    border-radius: 4px;
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  /* A task named by its title: a link like any other (one link colour everywhere, owner picked E,
     2026-12-10), a dot in front while it works. */
  .md :global(a.task.works)::before {
    content: "";
    display: inline-block;
    width: var(--sp-2);
    height: var(--sp-2);
    margin: 0 var(--sp-1) 1px 0;
    border-radius: 50%;
    background: var(--ok);
  }
  .md :global(a.ticket:hover) {
    background: color-mix(in srgb, var(--accent) 22%, transparent);
  }
  .md :global(hr) {
    margin: var(--sp-5) 0;
    border: none;
    height: 1px;
    background: var(--s3);
  }
</style>
