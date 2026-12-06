<script lang="ts">
// An agent's settings request on its question card (docs/specs/settings-requests.md): each change
// in Settings' words, a change that loosens security with its risk in one quiet line (owner
// 2026-12-06: said once, not in red), and Apply, which makes them as the person before the
// question is answered "Applied: ...". The agent itself changes nothing. A card whose title
// already names its one change shows only the risk; the card's own "Other" joins the buttons.
import { type Snippet, untrack } from "svelte";
import { thisComputer } from "../access/here.svelte";
import { isEnded } from "../agents/status";
import { ARM_MS } from "../approvals/queue.svelte";
import type { SessionInfo } from "../lib/protocol";
import type { SettingsChange } from "../lib/protocol/board";
import { ProjectPolicy } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import { AppliedSome, appliedAnswer, apply, describe, NOT_APPLIED, WIDE_RISK } from "./changes";

let {
  changes,
  session,
  busy = false,
  titled = false,
  agreement = false,
  onanswer,
  more,
}: {
  changes: SettingsChange[];
  /** The asking task: the one whose access, model and effort the changes name. */
  session: SessionInfo;
  busy?: boolean;
  /** The card's title already says the one change: only its risk shows here. */
  titled?: boolean;
  /** An agreement (`propose_agreement`): Agree grants its items, its sites in the task's browser alone. */
  agreement?: boolean;
  /** The card's own buttons (its "Other"), on the same row as Apply. */
  more?: Snippet;
  /** Answers the question with these words, once the changes are made or declined. */
  onanswer: (text: string) => Promise<void>;
} = $props();

const { transport } = useOvra();
const computer = thisComputer(transport);
const policy = new ProjectPolicy(transport);
$effect(() => () => policy.dispose());
$effect(() => {
  const project = session.project;
  untrack(() => void policy.show(project));
});

let applying = $state(false);
/** A press this soon after the card appeared is not meant for it, as on approvals. */
let armed = $state(false);
$effect(() => {
  const wait = setTimeout(() => (armed = true), ARM_MS);
  return () => clearTimeout(wait);
});
let error = $state<string | null>(null);

const now = $derived({ session, newTasks: policy.rules ? policy.newTasks : null, here: computer.here });
const lines = $derived(changes.map((change) => describe(change, now)));
/** A site goes to the task's browser alone; the whole project's list is the second choice. */
const sites = $derived(!agreement && changes.some((c) => c.key === "site" && !c.commands));

/** Only calls Claude's check stopped: the buttons say what they do to that call. */
const once = $derived(changes.every((c) => c.key === "once"));

/** The asking task stopped: nothing it asked for is needed until it goes on, so Apply changes nothing. */
const ended = $derived(isEnded(session.status));

async function yes(wide = false): Promise<void> {
  if (!armed || ended) return;
  applying = true;
  error = null;
  try {
    await apply(transport, session, changes, wide);
    await onanswer(appliedAnswer(wide ? changes.map((change) => describe(change, now, true)) : lines));
  } catch (err) {
    const made = err instanceof AppliedSome ? err.made : 0;
    error = made > 0 ? `${made} of ${changes.length} applied, then: ${errorText(err)}` : errorText(err);
  } finally {
    applying = false;
  }
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
</script>

<ul class="changes" data-testid="settings-request">
  {#each lines as line, i (i)}
    {#if !(titled && lines.length === 1 && !line.risk)}
      <li data-testid="settings-change">
        {#if !(titled && lines.length === 1)}<span class="text">{line.text}</span>{/if}
        {#if line.risk}<span class="why">{line.risk}</span>{/if}
      </li>
    {/if}
  {/each}
</ul>
{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if ended}<p class="ended" data-testid="settings-ended">Its task stopped.</p>{/if}
<!-- Right-aligned, the main button rightmost, as on macOS; the card's "Other" first. -->
<span class="buttons">
  {@render more?.()}
  {#if sites}
    <button
      type="button"
      class="btn quiet sm"
      disabled={busy || applying || ended}
      aria-disabled={!armed}
      title={WIDE_RISK}
      data-testid="settings-apply-project"
      onclick={() => void yes(true)}>Whole project</button
    >
  {/if}
  <button
    type="button"
    class="btn quiet sm"
    disabled={busy || applying}
    data-testid="settings-decline"
    onclick={() => void onanswer(NOT_APPLIED)}>{once ? "No" : "Not now"}</button
  >
  <button
    type="button"
    class="btn primary sm"
    disabled={busy || applying || ended}
    aria-disabled={!armed}
    data-testid="settings-apply"
    onclick={() => void yes()}>{once ? "Just this once" : agreement ? "Agree" : "Apply"}</button
  >
</span>

<style>
  .changes {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .changes li {
    display: flex;
    flex-direction: column;
  }
  /* A command runs as written: its spaces show as they are. */
  .text {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .ended {
    margin: 0;
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  /* What a looser change risks: said once, quietly, beside Apply. */
  .why {
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
