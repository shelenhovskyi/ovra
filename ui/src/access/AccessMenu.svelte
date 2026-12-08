<script lang="ts">
// The access levels as a menu (docs/specs/redesign-board.md, A1 and A2), for
// one task or for the project's new tasks: Ask first, Auto and Bypass, like
// Claude's own modes (owner, 2026-12-08), with Edit files and Work alone
// folded under "Sandbox levels" where `fold` says so (Settings > Access) and
// the core offers them; the grey sandbox line that never goes away. A level that
// loosens what nothing contains takes a second press in a risk box drawn in
// place of nothing (the levels stay where they are, inert); Escape there
// closes only the box and gives the focus back to the level that opened it.
// Choosing a level never answers a waiting request unless the box says so
// above its button ("The 1 waiting command then runs.").
import type { Snippet } from "svelte";
import type { AccessLevel } from "../lib/protocol";
import Icon from "../shell/Icon.svelte";
import type { IconName } from "../shell/icons";
import { type Choice, sandboxOnly } from "./levels";
import {
  alsoRuns,
  confirmLabel,
  type Here,
  LEVEL_NAMES,
  levelLine,
  RUNNING_KEEP,
  riskSentence,
  SANDBOX_OFFER,
  SCHEDULED,
  sandboxSentence,
  stayLine,
  suggested,
  type Waiting,
} from "./words";

let {
  heading,
  levels,
  current,
  here,
  counts,
  commands = false,
  waiting = { count: 0, commands: true },
  project = null,
  suggest = null,
  note = null,
  stay = [],
  stored = null,
  direct = false,
  reach = null,
  commandsReach = null,
  onsandbox = null,
  sandboxBelow = false,
  fold = false,
  onchoose,
  children,
}: {
  heading: string;
  /** The levels offered, from the strictest. */
  levels: AccessLevel[];
  /** The level in force. */
  current: AccessLevel;
  here: Here;
  /** Whether levels above Ask first count here (a sandbox, or the person's yes). */
  counts: boolean;
  /** Work alone runs plain commands without a sandbox (`Policy.unsandboxed_commands`). */
  commands?: boolean;
  /** The task's requests that wait; none for the project's new tasks. */
  waiting?: Waiting;
  /** For the project's new tasks: its name (the heading says it); the box says running tasks keep theirs. */
  project?: string | null;
  /** The level marked as suggested. */
  suggest?: AccessLevel | null;
  /** Why fewer levels are offered. */
  note?: string | null;
  /** Folders whose stricter rules stay at Auto. */
  stay?: string[];
  /** The level as stored, when it differs from the one in force (it counts once levels are on). */
  stored?: AccessLevel | null;
  /** The task works in the person's project folder itself, not a copy. */
  direct?: boolean;
  /** What the yes to levels without a sandbox changes beyond this menu, said in the box. */
  reach?: string | null;
  /** What the second press for commands at Work alone changes beyond this menu, said in the box. */
  commandsReach?: string | null;
  /**
   * Throws the reason when the core refused; `optIn` also says yes to levels
   * without a sandbox, `commands` is the second press for commands at Work alone.
   */
  onchoose: (level: AccessLevel, how: Choice) => Promise<void>;
  /** Turns the sandbox on, offered in Auto's box where it is off and can be (docs/specs/sandbox-switch.md). */
  onsandbox?: (() => Promise<void>) | null;
  /** The Sandbox switch shows under the menu and says the sandbox line itself. */
  sandboxBelow?: boolean;
  /** Edit files and Work alone, where offered, fold under "Sandbox levels" (Settings > Access). */
  fold?: boolean;
  children?: Snippet;
} = $props();

const ICON: Record<AccessLevel, IconName> = {
  ask_first: "shield",
  edit_files: "text",
  work_alone: "shield-check",
  auto: "shield-check",
  bypass: "shield-alert",
};

let pending = $state<AccessLevel | null>(null);
let busy = $state(false);
let error = $state<string | null>(null);
let group = $state<HTMLDivElement>();

/** Ask first, Auto and Bypass; Edit files or Work alone among them only when not folded (a task at one). */
const main = $derived(fold ? levels.filter((level) => !sandboxOnly(level)) : levels);
const folded = $derived(fold ? levels.filter(sandboxOnly) : []);
const box = $derived(pending ? boxLines(pending) : []);
/** The grey sandbox line, unless the level or the Sandbox switch below already says it. */
const sandboxLineText = $derived(sandboxBelow ? null : sandboxSentence(here, pending ?? current));
const headingId = $props.id();
/** The radio Tab reaches: the level in force, or the first one when it is not offered. */
const tabStop = $derived(levels.includes(current) ? current : levels[0]);

