<script lang="ts">
// One row of what waits for the person, on the Coordinator page: the word
// and the task's name. A request to allow something and changes that wait
// for Keep open in the row itself, with the same approval box and decision
// bar as the task's own page, so the same rules hold (Keep waits until the
// changes were shown; Show changes opens the task with them). Anything else
// opens the task. After an answer given here the row says what it did, with
// Undo where a decision can be taken back, until the page goes.
import { agentSessions } from "../agents/sessions.svelte";
import ApprovalBox from "../approvals/ApprovalBox.svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import type { SessionId } from "../lib/protocol";
import DecisionBar from "../review/DecisionBar.svelte";
import { openReview } from "../review/open-review.svelte";
import { splitParts } from "../review/parts";
import UndoDecision from "../review/UndoDecision.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { changesSide } from "../side/changes-width";
import { inline, type Said, type Wait } from "./waits";

let {
  lead,
  wait,
  said,
  title,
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
  onsaid: (said: Said) => void;
  /** The row opened or closed: the page keeps an open row while its answer goes through. */
  onopen: (open: boolean) => void;
} = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const inbox = reviewInbox(transport);

let open = $state(false);
/**
 * What the row draws: what waits, or, in an open row, what waited until its
 * answer is told, so the box that took the press keeps its place and focus.
 */
let last: Wait | null = null;
const shown = $derived.by(() => {
  if (wait) last = wait;
  return wait ?? (open && !said ? last : null);
});
const how = $derived(shown ? inline(shown.need) : null);
const decides = $derived(how === "review" || (shown === null && said?.review === true));

/** The task's review, as its own page draws it: a split task's parts are decided together. */
const review = $derived(
  decides
    ? openReview(inbox, lead, () => sessions.transcripts.get(lead) ?? [], splitParts(sessions, inbox, lead))
    : null,
);
$effect(() => {
  const held = review;
  return () => held?.close();
});

/** Where a request runs, as the task's page says it; nothing for a session not known yet. */
function runsIn(id: SessionId): string {
  const name = workspace.project?.name ?? "the project";
  const mode = sessions.byId.get(id)?.mode;
  if (mode === "direct") return `your folder ${name}`;
  if (mode === "research") return `your folder ${name}, reading only`;
  return mode === "isolated" ? `its copy of ${name}` : "";
}

/** Show changes: the task opens with its changes, where they can be read. */
function show(): void {
  workspace.openTask(lead);
  workspace.setSide(changesSide());
}

function press(): void {
  if (!how) {
    workspace.openTask(lead);
    return;
  }
  open = !open;
  onopen(open);
}
</script>

<div class="wait" data-testid="coordinator-wait">
  {#if shown}
    <button type="button" class="row" aria-expanded={how ? open : undefined} onclick={press}>
      <span class="w">{shown.word}</span>
      <span class="t" {title}>{title}</span>
      <span class="chev" class:down={open}><Icon name="chevron-right" small /></span>
    </button>
    {#if open && how}
      {@const need = shown.need}
      <div class="inline">
        {#if need.what === "tool"}
          <ApprovalBox
            asked={{ kind: "tool", request: need.request }}
            compact
            runs={runsIn(need.request.session)}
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
    <div class="row done">
      <span class="t" {title}>{title}</span>
      {#if review}<UndoDecision {review} />{/if}
    </div>
    <div class="inline"><ResultLine text={said.text} /></div>
  {/if}
</div>

<style>
  .wait {
    overflow: hidden;
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--ctl-lg);
    padding: 0 var(--sp-4);
    color: var(--text);
    font: var(--t-body);
    text-align: start;
    background: none;
    border: 0;
  }
  button.row:hover {
    background: var(--s3);
  }
  .w {
    flex: none;
    color: var(--waits);
  }
  .t {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .chev {
    display: inline-flex;
    flex: none;
    color: var(--text-2);
  }
  .chev.down {
    transform: rotate(90deg);
  }
  .inline {
    padding: 0 var(--sp-4) var(--sp-3);
  }
  .done + .inline {
    margin-top: calc(-1 * var(--sp-2));
  }
  :focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
</style>
