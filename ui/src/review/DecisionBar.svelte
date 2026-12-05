<script lang="ts">
// The decision bar in the footer of a task's sheet (docs/specs/redesign-board.md,
// R4a, R4b) and in the task's dock (docs/specs/redesign-list.md, R2): Discard
// alone on the far left, Ask for changes and Keep on the right. Keep acts
// without the changes on screen (Undo takes it back): "Show changes" stands
// beside it until they were, and a big change says how many files were
// read. With Keep changes set to Automatically, the line names why Ovra left
// them for the person (docs/specs/auto-keep.md). Keep, Ask for
// changes and Discard act at once and leave a
// result line where the buttons were (ROUND-3 rule 1); Undo is beside the
// state word in the header (`UndoDecision`). Hard cases sit above the
// buttons: a failed check makes "Ask the agent to fix it" the main button
// and Keep a quiet "Keep anyway"; a project that moved on offers "Bring in
// project changes"; a copy's protected files need a tick; files Keep did
// not copy get their own choice. Discard of a separate copy cannot be
// undone, so it asks once in the middle of the bar, never under the pointer.
// A split task's bar decides all its parts at once ("Keep all N"); a part
// merges with what the project holds now by itself, and leaves for the
// person only the files both sides changed in the same place, naming the
// part kept first (docs/specs/keep-all-parts.md).
import { tick, untrack } from "svelte";
import type { AgentSessions } from "../agents/sessions.svelte";
import { stillWorks } from "../agents/status";
import { updatedText } from "../inbox/behind";
import { gitWarning, notCopiedHint } from "../inbox/describe";
import { registerBoardCommand } from "../keys/board-commands";
import { formatShortcut, isApple } from "../keys/shortcut";
import { announce } from "../kit/announce.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import type { ReviewItem } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { changesSide, NARROW } from "../side/changes-width";
import { sidePick } from "../side/pick.svelte";
import {
  bigReadLine,
  decidedLine,
  failedCheck,
  heldLine,
  keepLine,
  keepWaits,
  protectedTick,
  showFirstLine,
} from "./decision";
import type { OpenReview } from "./open-review.svelte";
import ReviewMore from "./ReviewMore.svelte";

let {
  review,
  sessions,
  ondecided,
  onshow,
  onask,
  keys = true,
}: {
  review: OpenReview;
  sessions?: AgentSessions;
  /** Shows the changes; by default the task sheet's Review tab, or the side's Changes. */
  onshow?: () => void;
  /** Ask for changes writes somewhere else (a split task's own message box, to the Coordinator). */
  onask?: () => void;
  /** Keep or Discard went through: the place around the bar shows `text` once the bar is gone. */
  ondecided?: (text: string) => void;
  /**
   * Whether this bar takes Mod+Shift+K. A copy of the bar shown beside
   * another one (under the changes in a widened side) leaves the key to the
   * one that stays: two registrations of one id would undo each other.
   */
  keys?: boolean;
} = $props();

const { transport, workspace } = useOvra();
$effect(() => {
  void review.items[0]?.project;
  untrack(() => void review.load(transport));
});

// Each item's looks exist before anything derives from them: state made
// inside a `$derived` is not tracked by it, so a tick would never show.
$effect.pre(() => {
  for (const item of review.items) review.looksAt(item);
});

const inbox = $derived(review.inbox);
const open = $derived(review.open);
/**
 * A new round to decide (the agent went on after a Keep, an answer or Ask for
 * changes) starts without the last round's result: "Kept." above a fresh
 * Keep read as if the keep had not gone through.
 */
// Seeded at mount: a second bar or a remount is no new round.
let openIds = untrack(() => new Set<string>(open.map((item) => item.id)));
$effect(() => {
  const now = new Set(open.map((item) => item.id));
  untrack(() => {
    if ([...now].some((id) => !openIds.has(id))) review.said = null;
    openIds = now;
  });
});
const keeps = $derived(review.keeps);
/**
 * The agent is still at work on these changes: nothing is decided yet, so no
 * bar stands under its Thinking (the core would refuse Keep); for a split
 * task, while any of its parts with changes still works.
 */
