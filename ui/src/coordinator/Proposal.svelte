<script lang="ts">
// A task the Coordinator proposed and that waits for the person's Start
// (Decides set to Checks with you, ADR 0028): in what waits, with the
// person's own words, the access level it would start with, Start and Not now.
// Not now leaves a line in the conversation whose Start still starts it.
import { untrack } from "svelte";
import { thisComputer } from "../access/here.svelte";
import { inForce, levelsCount } from "../access/levels";
import { LEVEL_NAMES } from "../access/words";
import type { Project } from "../lib/protocol";
import { ProjectPolicy } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";

let {
  project,
  text,
  onstart,
  onnotnow,
}: {
  project: Project;
  /** The person's line the task is for. */
  text: string;
  onstart: () => void;
  onnotnow: () => void;
} = $props();

const { transport } = useOvra();
const computer = thisComputer(transport);
const policy = new ProjectPolicy(transport);
$effect(() => () => policy.dispose());
$effect(() => {
  const id = project.id;
  untrack(() => void policy.show(id));
});
const level = $derived(policy.rules ? inForce(policy.newTasks, levelsCount(computer.here, policy.unsandboxed)) : null);
</script>

<div class="proposal" data-testid="coordinator-proposal">
  <p class="what"><span class="q">Start “{text}”?</span>{#if level}<span class="level"> {LEVEL_NAMES[level]}</span>{/if}</p>
  <span class="buttons">
    <!-- The main button rightmost, as on macOS. -->
    <button type="button" class="btn quiet sm" onclick={onnotnow}>Not now</button>
    <button type="button" class="btn primary sm" onclick={onstart}>Start</button>
  </span>
</div>

<style>
  .proposal {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-2) var(--sp-3);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
  }
  .what {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .q {
    overflow-wrap: anywhere;
  }
  /* Svelte trims the space inside its span. */
  .level {
    margin-left: 0.4em;
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .buttons {
    display: inline-flex;
    flex: none;
    gap: var(--btn-gap);
  }
</style>
