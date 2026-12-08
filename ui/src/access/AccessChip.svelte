<script lang="ts">
// A task's access chip in its sheet's header (docs/specs/redesign-board.md,
// A1): the level its calls are decided by, and beside it "Network open" when
// its sandbox lets the network through. "No sandbox" is the computer's, said
// once by the Coordinator's setup line and Setup check, not on every task.
// Its menu changes the level of the whole task, the coordinator and every part.
// `look` "differs" draws a button only while the task's level differs from
// the project's (Bypass has its own red mark), and "none" never: a task's More
// menu opens it (`open`) and names the level (`label`), so the header stays the
// title and its state. Under a reply box ("word") it is the level's name in
// quiet text, as Claude's own box says "Auto" (owner, 2026-12-08).
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import type { AccessLevel, SessionInfo } from "../lib/protocol";
import { foldersOf } from "../policy/folders";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import AccessMenu from "./AccessMenu.svelte";
import { thisComputer } from "./here.svelte";
import { type Choice, inForce, levelsCount, offered, outside, taskHere, taskLevel, taskMark } from "./levels";
import { commandsReach, LEVEL_NAMES, MARK_MEANS, OWN_FOLDER, optInReach, PARTS_USE } from "./words";

let {
  session,
  look = "chip",
  open = $bindable(false),
  label = $bindable(""),
}: {
  session: SessionInfo;
  /** How its own button shows; without one something else sets `open`. */
  look?: "chip" | "differs" | "word" | "none";
  open?: boolean;
  /** "Access: Full access", for the menu item that opens it; empty while no level is offered. */
  label?: string;
} = $props();

const { transport, workspace } = useOvra();
const computer = thisComputer(transport);
const sessions = agentSessions(transport);
const queue = approvalQueue(transport);
const policy = new ProjectPolicy(transport);

$effect(() => () => policy.dispose());
// The project, not the session: the session is a new object at every step the agent takes.
const project = $derived(session.project);
$effect(() => {
  const id = project;
  untrack(() => void policy.show(id));
});

/** The task's own sandbox decides what holds for it, not only the computer's. */
const here = $derived(taskHere(computer.here, session));
/**
 * Where the task's edits and commands happen: a coordinator only reads and hands
 * the work to its parts, each in its own copy, so its task is decided as theirs.
 */
const mode = $derived(sessions.roles.get(session.id)?.kind === "coordinator" ? "isolated" : session.mode);
const counts = $derived(levelsCount(here, policy.unsandboxed));
const stored = $derived(taskLevel(session, policy.newTasks));
const level = $derived(inForce(stored, counts, mode));
const levels = $derived(offered(mode, policy.levels));
const mark = $derived(taskMark(session));
/** Not the project's level for new tasks: the header says so. */
const differs = $derived(
  policy.rules !== null && level !== "bypass" && level !== inForce(policy.newTasks, counts, mode),
);
/** A split task: its coordinator hands the level to its parts. */
const split = $derived(sessions.roles.get(session.id)?.kind === "coordinator");
$effect.pre(() => {
  label = levels.length > 0 ? `Access: ${LEVEL_NAMES[level]}${mark ? ` · ${mark}` : ""}` : "";
});
/** The task's sessions: its coordinator and every part. */
const task = $derived(new Set([session.id, ...sessions.workers(session.id)]));
const waiting = $derived(queue.pending.filter((r) => task.has(r.session)));
const stay = $derived(
  policy.rules ? foldersOf(policy.rules).flatMap((f) => (f.level === "write" ? [] : [f.folder])) : [],
);

async function choose(to: AccessLevel, how: Choice): Promise<void> {
  try {
    // The task's level first: harmless while levels do not count, so a refusal
    // leaves the project's yes untouched.
    await transport.call({
      method: "agents.set_access",
      params: { session: session.id, level: to, ...(how.runWaiting ? { run_waiting: waiting.map((r) => r.id) } : {}) },
    });
    // Both yeses in one change; the second press needs levels on, so it brings them.
    if (how.optIn || how.commands)
      await policy.setLevelsWithoutSandbox(true, how.commands || (policy.unsandboxed && policy.unsandboxedCommands));
  } catch (err) {
    throw new Error(reason(err));
  }
  open = false;
  announce(`${session.title} now has ${LEVEL_NAMES[to]}.`);
}
</script>

{#if levels.length > 0}
  <span class="access">
    {#if look === "word"}<button
      type="button"
      class="btn quiet sm msg-word"
      class:tone-warn={level === "full_access"}
      class:tone-danger={level === "bypass"}
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-label={label}
      title="What this task may do without asking"
      data-testid="task-access"
      onclick={() => (open = !open)}>{LEVEL_NAMES[level]}</button
      >{:else if look === "chip" || (look === "differs" && differs)}<button
      type="button"
      class="btn quiet sm chip"
      class:full={level === "full_access"}
      class:bypass={level === "bypass"}
      aria-haspopup="dialog"
      aria-expanded={open}
      title="What this task may do without asking"
      data-testid="task-access"
      onclick={() => (open = !open)}
      ><Icon name={outside(level) ? "shield-alert" : "shield"} small />Access: {LEVEL_NAMES[level]}{#if mark}<span
          class="risk"
          title={MARK_MEANS[mark] ?? mark}
          data-testid="task-access-risk">· {mark}</span
        >{/if}</button
      >{/if}
    {#if open}
      <!-- It scrolls inside, never past the window. -->
      <div class="place" class:up={look === "word"} {@attach inside}>
        <Popover label="Access" onclose={() => (open = false)}>
          <AccessMenu
            heading="What this task may do without asking"
            {levels}
            current={level}
            {here}
            {counts}
            commands={policy.unsandboxedCommands}
            commandsReach={commandsReach(here, workspace.project?.name ?? "this project")}
            stored={mode === "direct" ? null : stored}
            direct={mode === "direct"}
            reach={optInReach(here, workspace.project?.name ?? "this project", policy.newTasks)}
            waiting={{ count: waiting.length, commands: waiting.every((r) => r.tool === "Bash") }}
            note={mode === "direct" ? OWN_FOLDER : split ? PARTS_USE : null}
            {stay}
            onsandbox={computer.switch === false ? () => computer.setSandbox(true) : null}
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
  .chip,
  .msg-word {
    min-width: 0;
    white-space: nowrap;
  }
  /*
   * Warm means it needs the person: Full access, a loosened state, is warm;
   * how the agent runs is a fact in a quieter grey, said in its tooltip.
   */
  .chip.full {
    color: var(--warn);
  }
  /* Nothing asks at Bypass: red, the loosest state there is. */
  .chip.bypass {
    color: var(--danger);
  }
  .risk {
    color: var(--text-2);
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(380px, 80vw);
    max-height: 70vh;
    overflow-y: auto;
    margin-top: var(--sp-1);
  }
  .place.up {
    top: auto;
    bottom: 100%;
    margin: 0 0 var(--sp-1);
  }
</style>