const working = $derived(open.some((i) => stillWorks(sessions?.byId.get(i.session))));
const busy = $derived(review.busy);
const failed = $derived(failedCheck(open));
/** Keep would throw away a line comment not sent yet: it waits, as for Show changes (owner, 2026-12-05). */
const waits = $derived(
  review.unsent > 0
    ? "Send or remove your line comment first."
    : (keeps.map((i) => keepWaits(i, review.looksAt(i).unseen(i))).find((w) => w !== null) ?? null),
);
// A split task's parts are kept together without their protected files: a part that has some is opened instead.
const ticks = $derived(
  (review.split ? [] : open).flatMap((item) => {
    const looks = review.looksAt(item);
    const shown = protectedTick(looks.includable(item), looks.includableUnseen(item));
    return shown ? [{ item, looks, ...shown }] : [];
  }),
);
const partly = $derived(review.items.filter((i) => i.state === "partly_approved"));
/**
 * A copy whose files your project changed too: Keep would leave those out, so
 * the main button brings them in. A part of a split task merges by itself.
 */
const clash = $derived(
  open.find(
    (i) =>
      (i.behind?.clashes.length ?? 0) > 0 &&
      !i.behind?.merges &&
      !(inbox.updated?.id === i.id && !inbox.updated.written),
  ) ?? null,
);
/** The part Keep all stopped at, while it still waits: the main button opens it. */
const stuck = $derived(
  review.split
    ? (open.find((i) => i.session === review.stuck) ??
        (keeps.length === 0 && review.keepAllWaits !== null
          ? (open.find((i) => i.check?.state === "failed" || i.files.some((f) => f.protected)) ?? null)
          : null))
    : null,
);
/** Keep's words: "Keep all 3" for a split task's parts. */
const keepWord = $derived(
  review.split
    ? open.length === 1
      ? `Keep ${review.nameOf(open[0] as ReviewItem)}`
      : `Keep all ${open.length}`
    : keeps.length === 1 && open.length > 1
      ? `Keep ${review.name(keeps[0]?.project ?? "")}`
      : "Keep changes",
);
const shown = $derived(review.shown);
/** The read count that leads the line and its tooltip, if any. */
const readFirst = $derived.by(() => {
  const count = bigReadLine(review.list, review.read);
  return count ? `${count} ` : "";
});
const keepTitle = $derived(keepLine(keeps, review.branch));
const keepKeys = formatShortcut("Mod+Shift+K", isApple());

let asking = $state(false);
let barEl = $state<HTMLDivElement>();
/**
 * In a narrow window (a small laptop, a zoomed window: side/changes-width.ts)
 * or a narrow bar, it keeps one row: Show changes, Keep and More, with Ask for changes and
 * Discard first in More and the sentence in Keep's tooltip, so the changes
 * above keep the room.
 */