/** Without a sandbox Edit files and Work alone count only with the person's yes, given in the box. */
function optsIn(level: AccessLevel): boolean {
  return !counts && sandboxOnly(level);
}

/** What the box says before the second press; none: one press is enough. */
function boxLines(level: AccessLevel): string[] {
  const lines: string[] = [];
  const risk = riskSentence(level, here, counts, direct);
  if (risk) lines.push(risk);
  if (reach && optsIn(level)) lines.push(reach);
  if (commandsReach && turnsOnCommands(level)) lines.push(commandsReach);
  return lines;
}

/**
 * Work alone without a sandbox: its risk box is the press that lets plain
 * commands run (AC6). `here.sandbox` means a sandbox the core trusts
 * (`hereOf`, `taskHere`), the same test the core's `trusted()` makes.
 */
function runsCommands(level: AccessLevel): boolean {
  return level === "work_alone" && !here.sandbox;
}

/** The press would turn commands on: they still ask now. */
function turnsOnCommands(level: AccessLevel): boolean {
  return runsCommands(level) && !commands;
}

function press(level: AccessLevel): void {
  // Work alone in force but its commands still asking: the box is what is left to press.
  const more = turnsOnCommands(level);
  if (busy || (level === current && (stored === null || level === stored) && !more)) return;
  error = null;
  if (boxLines(level).length === 0) void choose(level, false);
  else pending = level;
}

async function choose(level: AccessLevel, confirmed: boolean): Promise<void> {
  busy = true;
  try {
    const optIn = optsIn(level);
    await onchoose(level, {
      runWaiting: confirmed && waiting.count > 0,
      optIn,
      commands: confirmed && runsCommands(level),
    });
    pending = null;
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    busy = false;
  }
}

/** The sandbox instead of Auto: the box closes, the level stays. */
async function sandboxInstead(): Promise<void> {
  if (!onsandbox) return;
  busy = true;
  try {
    await onsandbox();
    cancel();
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    busy = false;
  }
}

function cancel(): void {
  const level = pending;
  pending = null;
  error = null;
  // Back to the level that opened the box, once the group is not inert.
  queueMicrotask(() => group?.querySelector<HTMLElement>(`[data-level="${level}"]`)?.focus());
}

function boxKey(event: KeyboardEvent): void {
  if (event.code !== "Escape") return;
  // Only the box: the menu around it stays open.
  event.preventDefault();
  event.stopPropagation();
  cancel();
}

/** Arrows move between the levels; Space, Enter or a click chooses. */
function arrows(event: KeyboardEvent): void {
  const step =
    event.code === "ArrowDown" || event.code === "ArrowRight"
      ? 1
      : event.code === "ArrowUp" || event.code === "ArrowLeft"
        ? -1
        : 0;
  if (step === 0 || !group) return;
  event.preventDefault();
  // Not the folded levels while their fold is closed.
  const radios = [...group.querySelectorAll<HTMLElement>("[role=radio]")].filter(
    (radio) => !radio.closest("details:not([open])"),
  );
  const at = radios.indexOf(document.activeElement as HTMLElement);
  radios[(at + step + radios.length) % radios.length]?.focus();
}

/**
 * The risk box takes the focus itself, brought into view: the yes is a press
 * of its own after the sentence was on screen, never the press that opened
 * the box repeated (a double Enter, a key held down).
 */
function focusBox(node: HTMLElement): void {
  node.scrollIntoView?.({ block: "nearest" });
  node.focus();
}
</script>

