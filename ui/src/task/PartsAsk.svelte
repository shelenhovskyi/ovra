<script lang="ts">
// What the task's footer says while its parts ask for approval (owner,
// 2026-12-04), by the Needs you list's rule: one request is answered right
// here, Deny or Allow once, in one line with the part's name and what it
// asks; Details opens the part's full card on the side's Parts tab. Several
// say how many and open Parts. Always allow and Deny with a reason stay on
// the full card.
import { taskMark } from "../access/levels";
import { agentSessions } from "../agents/sessions.svelte";
import { allowLabel, resultText } from "../approvals/box";
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { runsAway } from "../approvals/runs-in";
import Cut from "../kit/Cut.svelte";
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
  /** Opens the part's conversation on the side's Parts tab. */
  onopen: (part: string) => void;
  /** The request was answered: what that did, for the footer's result line. */
  onanswer: (said: string) => void;
} = $props();

const { transport, workspace } = useOvra();
const queue = approvalQueue(transport);
const sessions = agentSessions(transport);

const asks = $derived(queue.pending.filter((r) => parts.includes(r.session)));
const one = $derived(asks.length === 1 ? asks[0] : null);
const what = $derived(one ? toolAsk(one) : null);
const risk = $derived.by(() => {
  const info = one ? sessions.byId.get(one.session) : undefined;
  return info ? taskMark(info) : null;
});
const away = $derived(one ? runsAway(one, sessions.byId.get(one.session)?.mode, workspace.project) : "");

// Deny and Allow take a press only a moment after the request appeared, as on the full card.
let armed = $state(false);
$effect(() => {
  if (!one?.id) return;
  armed = false;
  const wait = setTimeout(() => (armed = true), ARM_MS);
  return () => clearTimeout(wait);
});
let failed = $state<string | null>(null);

async function answer(allow: boolean): Promise<void> {
  const request = one;
  if (!request || !armed) return;
  failed = null;
  const decision = allow ? "allow" : "deny";
  if (await queue.answer(request.id, decision)) onanswer(resultText(decision, { kind: "tool", request }));
  else failed = queue.error;
}

const line = $derived(
  parts.length > 1
    ? `${parts.length} parts want approval.`
    : asks.length > 1
      ? `${name(parts[0] ?? "")} wants ${asks.length} approvals.`
      : `${name(parts[0] ?? "")} wants approval.`,
);
</script>

<div class="card" data-testid="task-parts-ask" data-one={one ? "" : undefined}>
  {#if one && what}
    <span class="ask">
      <span class="what" title={what.whole || undefined}
        ><span class="name"><Cut text={name(one.session)} /></span>{" "}<span class="line"><Cut text={what.line} /></span
        >{#if away}<span class="risk"><Cut text={away} /></span>{/if}{#if risk}<span class="risk" data-testid="parts-ask-risk"
            >{risk}</span
          >{/if}</span
      >
      <span class="answers">
        <button type="button" class="btn quiet sm" onclick={() => onopen(one.session)}>Details</button>
        <button type="button" class="btn sm" aria-disabled={!armed} onclick={() => void answer(false)}>Deny</button>
        <button type="button" class="btn primary sm" aria-disabled={!armed} onclick={() => void answer(true)}
          >{allowLabel({ kind: "tool", request: one })}</button
        >
      </span>
    </span>
    {#if failed}<p class="failed" role="alert">{failed}</p>{/if}
  {:else}
    <span class="ask">
      <p class="line">{line}</p>
      <button type="button" class="btn primary sm" onclick={() => onopen(parts[0] ?? "")}>Open Parts</button>
    </span>
  {/if}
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
  .what {
    display: flex;
    flex: 1;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
    white-space: nowrap;
  }
  .name {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 40%;
  }
  .line,
  .failed {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .what .line {
    flex: 1 1 0;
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