const COMPACT = 520;
let barWidth = $state(0);
let windowWidth = $state(0);
/** Keeps `barWidth` as the bar's; where nothing lays out (no ResizeObserver), it stays 0. */
function measure(node: HTMLElement): (() => void) | undefined {
  if (typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(() => {
    barWidth = node.clientWidth;
  });
  observer.observe(node);
  return () => observer.disconnect();
}
const compact = $derived((barWidth > 0 && barWidth < COMPACT) || (windowWidth > 0 && windowWidth < NARROW));
/** Why Ovra left these changes for the person, with Keep changes set to Automatically. */
/**
 * Git's own settings changed: Keep leaves them, but the person must hear it
 * before their next commit. The changes' summary says it once they are on
 * screen; until then the bar does, as Keep no longer waits for them.
 */
const gitWarnings = $derived(shown ? [] : open.map(gitWarning).filter((w): w is string => w !== null));
/** The reason the git warning already gives is not said twice. */
const held = $derived(gitWarnings.length > 0 && open.some((i) => i.held?.kind === "git") ? null : heldLine(open));
/**
 * The row holds two answers, Ask for changes and Keep (owner, 2026-12-04);
 * Show changes and Discard wait in More. A split task's Keep all waits until
 * every part was on screen, and a folder task's Keep until its files that can
 * run code were: Show changes then takes Keep's place.
 */
const showsInPlace = $derived(!shown && !stuck && !clash && !failed && (review.split || waits !== null));
const moved = $derived([
  ...(!shown && !showsInPlace ? [{ label: "Show changes", run: showChanges }] : []),
  ...(compact ? [{ label: "Ask for changes", run: () => void ask() }] : []),
  { label: "Discard", danger: true, run: () => void discard() },
]);
let draft = $state("");
let confirming = $state(false);
let cancelButton = $state<HTMLButtonElement>();
/** The failed check an ask to fix was sent for: the button waits until it changes. */
let fixedFor = $state<string | null>(null);
let box = $state<HTMLTextAreaElement>();

const failedKey = $derived(failed?.check ? `${failed.id}\n${failed.check.command}\n${inbox.changes}` : null);

/** Files of `item` that another part, kept first, wrote differently: by path, that part's name. */
function keptFrom(item: ReviewItem): Map<string, string> {
  const by = new Map<string, string>();
  for (const other of inbox.items) {
    const role = sessions?.roles.get(other.session);
    if (other.id === item.id || role?.kind !== "worker" || !role.coordinator) continue;
    if (other.state !== "approved" && other.state !== "partly_approved") continue;
    for (const f of other.files)
      if (item.not_copied.includes(f.path) && !by.has(f.path))
        by.set(f.path, sessions?.partTitle(other.session) ?? role.name);
  }
  return by;
}

function tickText(t: { item: ReviewItem; label: string; waits: string | null }): string {
  const where = review.list.repos.length > 1 ? ` in ${review.name(t.item.project)}` : "";
  return `${t.label}${where}.${t.waits ? ` ${t.waits}` : ""}`;
}

async function keep(): Promise<void> {
  if (working || busy || waits !== null || keeps.length === 0) return;
  if (await review.keep()) decided();
}

function showChanges(): void {
  const sheet = workspace.place.sheet;
  // A split task's side opens on the first part not seen yet.
  if (review.split) sidePick.part = review.unseenPart;
  if (onshow) onshow();
  else if (sheet?.kind === "task") workspace.openSheet({ ...sheet, tab: "review" });
  else workspace.setSide(changesSide());
}

/** Nothing is left to decide: the bar goes, and its result line with it, so the footer says it. */
function decided(): void {
  if (review.said && review.open.length === 0) ondecided?.(review.said);
}

const DISCARD_WARNING = "Discard removes the changes from its copy. This cannot be undone.";

/**
 * Discard acts at once where Undo can take it back; a copy's asks once, in
 * the middle of the bar. The question is read out and its Cancel takes the
 * focus, so a bounced Enter never discards for good.
 */
async function discard(): Promise<void> {
  if (busy || confirming) return;
  if (review.discardUndoes) {
    if (await review.discard()) decided();
    return;
  }
  confirming = true;
  announce(DISCARD_WARNING);
  await tick();
  cancelButton?.focus();
}

/** Cancel gives the focus back to Discard. */
async function keepIt(): Promise<void> {
  confirming = false;
  await tick();
  barEl?.querySelector<HTMLElement>('[data-testid="review-more"]')?.focus();
}

async function discardForGood(): Promise<void> {
  if (busy) return;
  confirming = false;
  if (await review.discard()) decided();
}

async function bringIn(): Promise<void> {
  if (busy || !clash) return;
  if (await inbox.update(clash.id, false)) {
    if (inbox.updated) review.said = updatedText(inbox.updated);
  }
}

async function ask(): Promise<void> {
  if (onask) return onask();
  asking = true;
  await tick();
  box?.focus();
}

async function send(): Promise<void> {
  if (await review.ask(draft)) {
    draft = "";
    asking = false;
  }
}

/** Closes the box without sending: the focus goes back to Ask for changes, never to the page. */
async function cancelAsk(): Promise<void> {
  asking = false;
  await tick();
  (
    barEl?.querySelector<HTMLElement>("[data-ask]") ?? barEl?.querySelector<HTMLElement>('[data-testid="review-more"]')
  )?.focus();
}

async function fix(): Promise<void> {
  if (busy || fixedFor === failedKey) return;
  fixedFor = failedKey;
  if (!(await review.fix())) fixedFor = null;
}

function onDraftKeydown(event: KeyboardEvent): void {
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey) {
    event.preventDefault();
    void send();
  } else if (event.code === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    void cancelAsk();
  }
}

/** Focus in a field where the person types: Mod+Shift+K there is an editing key, never Keep. */
function typing(): boolean {
  const at = document.activeElement;
  if (at instanceof HTMLTextAreaElement) return true;
  if (at instanceof HTMLInputElement) return !["checkbox", "radio", "button", "submit"].includes(at.type);
  return at instanceof HTMLElement && at.isContentEditable;
}

$effect(() =>
  keys && !working
    ? registerBoardCommand("review.keep", () => {
        if (typing()) return;
        // Never nothing (KEY-13): what Keep waits for is read out.
        if (waits !== null) return announce(waits);
        return keep();
      })
    : undefined,
);