{#snippet level(id: AccessLevel)}
  <button
    type="button"
    role="radio"
    class="level"
    aria-checked={current === id}
    tabindex={tabStop === id ? 0 : -1}
    data-level={id}
    data-testid="access-level-{id}"
    onclick={() => press(id)}
  >
    <span class="dot" aria-hidden="true"></span>
    <span class="text">
      <span class="name"
        ><Icon name={ICON[id]} small />{LEVEL_NAMES[id]}{#if suggest === id}<span class="mark">{suggested(here)}</span
          >{/if}{#if stored !== null && stored !== current && stored === id}<span class="mark"
            >Counts once levels are on</span
          >{/if}</span
      >
      <span class="line">{levelLine(id, here, counts, commands)}</span>
    </span>
  </button>
{/snippet}

<div class="menu" data-testid="access-menu">
  <p class="heading" id={headingId}>{heading}</p>
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div
    class="levels"
    role="radiogroup"
    aria-labelledby={headingId}
    inert={pending !== null}
    bind:this={group}
    onkeydown={arrows}
  >
    {#each main as id (id)}{@render level(id)}{/each}
    {#if folded.length > 0}
      <details class="more" open={folded.includes(current)} data-testid="access-sandbox-levels">
        <summary>Sandbox levels</summary>
        {#each folded as id (id)}{@render level(id)}{/each}
      </details>
    {/if}
  </div>
  {#if pending && box.length > 0}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      class="risk"
      role="group"
      aria-label={LEVEL_NAMES[pending]}
      aria-describedby={[...box.map((_, i) => `${headingId}-risk-${i}`), ...(alsoRuns(waiting) ? [`${headingId}-runs`] : [])].join(" ")}
      tabindex="-1"
      data-testid="access-risk"
      onkeydown={boxKey}
      {@attach focusBox}
    >
      {#each box as line, i (i)}<p id="{headingId}-risk-{i}" class={i > 0 ? "quiet" : ""}>{line}</p>{/each}
      {#if alsoRuns(waiting)}<p id="{headingId}-runs" class="quiet" data-testid="access-runs">{alsoRuns(waiting)}</p>{/if}
      <!-- Running tasks keep their level, but not their commands: the box says so above instead. -->
      {#if project && !turnsOnCommands(pending)}<p class="quiet">{RUNNING_KEEP}</p>{/if}
      {#if pending === "bypass" && project}<p class="quiet">{SCHEDULED}</p>{/if}
      {#if pending === "auto" && onsandbox}<p class="quiet" data-testid="access-sandbox-offer">{SANDBOX_OFFER}</p>{/if}
      <span class="buttons">
        <button type="button" class="btn quiet sm" disabled={busy} onclick={cancel}>Cancel</button>
        {#if pending === "auto" && onsandbox}<button
            type="button"
            class="btn quiet sm"
            disabled={busy}
            data-testid="access-sandbox-on"
            onclick={() => void sandboxInstead()}>Turn on the sandbox</button
          >{/if}
        <button
          type="button"
          class="btn primary sm"
          disabled={busy}
          data-testid="access-confirm"
          onclick={() => pending && void choose(pending, true)}>{confirmLabel(pending)}</button
        >
      </span>
    </div>
  {/if}
  {#if note}<p class="quiet">{note}</p>{/if}
  <!-- At Auto, the folder rules that still ask, by name: the request's reason names the same folder. -->
  {#if current === "auto" && !pending && stay.length > 0}<p class="quiet" data-testid="access-stay">
      {stayLine(stay)}
    </p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <!-- Said once: Work alone's box opens with this same sentence, and the Sandbox switch says it under the menu. -->
  {#if sandboxLineText && !box.includes(sandboxLineText)}<p class="quiet sandbox" data-testid="access-sandbox">
      {sandboxLineText}
    </p>{/if}
  {@render children?.()}
</div>

<style>
  .menu {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    min-width: 0;
  }
  .heading {
    margin: 0;
    padding: 0 var(--sp-2);
    color: var(--text-2);
    font: var(--t-small);
  }
  .levels {
    display: flex;
    flex-direction: column;
  }
  .level {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
    padding: var(--sp-2);
    border: 0;
    /* A row of two or three lines: a rounded box, never a capsule. */
    border-radius: var(--r-sm);
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .level:hover {
    background: var(--hover);
  }
  .dot {
    flex: none;
    width: var(--sp-3);
    height: var(--sp-3);
    margin-top: var(--sp-1);
    border: 1px solid var(--text-2);
    border-radius: 50%;
  }
  .level[aria-checked="true"] .dot {
    border: var(--sp-1) solid var(--accent);
  }
  .level[aria-checked="true"] .name {
    font-weight: 600;
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .name {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
  }
  .mark {
    padding: 0 var(--sp-2);
    border: 1px solid var(--separator);
    border-radius: var(--r-pill);
    color: var(--text-2);
    font: var(--t-small);
    font-weight: 400;
  }
  .line,
  .quiet {
    color: var(--text-2);
    font: var(--t-small);
  }
  .quiet {
    margin: 0;
    padding: 0 var(--sp-2);
  }
  .more summary {
    padding: var(--sp-1) var(--sp-2);
    color: var(--text-2);
    font: var(--t-small);
    cursor: pointer;
  }
  .risk {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-3);
    border-radius: var(--r-sm);
    background: var(--warn-soft);
  }
  .risk p {
    margin: 0;
  }
  .risk .quiet {
    padding: 0;
  }
  /* Cancel and the yes on one line, right-aligned: the yes is two or three words.
     With "Turn on the sandbox" too (a Mac with the sandbox off) they wrap, never
     leaving the box. */
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--btn-gap);
    margin-top: var(--sp-1);
  }
  .buttons .btn {
    white-space: nowrap;
  }
  .error {
    margin: 0;
    padding: 0 var(--sp-2);
    color: var(--danger);
    font: var(--t-small);
  }
</style>
