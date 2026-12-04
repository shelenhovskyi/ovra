<script lang="ts">
// An agent's settings request on its question card (docs/specs/settings-requests.md): each change
// in Settings' words, a change that loosens security in red with its risk, and Apply, which makes
// them as the person before the question is answered "Applied: ...". The agent itself changes nothing.
import { untrack } from "svelte";
import { thisComputer } from "../access/here.svelte";
import type { SessionInfo } from "../lib/protocol";
import type { SettingsChange } from "../lib/protocol/board";
import { ProjectPolicy } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import { AppliedSome, appliedAnswer, apply, describe, NOT_APPLIED } from "./changes";

let {
  changes,
  session,
  busy = false,
  onanswer,
}: {
  changes: SettingsChange[];
  /** The asking task: the one whose access, model and effort the changes name. */
  session: SessionInfo;
  busy?: boolean;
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
let error = $state<string | null>(null);

const lines = $derived(
  changes.map((change) =>
    describe(change, { session, newTasks: policy.rules ? policy.newTasks : null, here: computer.here }),
  ),
);

async function yes(): Promise<void> {
  applying = true;
  error = null;
  try {
    await apply(transport, session, changes);
    await onanswer(appliedAnswer(lines));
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
    <li class:risk={line.risk !== null} data-testid="settings-change">
      <span>{line.text}</span>
      {#if line.risk}<span class="why">{line.risk}</span>{/if}
    </li>
  {/each}
</ul>
{#if error}<p class="error" role="alert">{error}</p>{/if}
<span class="buttons">
  <button
    type="button"
    class="btn primary sm"
    disabled={busy || applying}
    data-testid="settings-apply"
    onclick={() => void yes()}>Apply</button
  >
  <button
    type="button"
    class="btn quiet sm"
    disabled={busy || applying}
    data-testid="settings-decline"
    onclick={() => void onanswer(NOT_APPLIED)}>Not now</button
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
  /* A change that loosens security says so in red, with what it risks. */
  .risk {
    color: var(--danger);
  }
  .why {
    font-size: var(--fs-ui-sm);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