// The bar's other answers, from the palette (Show changes also by key): the open task's verbs (design-leads 6A).
$effect(() =>
  keys && !shown && !working
    ? registerBoardCommand("review.show_changes", () => (typing() ? undefined : showChanges()))
    : undefined,
);
$effect(() => (keys && !working ? registerBoardCommand("review.ask", () => void ask()) : undefined));
$effect(() => (keys && !working ? registerBoardCommand("review.discard", () => void discard()) : undefined));

// Words put in the box from elsewhere (a second opinion's problem) open it, for the person to send.
$effect(() => {
  const text = review.toAsk;
  if (text === null) return;
  untrack(() => {
    review.toAsk = null;
    draft = text;
    void ask();
  });
});

/** Next (Alt+J) to this review lands on its decision, not on the task's row (needs/queue.ts keys); the bar's copy in the side takes no keys and no Next. */
const needKey = $derived(keys && review.items[0] ? `review:${review.items[0].id}` : undefined);
</script>

<svelte:window bind:innerWidth={windowWidth} />
{#if !working}
<div class="bar" class:compact data-testid="review-decision" bind:this={barEl} {@attach measure}>
  {#if open.length === 0}
    {#each partly as item (item.id)}
      <div class="case" role="group" aria-label="Not copied">
        <p>{notCopiedHint(item, keptFrom(item))}</p>
        <div class="buttons">
          <button type="button" class="btn sm" aria-disabled={busy || review.looksAt(item).takeUnseen(item).length > 0}
            onclick={() => !busy && review.looksAt(item).takeUnseen(item).length === 0 && void inbox.take(item.id, review.looksAt(item).takeGuarded(item).length > 0)}
            title="Puts the agent's version in your project in place of yours. You can undo it."
            >Use the agent's version</button
          >
          <button type="button" class="btn quiet sm" aria-disabled={busy} onclick={() => !busy && void inbox.resolve(item.id)}
            title="Leaves your version. The agent's stays in its copy."
            >Keep yours</button
          >
        </div>
      </div>
    {/each}
    <div class="row">
      {#if review.said}<ResultLine text={review.said} />{:else}<p class="line">{decidedLine(review.items)}</p>{/if}
    </div>
  {:else}
    {#each ticks as t (t.item.id)}
      <label class="case tick">
        <input
          type="checkbox"
          checked={t.looks.ticked(t.item)}
          disabled={t.waits !== null}
          onchange={(e) => t.looks.tick(t.item, e.currentTarget.checked)}
        />
        <span>{tickText(t)}</span>
      </label>
    {/each}
    {#each gitWarnings as warning (warning)}<p class="case" role="note">{warning}</p>{/each}
    {#if waits}<p class="case">{waits}</p>{/if}
    {#if review.keepAllWaits && !stuck}<p class="case">{review.keepAllWaits}</p>{/if}
    {#if inbox.error}<p class="case error" role="alert">{inbox.error}</p>{/if}
    {#if asking}
      <textarea
        class="draft"
        bind:this={box}
        bind:value={draft}
        rows="3"
        aria-label="What should the agent change?"
        placeholder="What should the agent change? Shift+Enter for a new line"
        onkeydown={onDraftKeydown}
      ></textarea>
      <div class="row">
        <span class="spot"></span>
        <p class="line" data-testid="ask-to">
          {review.askTo}.{review.unsent === 1 ? " 1 line comment goes with it." : review.unsent > 1 ? ` ${review.unsent} line comments go with it.` : ""}
        </p>
        <button type="button" class="btn lg primary" aria-disabled={busy || (!draft.trim() && review.unsent === 0)} onclick={() => void send()}
          >Send to the agent</button
        >
        <button type="button" class="btn lg quiet" onclick={() => void cancelAsk()}>Cancel</button>
      </div>
    {:else}
      <div class="row decide">
        <div class="line">
          {#if confirming}
            <span>{DISCARD_WARNING}</span>
            <button type="button" class="btn sm danger" onclick={() => void discardForGood()}
              >Discard for good</button
            >
            <button type="button" class="btn sm quiet" bind:this={cancelButton} onclick={() => void keepIt()}>Cancel</button>
          {:else if review.said}
            <ResultLine text={review.said} />
          {:else if clash && !failed}
            <span class="say" title="Bring in adds your project's newest changes to the agent's copy first."
              >Bring in adds your project's newest changes to the agent's copy first.</span
            >
          {:else if held}
            <span class="say" title={held}>{held}</span>
          {:else if showsInPlace}
            <!-- Show changes stands beside it with the count: no line says it again. -->
          {:else if !shown}
            {@const first = showFirstLine(review.list)}
            <span class="say" title={first}>{first}</span>
          {:else}
            <span class="say" title={`${readFirst}${keepTitle}`}>{readFirst}{keepLine(keeps, null)}</span>
          {/if}
        </div>
        <ReviewMore {review} {sessions} {moved} />
        {#if stuck}
          {#if !compact}<button type="button" class="btn lg" data-ask aria-disabled={busy} onclick={() => void ask()}>Ask for changes</button>{/if}
          <button type="button" class="btn lg primary" data-testid="review-open-part" data-need={needKey} onclick={() => workspace.openTask(stuck.session)}
            >Open {review.nameOf(stuck)}</button
          >
        {:else if clash && !failed}
          <button type="button" class="btn lg quiet" aria-disabled={busy || waits !== null} onclick={() => void keep()}>Keep anyway</button>
          {#if !compact}<button type="button" class="btn lg" data-ask aria-disabled={busy} onclick={() => void ask()}
              >Ask for changes{#if review.unsent > 0}&nbsp;· {review.unsent}{/if}</button
            >{/if}
          <button
            type="button"
            class="btn lg primary"
            data-testid="review-bring-in"
            data-need={needKey}
            title={compact ? "Bring in adds your project's newest changes to the agent's copy first." : undefined}
            aria-disabled={busy}
            onclick={() => void bringIn()}
            >Bring in project changes</button
          >
        {:else if failed}
          <button type="button" class="btn lg quiet" aria-disabled={busy || waits !== null} onclick={() => void keep()}>Keep anyway</button>
          <button type="button" class="btn lg primary" data-need={needKey} aria-disabled={busy || fixedFor === failedKey} onclick={() => void fix()}
            >Ask the agent to fix it</button
          >
        {:else}
          {#if !compact}<button type="button" class="btn lg" data-ask aria-disabled={busy} onclick={() => void ask()}
              >Ask for changes{#if review.unsent > 0}&nbsp;· {review.unsent}{/if}</button
            >{/if}
          {#if showsInPlace}
            <button type="button" class="btn lg primary" data-testid="review-show-changes" data-need={needKey} onclick={showChanges}
              >Show changes{#if review.list.files.length > 0}&nbsp;· {review.list.files.length}{/if}</button
            >
          {:else}
          <button
            type="button"
            class="btn lg primary"
            data-testid="review-keep"
            aria-disabled={busy || waits !== null || keeps.length === 0}
            title={compact ? `${held ?? readFirst + keepTitle} (${keepKeys})` : keepKeys}
            data-need={needKey}
            onclick={() => void keep()}
          >
            {keepWord}
          </button>
          {/if}
        {/if}
      </div>
    {/if}
  {/if}
</div>
{/if}

<style>
  .bar {
    display: flex;
    flex-direction: column;
    gap: var(--gap-ctl);
    padding: var(--pad-panel);
    container-type: inline-size;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    min-height: var(--ctl-lg);
  }
  .line,
  .case {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  /* One line beside the buttons; the whole sentence is in its tooltip. */
  .say {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .line {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--gap-ctl);
    min-width: 0;
    text-align: right;
  }
  /* Too narrow for the line beside the buttons (a sheet beside the board):
     the line takes its own row over them instead of wrapping into a column of words. */
  @container (max-width: 1040px) {
    .decide {
      flex-wrap: wrap;
    }
    .decide > .line {
      flex-basis: 100%;
      order: -1;
      justify-content: flex-start;
      text-align: left;
    }
  }
  /* One row: More on the left, the main button on the right; the plain sentence goes to the tooltip. A
     question (Discard for good) or a result still takes its own row above. */
  .compact .decide > .line:has(> .say) {
    display: none;
  }
  .compact .decide > :global(.more) {
    margin-inline-end: auto;
  }
  .case {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .case p {
    margin: 0;
  }
  .tick {
    flex-direction: row;
    align-items: baseline;
    color: var(--text);
  }
  .error {
    color: var(--danger);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  .spot {
    width: var(--ctl-lg);
  }
  .draft {
    width: 100%;
    min-height: var(--sp-16);
    padding: var(--sp-2) var(--sp-3);
    resize: vertical;
    font: var(--t-body);
    color: var(--text);
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-sm);
  }
</style>
