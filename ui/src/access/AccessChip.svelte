<script lang="ts">
// A task's access chip in its sheet's header (docs/specs/redesign-board.md,
// A1): the level its calls are decided by, and beside it how its agent runs
// when that is a risk ("No sandbox", "Network open": the marks the approval
// box used to carry live here, next to every request of the task). Its menu
// changes the level of the whole task, the coordinator and every part.
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { announce } from "../kit/announce.svelte";
import Popover from "../kit/Popover.svelte";
import type { AccessLevel, SessionInfo } from "../lib/protocol";
import { foldersOf } from "../policy/folders";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import AccessMenu from "./AccessMenu.svelte";
import { thisComputer } from "./here.svelte";
import { followers, inForce, LADDER, levelsCount, offered, riskMark, taskHere, taskLevel } from "./levels";
import { LEVEL_NAMES, OWN_FOLDER, optInReach } from "./words";

/** `label`: a plain button with these words in the chip's place, as an approval's "Change access...". */
let { session, label }: { session: SessionInfo; label?: string } = $props();

const { transport, workspace } = useOvra();
const computer = thisComputer(transport);
const sessions = agentSessions(transport);
const queue = approvalQueue(transport);
const policy = new ProjectPolicy(transport);

$effect(() => () => policy.dispose());
$effect(() => {
  const project = session.project;
  untrack(() => void policy.show(project));
});

let open = $state(false);

/** The task's own sandbox decides what holds for it, not only the computer's. */
const here = $derived(taskHere(computer.here, session));
const counts = $derived(levelsCount(here, policy.unsandboxed));
const stored = $derived(taskLevel(session, policy.newTasks));
const level = $derived(inForce(stored, counts, session.mode));
const levels = $derived(offered(session.mode, LADDER));
/** Other running tasks that follow the project's level and would start to count with the yes. */
const follow = $derived(
  followers(
    sessions.inProject(session.project).filter((s) => s.id !== session.id),
    (id) => sessions.roles.get(id)?.kind === "worker",
  ),
);
const mark = $derived(riskMark(session));
/** The task's sessions: its coordinator and every part. */
const task = $derived(new Set([session.id, ...sessions.workers(session.id)]));
const waiting = $derived(queue.pending.filter((r) => task.has(r.session)));
const stay = $derived(
  policy.rules ? foldersOf(policy.rules).flatMap((f) => (f.level === "write" ? [] : [f.folder])) : [],
);

async function choose(to: AccessLevel, how: { runWaiting: boolean; optIn: boolean }): Promise<void> {
  try {
    // The task's level first: harmless while levels do not count, so a refusal
    // leaves the project's yes untouched.
    await transport.call({
      method: "agents.set_access",
      params: { session: session.id, level: to, ...(how.runWaiting ? { run_waiting: waiting.map((r) => r.id) } : {}) },
    });
    if (how.optIn) await policy.setLevelsWithoutSandbox(true);
  } catch (err) {
    throw new Error(reason(err));
  }
  open = false;
  announce(`${session.title} now has ${LEVEL_NAMES[to]}.`);
}
</script>

{#if levels.length > 0}
  <span class="access">
    <button
      type="button"
      class="btn quiet sm chip"
      aria-haspopup="dialog"
      aria-expanded={open}
      title="What this task may do without asking"
      data-testid={label ? "change-access" : "task-access"}
      onclick={() => (open = !open)}
      >{#if label}{label}{:else}<Icon name={level === "full_access" ? "shield-alert" : "shield"} small />{LEVEL_NAMES[level]}{#if mark}<span
          class="risk"
          data-testid="task-access-risk">· {mark}</span
        >{/if}{/if}</button
    >
    {#if open}
      <div class="place">
        <Popover label="Access" onclose={() => (open = false)}>
          <AccessMenu
            heading="What this task may do without asking"
            {levels}
            current={level}
            {here}
            {counts}
            stored={session.mode === "direct" ? null : stored}
            reach={optInReach(here, workspace.project?.name ?? "this project", policy.newTasks, follow)}
            waiting={{ count: waiting.length, commands: waiting.every((r) => r.tool === "Bash") }}
            note={session.mode === "direct" ? OWN_FOLDER : null}
            {stay}
            onchoose={choose}
          />
        </Popover>
      </div>
    {/if}
  </span>
{/if}

<style>
  .access {
    position: relative;
    display: inline-flex;
    min-width: 0;
  }
  .chip {
    min-width: 0;
    white-space: nowrap;
  }
  /* Warm only where it is a risk (P0-3): the mark, not the level. */
  .risk {
    color: var(--warn);
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(380px, 80vw);
    margin-top: var(--sp-1);
  }
</style>
