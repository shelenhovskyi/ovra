<script lang="ts">
// An agent's report (sections.ts) as calm rows: the result as text, then
// each section as its heading and one line that opens to the rest. Needs
// you opens by itself and is the only warm thing (owner, 2026-12-02: one
// font, colour only for what waits for the person). The agent's text goes
// through `renderChatKept` like any answer; the click handler of the
// AgentText around it follows the links. On the last answer, Needs you
// offers "Answer in reply" and Ready to start "Start as tasks": quiet words
// at the row's end, the only buttons a report has.
import { SvelteSet } from "svelte/reactivity";
import Icon from "../shell/Icon.svelte";
import { addCopyButtons } from "../viewers/code-copy";
import { drawDiagrams } from "../viewers/mermaid";
import { paintCodeBlocks } from "../viewers/paint-code";
import { plainChat, renderChatKept } from "./markdown";
import NeedsCards, { type CardAct } from "./NeedsCards.svelte";
import type { QuotedAnswer } from "./quote";
import { introParts, needsItems, type Report, type Section, type StatusItem } from "./sections";

let {
  report,
  onanswer,
  onstart,
  answered = [],
  typed = [],
  onsend,
  onreply,
  settled = false,
  toLead = false,
  asksOnBoard = false,
  fold = false,
  acts,
}: {
  report: Report;
  /** Each Needs you card's own press, by its number (`NeedsCards`). */
  acts?: ReadonlyMap<number, CardAct>;
  /**
   * Its agent's Needs you is the core's: it put each item on the task's board, where the cards at the end
   * of the conversation ask it and answer it by its id (docs/specs/flow-state.md, D). The report then
   * draws no cards of its own: a Needs you that waits is left out, an older one folds read only.
   */
  asksOnBoard?: boolean;
  /** Every section but Needs you and the first after it starts folded, its title a quiet label (`AgentText`). */
  fold?: boolean;
  /**
   * Its Needs you no longer waits for the person: a later answer came, or
   * the part ended and its lead goes on. The questions fold under "Asked",
   * read only, without the warm colour.
   */
  settled?: boolean;
  /**
   * A part's report: its Needs you went to its lead, which settles what it
   * can and asks the person the rest as its own question (ADR 0027). Shown
   * quietly as "Sent to the lead", folded, without the warm colour; the
   * person can still answer early.
   */
  toLead?: boolean;
  /** What the person's later messages quoted and said: Needs you cards they answer show as answered. */
  answered?: QuotedAnswer[];
  /** The person's own words since, without a quote: each answers the next Needs you card that waits. */
  typed?: readonly string[];
  /** Sends the answers written on the Needs you cards that still wait. */
  onsend?: (text: string) => void;
  /** Reply in chat from a Needs you card. */
  onreply?: (quote: string) => void;
  /** Puts the Needs you questions in the reply box; only on the answer the agent waits on. */
  onanswer?: () => void;
  /** Goes to the pick list of the Ready to start items; only while they can be started. */
  onstart?: () => void;
} = $props();

const READY = /^ready to start$/i;
/** A Needs you list as cards; none for one question in prose. */
const cardsOf = (section: Section) => (section.needs && !asksOnBoard ? needsItems(section.text) : []);
/** A Needs you the board's cards ask is not drawn twice; places stay those of `report.sections`. */
const hidden = (section: Section) => asksOnBoard && !settled && section.needs;
/** A Needs you that still waits for the person. */
const waits = (section: Section | undefined) => !!section?.needs && !settled && !toLead;
/** A Needs you its lead has now: the person may still answer it, quietly. */
const early = (section: Section) => section.needs && !settled && toLead;
/** With status chips the result is its first paragraph; the rest waits under Details. */
const parts = $derived(report.status.length > 0 ? introParts(report.intro) : null);
const STATUS_ICON: Record<Exclude<StatusItem["kind"], "note">, "check" | "close" | "clock"> = {
  done: "check",
  failed: "close",
  waiting: "clock",
};
/** The press a section offers, if any. */
function actionOf(section: Section): { label: string; run: () => void; testid: string } | null {
  if ((waits(section) || early(section)) && onanswer && cardsOf(section).length === 0)
    return { label: "Answer in reply", run: onanswer, testid: "report-answer" };
  if (READY.test(section.title) && onstart) return { label: "Start as tasks", run: onstart, testid: "report-start" };
  return null;
}

