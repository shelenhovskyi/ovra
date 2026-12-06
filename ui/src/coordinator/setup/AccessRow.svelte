<script lang="ts">
// "Access for new tasks" on the setup page: the level new tasks of the
// project start with, its menu under the button (access/NewTasksAccess).
import { untrack } from "svelte";
import { thisComputer } from "../../access/here.svelte";
import { inForce, levelsCount } from "../../access/levels";
import NewTasksAccess from "../../access/NewTasksAccess.svelte";
import { LEVEL_NAMES } from "../../access/words";
import type { Project } from "../../lib/protocol";
import { ProjectPolicy } from "../../policy/policy.svelte";
import { useOvra } from "../../shell/context";
import Icon from "../../shell/Icon.svelte";

const { project }: { project: Project } = $props();
const { transport } = useOvra();
const computer = thisComputer(transport);
const policy = new ProjectPolicy(transport);
let open = $state(false);

$effect(() => () => policy.dispose());
$effect(() => {
  const id = project.id;
  untrack(() => void policy.show(id));
});

const level = $derived(
  policy.rules === null ? null : inForce(policy.newTasks, levelsCount(computer.here, policy.unsandboxed)),
);
</script>

<div class="row">
  <span class="name" id="setup-access">Access for new tasks</span>
  <span class="place">
    <button
      type="button"
      class="btn sm"
      aria-haspopup="menu"
      aria-expanded={open}
      aria-describedby="setup-access"
      data-testid="setup-access"
      disabled={level === null}
      onclick={() => (open = !open)}>{level ? LEVEL_NAMES[level] : "…"}<Icon name="chevron" small /></button
    >
    <NewTasksAccess {project} bind:open />
  </span>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--gap-ctl);
  }
  .place {
    position: relative;
    display: inline-flex;
  }
</style>
