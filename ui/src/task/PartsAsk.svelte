<script lang="ts">
// What the task's footer says while its parts ask for approval (owner,
// 2026-12-04): each request is answered right here, Deny or Allow once, the
// part's name on its first line and what it asks on the second (owner,
// 2026-12-08), so neither cuts the other, the buttons right of both; Details
// opens the part in the centre, its full card there. Only the first row's Allow is the
// primary, so the eye lands on one (Paper round, item 3). Past SHOWN requests the rest are a
// count and Open next (the next waiting agent in the centre). Always allow and Deny with a reason stay on the
// full card.

import { SvelteSet } from "svelte/reactivity";
import { taskMark } from "../access/levels";
import { agentSessions } from "../agents/sessions.svelte";
import { allowLabel, resultText } from "../approvals/box";
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { runsAway } from "../approvals/runs-in";
import Cut from "../kit/Cut.svelte";
import type { PermissionRequest } from "../lib/protocol";
import { toolAsk } from "../needs/rows";
import { useOvra } from "../shell/context";

let {
  parts,
  name,
  onopen,
  onanswer,
}: {
  /** The parts whose requests wait, first first. */
  parts: string[];
  /** A part's name as its row in Parts says it. */
  name: (part: string) => string;
  /** Opens the part's conversation in the centre. */
  onopen: (part: string) => void;
  /** The request was answered: what that did, for the footer's result line. */
  onanswer: (said: string) => void;
} = $props();

const { transport, workspace } = useOvra();
const queue = approvalQueue(transport);
const sessions = agentSessions(transport);

const asks = $derived(queue.pending.filter((r) => parts.includes(r.session)));
/** Requests answered in place; more stay a count and Open next. */
const SHOWN = 3;
const shown = $derived(asks.slice(0, SHOWN));
const more = $derived(asks.length - shown.length);

function riskOf(request: PermissionRequest): string | null {
  const info = sessions.byId.get(request.session);
  return info ? taskMark(info) : null;
}

// Deny and Allow take a press only a moment after the request appeared, as on the full card.
const armed = new SvelteSet<string>();
const timers = new Map<string, ReturnType<typeof setTimeout>>();
$effect(() => {
  for (const request of shown) {
    if (timers.has(request.id)) continue;
    timers.set(
      request.id,
      setTimeout(() => armed.add(request.id), ARM_MS),
    );
  }
});
$effect(() => () => {
  for (const timer of timers.values()) clearTimeout(timer);
});
let failed = $state<string | null>(null);

async function answer(request: PermissionRequest, allow: boolean): Promise<void> {
  if (!armed.has(request.id)) return;
  failed = null;
  const decision = allow ? "allow" : "deny";
  // The footer's result line takes the bar's place: only once no other request waits under it.
  const last = asks.length === 1;
  if (!(await queue.answer(request.id, decision))) failed = queue.error;
  else if (last) onanswer(resultText(decision, { kind: "tool", request }));
}
</script>

<div class="card" data-testid="task-parts-ask" data-one={asks.length === 1 ? "" : undefined}>
  {#each shown as request, at (request.id)}
    {@const what = toolAsk(request)}
    {@const away = runsAway(request, sessions.byId.get(request.session)?.mode, workspace.project)}
    {@const risk = riskOf(request)}
    <span class="ask" data-testid="parts-ask-row">
      <span class="what" title={what.whole || undefined}
        ><span class="name"><Cut text={name(request.session)} /></span>{" "}<span class="sub"
          ><span class="line"><Cut text={what.line} /></span>{#if away}<span class="risk"><Cut text={away} /></span>{/if}{#if risk}<span
              class="risk"
              data-testid="parts-ask-risk">{risk}</span
            >{/if}</span
        ></span
      >
      <span class="answers">
        <button type="button" class="btn quiet sm" onclick={() => onopen(request.session)}>Details</button>
        <button type="button" class="btn sm" aria-disabled={!armed.has(request.id)} onclick={() => void answer(request, false)}
          >Deny</button
        >
        <button
          type="button"
          class="btn sm"
          class:primary={at === 0}
          aria-disabled={!armed.has(request.id)}
          onclick={() => void answer(request, true)}>{allowLabel({ kind: "tool", request })}</button
        >
      </span>
    </span>
  {/each}
  {#if more > 0}
    <span class="ask">
      <p class="line">{more === 1 ? "1 more request" : `${more} more requests`}</p>
      <button type="button" class="btn sm" onclick={() => onopen(asks[SHOWN]?.session ?? "")}>Open next</button>
    </span>
  {/if}
  {#if failed}<p class="failed" role="alert">{failed}</p>{/if}
</div>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0;
    padding: var(--sp-3);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
    background: var(--s1);
  }
  .ask {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--btn-gap);
    min-width: 0;
  }
  /* Who asks on the first line, what it asks under it. */
  .what {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    white-space: nowrap;
  }
  .name {
    min-width: 0;
  }
  .sub {
    display: flex;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
  }
  .line,
  .failed {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .sub .line {
    flex: 0 1 auto;
    min-width: 0;
  }
  /* Warm only where it is a risk, as in the Needs you list. */
  .risk {
    flex: 0 1 auto;
    min-width: 0;
    color: var(--warn);
    font: var(--t-caption);
  }
  .failed {
    color: var(--danger);
  }
  .answers {
    display: flex;
    flex: none;
    gap: var(--btn-gap);
  }
</style>