/**
 * Sections that only back the answer up start folded: reference tables
 * (`## All <things>`, the role text's name for them) and appendices. The
 * rest carry the answer and start open (owner, 2026-12-06: "do not fold
 * almost every section").
 */
const REFERENCE = /^(all\b|details$|reference|appendix|sources$)/i;
const foldsByDefault = (section: Section | undefined) =>
  !waits(section) && (!!section?.needs || REFERENCE.test(section?.title ?? ""));
/** In a folded report, the one section that starts open: the first after Needs you. */
const firstOpen = $derived(report.sections.findIndex((s) => !s.needs));
/** Sections the person opened, and the open ones they closed, by place. */
const toggled = new SvelteSet<number>();
const startsOpen = (n: number) =>
  fold ? waits(report.sections[n]) || n === firstOpen : !foldsByDefault(report.sections[n]);
const isOpen = (n: number) => startsOpen(n) !== toggled.has(n);
const toggle = (n: number) => (toggled.has(n) ? toggled.delete(n) : toggled.add(n));
</script>

{#if parts}
  <div class="first" data-testid="report-first">
    <!-- Safe: renderChatKept escapes raw HTML and keeps only an allowlist of tags and attributes. -->
    {@html renderChatKept(parts.first)}
  </div>
  {#if parts.rest}
    <!-- The rest of the result is the answer too: shown, not folded (owner, 2026-12-06).
         Safe: renderChatKept escapes raw HTML and keeps only an allowlist of tags and attributes. -->
    <div class="rest">{@html renderChatKept(parts.rest)}</div>
  {/if}
  <div class="chips" role="list" data-testid="report-status">
    {#each report.status as item, n (n)}
      <span role="listitem" class="chip {item.kind}" title={plainChat(item.text)}>
        {#if item.kind !== "note"}
          <span class="mark"><Icon name={STATUS_ICON[item.kind]} small /></span>
          <span class="visually-hidden">{item.kind}:</span>
        {/if}
        <span class="words">{plainChat(item.text)}</span>
      </span>
    {/each}
  </div>
{:else if report.intro}
  <!-- Safe: renderChatKept escapes raw HTML and keeps only an allowlist of tags and attributes. -->
  {@html renderChatKept(report.intro)}
{/if}
{#snippet row(section: Section)}
  {#if waits(section)}<span class="dot" aria-hidden="true"></span>{/if}
  <span class="title">{section.needs && settled ? "Asked" : early(section) ? "Sent to the lead" : plainChat(section.title)}</span>
  {#if section.line}<span class="line">{plainChat(section.line)}</span>{/if}
{/snippet}

{#if report.sections.some((s) => !hidden(s))}<div class="sections" class:fold data-testid="report-sections">
  {#each report.sections as section, n (n)}{#if !hidden(section)}
    {@const action = actionOf(section)}
    <section class="section" class:needs={waits(section)}>
      <div class="head-row">
        <h5 class="head">
          {#if section.body}
            <button type="button" aria-expanded={isOpen(n)} onclick={() => toggle(n)}>
              <span class="turn" class:open={isOpen(n)}><Icon name="chevron-right" small /></span>
              {@render row(section)}
            </button>
          {:else}
            <!-- Nothing to open: the line says it all, so no chevron and no button. -->
            <span class="row"><span class="turn"></span>{@render row(section)}</span>
          {/if}
        </h5>
        {#if action}
          <button type="button" class="btn quiet sm action" data-testid={action.testid} onclick={action.run}
            >{action.label}</button
          >
        {/if}
      </div>
      {#if section.body}
        <!-- Kept in the page while folded, so find in the conversation reaches it and opens it. -->
        <div
          class="body"
          hidden={!isOpen(n)}
          data-find-reveal
          {@attach paintCodeBlocks}
          {@attach addCopyButtons}
          {@attach drawDiagrams}
          {@attach (el) => {
            const open = () => {
              if (!isOpen(n)) toggle(n);
            };
            el.addEventListener("findreveal", open);
            return () => el.removeEventListener("findreveal", open);
          }}
        >
          {#if cardsOf(section).length > 0}
            <NeedsCards
              items={cardsOf(section)}
              {answered}
              {typed}
              quiet={toLead}
              {acts}
              onsend={settled ? undefined : onsend}
              onreply={settled ? undefined : onreply}
            />
          {:else}
            {@html renderChatKept(section.body)}
          {/if}
        </div>
      {/if}
    </section>
  {/if}{/each}
</div>{/if}

<style>
  /* The result in one line, a little heavier than the text under it. */
  .first {
    font-weight: 500;
  }
  .first > :global(:last-child) {
    margin-bottom: 0;
  }
  /* What was done, what failed, what waits: one chip each, the icon carries the kind. */
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
    margin: var(--sp-2) 0 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    max-width: 100%;
    padding: 2px var(--sp-3) 2px var(--sp-2);
    border-radius: var(--r-control);
    background: var(--btn);
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .words {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mark {
    display: inline-flex;
    flex: none;
  }
  .done .mark {
    color: var(--ok);
  }
  .failed .mark {
    color: var(--danger);
  }
  .waiting {
    background: var(--warn-soft);
    color: var(--waits);
  }
  .rest {
    margin-top: var(--sp-3);
  }
  /* Rows apart by their own height, no lines or frames (owner, 2026-12-04: too many rules); the body starts on the title's line. */
  .sections {
    margin: var(--sp-4) 0 0;
  }
  /* The row and, at its end, the one thing to do with it, on the title's baseline. */
  .head-row {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
  }
  /* `.sections` first: AgentText's `.md h5` rule (a step above and below) must not reach the row. */
  .sections .head {
    flex: 1;
    min-width: 0;
    margin: 0;
    font: inherit;
  }
  /* Quiet like the row: no fill until hover, in the row's own grey. */
  .action {
    font-size: var(--fs-ui-sm);
  }
  .head button,
  .head .row {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    width: 100%;
    min-height: var(--ctl-lg);
    padding-block: var(--sp-2);
    cursor: pointer;
  }
  .head button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: var(--r-xs);
  }
  /* Title and line share a baseline; the chevron and dot sit on the title's middle. */
  .turn {
    display: grid;
    flex: none;
    align-self: center;
    min-width: var(--icon-sm);
    color: var(--text-3);
  }
  .turn.open {
    transform: rotate(90deg);
  }
  .dot {
    flex: none;
    align-self: center;
    width: var(--sp-2);
    height: var(--sp-2);
    border-radius: 50%;
    background: var(--waits);
  }
  .title {
    flex: none;
    max-width: 60%;
    font: var(--t-title3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .needs .title {
    color: var(--waits);
  }
  /* A folded report's titles: a bold grey label, never cut ("How to check" read "How to ch…" in a
     7rem pill: owner, 2026-12-10), then its line. */
  .fold .section:not(.needs) .head :is(button, .row) {
    display: grid;
    grid-template-columns: auto minmax(auto, max-content) minmax(0, 1fr);
  }
  .fold .section:not(.needs) .title {
    justify-self: start;
    max-width: 14rem;
    font: 600 var(--fs-ui-sm) / 1.6 var(--font);
    color: var(--text-2);
    white-space: normal;
  }
  .fold .section:not(.needs) .line {
    font-size: inherit;
    color: var(--text);
  }
  /* The body lines up with the title. */
  .fold .section:not(.needs) .body {
    padding-left: calc(var(--icon-sm) + var(--sp-2));
  }
  @container (max-width: 480px) {
    .fold .section:not(.needs) .head :is(button, .row) {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .fold .section:not(.needs) .line {
      grid-column: 2;
    }
    .fold .section:not(.needs) .body {
      padding-left: calc(var(--icon-sm) + var(--sp-2));
    }
  }
  .line {
    flex: 1;
    font-size: var(--fs-ui-sm);
    font-weight: 400;
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* The chevron's width and the gap: the body lines up with the title. */
  .body {
    padding: 0 0 var(--sp-3) calc(var(--icon-sm) + var(--sp-2));
  }
  /* …and the dot and its gap under Needs you. */
  .needs .body {
    padding-left: calc(var(--icon-sm) + var(--sp-2) + var(--sp-2) + var(--sp-2));
  }
  /* Who answers (### Designer) or a sub-part: a quiet label, not a heading that competes with the row. */
  .body :global(:is(h4, h5, h6)) {
    margin: var(--sp-3) 0 var(--sp-1);
    font-size: var(--fs-ui-sm);
    font-weight: 500;
    color: var(--text-2);
  }
  .body > :global(:first-child) {
    margin-top: 0;
  }
  .body > :global(:last-child) {
    margin-bottom: 0;
  }
</style>
