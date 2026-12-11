<script lang="ts">
// One row of what waits for the person, on the Coordinator page: the word
// and the task's name. A request to allow something and changes that wait
// for Keep open in the row itself, with the same approval box and decision
// bar as the task's own page, so the same rules hold (Keep waits until the
// changes were shown; Show changes opens the task with them). Anything else
// opens the task. After an answer given here the row says what it did, with
// Undo where a decision can be taken back, until the page goes.
import { tick } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import ApprovalBox from "../approvals/ApprovalBox.svelte";
import { runsIn } from "../approvals/runs-in";
import { reviewInbox } from "../inbox/reviews.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import type { SessionId } from "../lib/protocol";
import DecisionBar from "../review/DecisionBar.svelte";
import { barShows } from "../review/decision";
import { openReview } from "../review/open-review.svelte";
import { splitParts } from "../review/parts";
import UndoDecision from "../review/UndoDecision.svelte";
import { useOvra } from "../shell/context";
import { changesSide } from "../side/changes-width";
import TaskLine from "./TaskLine.svelte";
import { inline, type Said, type Wait } from "./waits";

let {
  lead,
  wait,
  said,
  title,
  atOnce = false,
  onsaid,
  onopen,
}: {
  /** The task, by the session its page opens on. */
  lead: SessionId;
  /** What of it waits; null once an answer given here settled it. */
  wait: Wait | null;
  /** What the last answer given in this row did. */
  said: Said | null;
  title: string;
  /** In the Coordinator's conversation: changes that wait open at once too, so Keep is one press. */
  atOnce?: boolean;
  onsaid: (said: Said) => void;
  /** The row opened or closed: the page keeps an open row while its answer goes through. */
  onopen: (open: boolean) => void;
} = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const inbox = reviewInbox(transport);

/** An approval opens at once: what is asked and why, with Allow and Deny, never only a link (owner, 2026-12-07). */
const opensAtOnce = (w: Wait | null) =>
  w !== null && (inline(w.need) === "approval" || (atOnce && inline(w.need) !== null));
// svelte-ignore state_referenced_locally
let open = $state(opensAtOnce(wait));
// svelte-ignore state_referenced_locally
if (open) onopen(true);
/**
 * What the row draws: what waits, or, in an open row, what waited until its
 * answer is told, so the box that took the press keeps its place and focus.
 */
let last = $state<Wait | null>(null);
$effect.pre(() => {
  if (wait) last = wait;
});
/** Ovra kept the changes that waited here itself: nothing is left to answer, and its report says so. */
const keptByOvra = $derived.by(() => {
  const need = last?.need;
  if (wait || need?.what !== "review") return false;
  const now = inbox.items.find((i) => i.id === need.review.id);
  return now?.state === "approved" && now.auto_kept;
});
const shown = $derived(wait ?? (open && !said && !keptByOvra ? last : null));
$effect(() => {
  if (keptByOvra && open) {
    open = false;
    onopen(false);
  }
});
const kind = $derived(shown ? inline(shown.need) : null);
const decides = $derived(kind === "review" || (shown === null && said?.review === true));

/** The task's review, as its own page draws it: a split task's parts are decided together. */
const review = $derived(
  decides ? openReview(inbox, lead, (s) => sessions.transcriptOf(s), splitParts(sessions, inbox, lead)) : null,
);
$effect(() => {
  const held = review;
  return () => held?.close();
});
/**
 * What the row opens in place. The decision bar draws only when it has
 * something to decide (`barShows`, the bar's own rule): until then the row
 * opens the task, never an empty card under its title.
 */
const how = $derived(
  kind === "review" && !(review && barShows(review.items, (s) => sessions.taskUndecided(s))) ? null : kind,
);

/** Show changes: the task opens with its changes, where they can be read. */
function show(): void {
  workspace.openTask(lead);
  workspace.setSide(changesSide());
}

let row = $state<HTMLElement>();

function press(): void {
  if (!how) {
    workspace.openTask(lead);
    return;
  }
  open = !open;
  onopen(open);
  // The opened row shows whole, with its answers, not cut off at the edge of the conversation.
  if (open) void tick().then(() => row?.scrollIntoView?.({ block: "nearest" }));
}
</script>

<div class="wait" data-testid="coordinator-wait" bind:this={row}>
  {#if shown}
    <TaskLine {title} word={null} label={shown.word} expanded={how ? open : undefined} hook={false} onclick={press} />
    {#if open && how}
      {@const need = shown.need}
      <div class="inline">
        {#if need.what === "tool"}
          <ApprovalBox
            asked={{ kind: "tool", request: need.request }}
            compact
            runs={runsIn(need.request, sessions.byId.get(need.request.session)?.mode, workspace.project)}
            onanswer={(_, __, text) => onsaid({ text, review: false })}
          />
        {:else if need.what === "site"}
          <ApprovalBox
            asked={{ kind: "site", ask: need.ask }}
            compact
            onanswer={(_, __, text) => onsaid({ text, review: false })}
          />
        {:else if review}
          <DecisionBar
            {review}
            {sessions}
            keys={false}
            onshow={show}
            onask={review.split ? () => workspace.openTask(lead) : undefined}
            ondecided={(text) => onsaid({ text, review: true })}
          />
        {/if}
      </div>
    {/if}
  {:else if said}
    <div class="done">
      <TaskLine {title} word={null} onclick={() => workspace.openTask(lead)} />
      {#if review}<UndoDecision {review} />{/if}
    </div>
    {#if said.text}<div class="inline"><ResultLine text={said.text} /></div>{/if}
  {/if}
</div>

<style>
  /* What a line opens sits under its title, in the column the title starts. */
  .wait {
    --line-indent: 0;
  }
  .wait:has(:global(.hook)) {
    --line-indent: calc(var(--sp-1) + 14px + var(--sp-2));
  }
  .inline {
    margin: var(--sp-1) 0 var(--sp-3) var(--line-indent);
  }
  /* The warm card already insets it: the decision bar adds no panel padding of its own. */
  .inline > :global([data-testid="review-decision"]) {
    padding: 0;
  }
  /* The card it stands in is the frame: no box in a box (owner picked E, 2026-12-10). */
  .inline > :global([data-testid="approval-box"]:not(:focus)) {
    padding: 0;
    background: none;
    box-shadow: none;
  }
  .done {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
  }
</style>
