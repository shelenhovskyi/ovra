<script lang="ts">
// The access chip in the top bar (docs/specs/redesign-board.md, 2.2 and A1):
// visible with no task open, it says what new tasks of the project start
// with ("New tasks: Edit files"). Its menu sets that level for the project
// (running tasks keep theirs), leads to Settings > Access and stops every
// agent of the project at once. Beside it, while any task has full access,
// the loosened line (A5).
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { isBusy } from "../agents/status";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import type { AccessLevel, Project } from "../lib/protocol";
import { foldersOf } from "../policy/folders";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import AccessMenu from "./AccessMenu.svelte";
import FullAccessTasks from "./FullAccessTasks.svelte";
import { thisComputer } from "./here.svelte";
import { type Choice, inForce, levelsCount } from "./levels";
import { commandsReach, LEVEL_NAMES } from "./words";

let { project }: { project: Project } = $props();

const { transport } = useOvra();
const computer = thisComputer(transport);
const sessions = agentSessions(transport);
const policy = new ProjectPolicy(transport);

$effect(() => () => policy.dispose());
$effect(() => {
  const id = project.id;
  untrack(() => void policy.show(id));
});

let open = $state(false);
let stopping = $state(false);
let error = $state<string | null>(null);

const counts = $derived(levelsCount(computer.here, policy.unsandboxed));
const level = $derived(inForce(policy.newTasks, counts));
const running = $derived(sessions.inProject(project.id).filter((s) => isBusy(s.status)));
const stay = $derived(
  policy.rules ? foldersOf(policy.rules).flatMap((f) => (f.level === "write" ? [] : [f.folder])) : [],
);

async function choose(to: AccessLevel, how: Choice): Promise<void> {
  try {
    await policy.setNewTasks(
      to,
      how.optIn || how.commands || policy.unsandboxed,
      how.commands || (policy.unsandboxed && policy.unsandboxedCommands),
    );
  } catch (err) {
    throw new Error(reason(err));
  }
  open = false;
  announce(`New tasks in ${project.name} start with ${LEVEL_NAMES[to]}.`);
}

async function stopAll(): Promise<void> {
  stopping = true;
  error = null;
  const results = await Promise.allSettled(running.map((s) => sessions.stop(s.id)));
  stopping = false;
  const failed = results.filter((r) => r.status === "rejected").length;
  if (failed > 0) error = failed === 1 ? "1 agent did not stop." : `${failed} agents did not stop.`;
  else announce("Every agent of this project was asked to stop.");
}

function folders(): void {
  open = false;
  openSettings("access");
}
</script>

<FullAccessTasks {project} level={policy.newTasks} />
<span class="access">
  <button
    type="button"
    class="btn quiet sm"
    class:full={level === "full_access"}
    aria-haspopup="dialog"
    aria-expanded={open}
    disabled={policy.rules === null}
    data-testid="new-tasks-access"
    onclick={() => (open = !open)}
    ><Icon name={level === "full_access" ? "shield-alert" : "shield"} small /><span class="label">New tasks: {LEVEL_NAMES[level]}</span></button
  >
  {#if open}
    <div class="place" {@attach inside}>
      <Popover label="Access" onclose={() => (open = false)}>
        <AccessMenu
          heading="New tasks in {project.name} start with"
          levels={policy.levels}
          current={level}
          here={computer.here}
          {counts}
          commands={policy.unsandboxedCommands}
          commandsReach={commandsReach(computer.here, project.name)}
          project={project.name}
          stored={policy.newTasks}
          suggest={policy.suggested ? policy.newTasks : null}
          {stay}
          onchoose={choose}
        >
          <hr />
          <span class="row">
            <button
              type="button"
              class="btn quiet sm"
              disabled={stopping || running.length === 0}
              data-testid="stop-all-agents"
              onclick={() => void stopAll()}><Icon name="stop" small />Stop all agents</button
            >
            <button type="button" class="btn quiet sm" onclick={folders}
              >Folders and rules<Icon name="chevron-right" small /></button
            >
          </span>
          {#if error}<p class="error" role="alert">{error}</p>{/if}
        </AccessMenu>
      </Popover>
    </div>
  {/if}
</span>

<style>
  /* Full access for every new task is a loosened state: warm, as on the task's own chip. */
  .full {
    color: var(--warn);
  }
  .access {
    position: relative;
    display: inline-flex;
    min-width: 0;
  }
  .label {
    white-space: nowrap;
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(380px, 80vw);
    /* A short window: the menu scrolls inside, its last row never past the window's edge. */
    max-height: calc(100vh - var(--sp-16));
    overflow-y: auto;
    margin-top: var(--sp-1);
  }
  hr {
    width: 100%;
    margin: 0;
    border: 0;
    border-top: 1px solid var(--separator);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--btn-gap);
  }
  .error {
    margin: 0;
    color: var(--danger);
    font: var(--t-small);
  }
</style>
