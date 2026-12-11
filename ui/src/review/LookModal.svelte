<script lang="ts">
// The Look window (owner, 2026-12-08, the casual review): a task's work over
// the window, as Quick Look shows a file, with the conversation and the side
// left where they were. Summary first (big before and after shots, Done,
// Checked), the diff in Changes. ‹ › walk the tasks to look at
// (`look-queue.svelte.ts`), "1 of N" says where. Keep keeps the work and
// goes on to the next task; Ask for changes closes the window and puts the
// task's reply box in front of the person. A task Ovra kept on its own says
// so, with Undo, and Next. Esc, or a click beside it, closes it.
import { tick, untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import { announce } from "../kit/announce.svelte";
import { focusWhenDrawn } from "../kit/drawn";
import { span } from "../kit/time";
import type { SessionId } from "../lib/protocol";
import { intoProjectOf } from "../needs/project";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { draftReply } from "../task/open-task.svelte";
import DecisionBar from "./DecisionBar.svelte";
import LookSummary from "./LookSummary.svelte";
import { lookQueue } from "./look-queue.svelte";
import { openReview } from "./open-review.svelte";
import { splitParts } from "./parts";
import ReviewTab from "./ReviewTab.svelte";
import UndoDecision from "./UndoDecision.svelte";

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const inbox = reviewInbox(transport);
const queue = lookQueue(transport);

let dialog = $state<HTMLDialogElement>();
let tab = $state<"summary" | "changes">("summary");

const lead = $derived(queue.current);
const looking = $derived(queue.looking);
/** The task's review, shared with its page and side: what one shows, the others show. */
const review = $derived(
  lead === null ? null : openReview(inbox, lead, (s) => sessions.transcriptOf(s), splitParts(sessions, inbox, lead)),
);
$effect(() => {
  const open = review;
  return () => open?.close();
});
// A task of another open project shows in its own project's window
// (`needs/project.ts`): the reviews here are the window's project's, so Look
// (from Needs you, or ‹ › onto it) opens that project first. Without it the
// task read as having no summary, no changes and nothing to press.
$effect(() => {
  const task = lead;
  if (task !== null) untrack(() => void intoProjectOf(transport, workspace, task));
});
// Each task opens on its Summary.
$effect(() => {
  void lead;
  tab = "summary";
  picked = null;
});
// Changes open on a file: the summary is the other tab.
$effect(() => {
  const shown = partReview ?? review;
  if (tab !== "changes" || !shown) return;
  untrack(() => {
    if (shown.file === null) shown.step(1);
  });
});
// The agents' words make the Summary: load them as the task comes up.
$effect(() => {
  for (const item of review?.items ?? [])
    if (!sessions.transcripts.has(item.session)) void sessions.loadTranscript(item.session).catch(() => {});
});

/**
 * A split task's changes are each part's own, one part at a time (as the side
 * shows them): the part Show changes picked, else the first.
 */
const parts = $derived(review?.split ? (review.parts?.() ?? []) : []);
/** The part picked in this window; the side keeps its own pick. */
let picked = $state<SessionId | null>(null);
const part = $derived(parts.find((p) => p.session === picked)?.session ?? parts[0]?.session ?? null);
const partReview = $derived(part === null ? null : openReview(inbox, part, (s) => sessions.transcriptOf(s)));
$effect(() => {
  const open = partReview;
  return () => open?.close();
});

const title = $derived(lead === null ? "" : sessions.byId.get(lead)?.title || "Task");
const kept = $derived(review !== null && review.open.length === 0 && review.items.some((i) => i.auto_kept));
const ready = $derived(review?.items.map((i) => i.ready_ms ?? 0).reduce((a, b) => Math.max(a, b), 0) ?? 0);
const when = $derived(
  ready > 0 ? `${kept ? "Kept on its own" : "Finished"} ${span(Math.max(0, Date.now() - ready))} ago` : "",
);
const files = $derived(review?.list.files.length ?? 0);

// Opens as a modal dialog while a task is looked at; the focus goes back where it was.
let before: HTMLElement | null = null;
$effect(() => {
  const open = looking !== null;
  if (!dialog) return;
  if (open && !dialog.open) {
    before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.showModal();
  } else if (!open && dialog.open) dialog.close();
});

/** The window closed (Esc, ✕, a click beside it): the focus goes back. */
function onclose(): void {
  queue.close();
  const back = before;
  before = null;
  // The Look button went with the work it showed: the task's reply box takes the focus.
  if (back?.isConnected) back.focus();
  else if (back) centreComposer()?.focus();
}

function onclick(event: MouseEvent): void {
  if (event.target === dialog) queue.close();
}

/**
 * Keep (or Discard) of `task` went through: the next task that waits, else the
 * window closes; nothing moves when the window shows another task by then.
 */
function decided(task: SessionId, text: string): void {
  announce(text);
  if (queue.current !== task) return;
  // Files Keep left for the person to merge: their choices stay on screen until they are made.
  if (review?.items.some((i) => i.state === "partly_approved")) return;
  queue.next(task);
}

/**
 * Ask for changes: line comments written in Changes go to the agent, the
 * window closes and the reply box of the task (a part's own, in the centre) takes
 * the person's words.
 */
async function askForChanges(words = ""): Promise<void> {
  const task: SessionId | null = lead;
  if (task === null) return;
  if (review && review.unsent > 0 && !(await review.ask(""))) return;
  // The comments went while the person may have moved on: only this task's window closes.
  if (queue.current !== task) return;
  before = null;
  queue.closeOn(task);
  await intoProjectOf(transport, workspace, task, () => workspace.openTask(task));
  // Words from the Summary (a second opinion's problem) wait in the reply box, for the person to send.
  draftReply(task, words);
  await tick();
  focusWhenDrawn(centreComposer, document.querySelector<HTMLElement>("[data-testid=centre]"));
}

/** The reply box of the task in the centre. */
function centreComposer(): HTMLTextAreaElement | null {
  return document.querySelector<HTMLTextAreaElement>("[data-testid=centre] [data-testid=task-composer] textarea");
}

function next(): void {
  if (!queue.step(1)) queue.close();
}
</script>

<dialog
  class="look"
  aria-labelledby="look-title"
  data-testid="look"
  bind:this={dialog}
  {onclose}
  {onclick}
>
  {#if review && looking}
    <header>
      <div class="name">
        <h2 id="look-title">{title}</h2>
        {#if when}<p>{when}</p>{/if}
      </div>
      {#if looking.order.length > 1}
        <span class="count" data-testid="look-count">{looking.at + 1} of {looking.order.length}</span>
        <button
          type="button"
          class="btn icon quiet sm"
          aria-label="Previous task"
          title="Previous task"
          disabled={looking.at === 0}
          onclick={() => queue.step(-1)}><Icon name="chevron-left" small /></button
        >
        <button
          type="button"
          class="btn icon quiet sm"
          aria-label="Next task"
          title="Next task"
          disabled={looking.at >= looking.order.length - 1}
          onclick={() => queue.step(1)}><Icon name="chevron-right" small /></button
        >
      {/if}
      <button type="button" class="btn icon quiet sm" aria-label="Close" title="Close" onclick={() => queue.close()}
        ><Icon name="close" small /></button
      >
    </header>
    <div class="tabs" role="tablist" aria-label="What to look at">
      <button
        type="button"
        role="tab"
        id="look-tab-summary"
        aria-selected={tab === "summary"}
        aria-controls="look-panel"
        onclick={() => (tab = "summary")}>Summary</button
      >
      <button
        type="button"
        role="tab"
        id="look-tab-changes"
        aria-selected={tab === "changes"}
        aria-controls="look-panel"
        onclick={() => (tab = "changes")}>Changes{#if files > 0}<span class="n">{files}</span>{/if}</button
      >
    </div>
    <div class="body" id="look-panel" role="tabpanel" aria-labelledby="look-tab-{tab}">
      {#key lead}
        {#if tab === "summary"}<LookSummary {review} />{:else if review.split}
          <div class="split">
            {#if parts.length > 1}
              <div class="parts" role="group" aria-label="Agents">
                {#each parts as each (each.session)}<button
                    type="button"
                    class="btn sm quiet"
                    aria-pressed={each.session === part}
                    onclick={() => (picked = each.session)}>{each.name}</button
                  >{/each}
              </div>
            {/if}
            {#if partReview}{#key part}<div class="changes"><ReviewTab review={partReview} /></div>{/key}{/if}
          </div>
        {:else}<div class="changes"><ReviewTab {review} /></div>{/if}
      {/key}
    </div>
    <footer data-testid="look-footer">
      {#if kept}
        <p class="kept">Kept on its own.</p>
        <UndoDecision {review} commit={false} />
        <span class="grow"></span>
        <button type="button" class="btn primary" onclick={next}
          >{looking.at < looking.order.length - 1 ? "Next" : "Done"}</button
        >
      {:else}
        <div class="bar">
          <!-- One bar per task, which its decision names when it ends (a Keep can end after the window moved on). -->
          {#each lead === null ? [] : [lead] as task (task)}<DecisionBar
              {review}
              {sessions}
              onshow={() => {
                tab = "changes";
                if (review?.split) picked = review.unseenPart;
              }}
              onask={(words) => void askForChanges(words)}
              ondecided={(text) => decided(task, text)}
            />{/each}
        </div>
      {/if}
    </footer>
  {/if}
</dialog>

<style>
  dialog {
    width: min(880px, calc(100vw - 2 * var(--sp-6)));
    height: min(760px, calc(100vh - 2 * var(--sp-6)));
    max-width: none;
    max-height: none;
    padding: 0;
    color: var(--text);
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-xl);
    box-shadow: var(--shadow);
    overflow: hidden;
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
    gap: var(--sp-1);
    padding: var(--sp-4) var(--sp-4) var(--sp-2) var(--sp-6);
  }
  .name {
    flex: 1;
    min-width: 0;
  }
  h2 {
    margin: 0;
    overflow: hidden;
    font: var(--t-title3);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name p {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .count {
    margin-inline-end: var(--sp-1);
    color: var(--text-2);
    font: var(--t-small);
    font-variant-numeric: tabular-nums;
  }
  .tabs {
    display: flex;
    gap: var(--sp-4);
    padding: 0 var(--sp-6);
    border-bottom: 1px solid var(--separator);
  }
  [role="tab"] {
    display: inline-flex;
    gap: var(--sp-1);
    align-items: baseline;
    padding: var(--sp-2) 2px;
    color: var(--text-2);
    font: var(--t-small);
    background: none;
    border: 0;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
    cursor: pointer;
  }
  [role="tab"]:hover {
    color: var(--text);
  }
  [role="tab"][aria-selected="true"] {
    color: var(--text);
    border-bottom-color: var(--text);
  }
  .n {
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .changes {
    display: flex;
    height: 100%;
  }
  .split {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .split .changes {
    flex: 1;
    min-height: 0;
  }
  .parts {
    display: flex;
    gap: var(--sp-1);
    padding: var(--sp-2) var(--sp-6) 0;
  }
  .parts [aria-pressed="true"] {
    background: var(--s3);
  }
  .changes > :global(*) {
    flex: 1;
    min-width: 0;
  }
  footer {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    min-height: calc(var(--ctl) + 2 * var(--sp-3));
    padding: var(--sp-3) var(--sp-4) var(--sp-3) var(--sp-6);
    border-top: 1px solid var(--separator);
  }
  .bar {
    flex: 1;
    min-width: 0;
  }
  .kept {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .grow {
    flex: 1;
  }
  @media (forced-colors: active) {
    [role="tab"][aria-selected="true"] {
      border-bottom-color: Highlight;
    }
  }
</style>
