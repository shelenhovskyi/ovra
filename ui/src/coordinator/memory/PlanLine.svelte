<script lang="ts">
// The plan as one metro line (ADR 0034, docs/specs/plan-and-memory.md
// section 4): the goal and Done means, what waits for the person's hands,
// the stops from left to right (top to bottom in a narrow window) with the
// travelled part solid, the rest dashed, "now" ringed and the goal last;
// ideas not taken branch off a stop. Older done stops fold into one. The
// picked stop shows its tasks and what was not taken there.
import { agentSessions } from "../../agents/sessions.svelte";
import type { NotTaken, Plan, Project, Stop } from "../../lib/protocol";
import { liveNeeds } from "../../needs/live.svelte";
import { waitingTasks } from "../../needs/queue";
import { useOvra } from "../../shell/context";
import { memoryPage } from "./notes.svelte";

const { project, plan }: { project: Project; plan: Plan } = $props();
const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const needs = liveNeeds(transport);

/** Where the plan is kept (the core's `plan::FILE`). */
const FILE = ".ovra/plan.md";
/** Done stops shown before the rest fold into one. */
const SHOWN_DONE = 3;

const stops = $derived(plan.stops ?? []);
const done = $derived(stops.filter((s) => s.state === "done").length);
const now = $derived(stops.findIndex((s) => s.state === "now"));
let unfolded = $state(false);
/** The done stops folded into the first station, oldest first. */
const folded = $derived(!unfolded && done > SHOWN_DONE + 1 ? done - SHOWN_DONE : 0);
let picked = $state<number | null>(null);
const shown = $derived(picked ?? (now >= 0 ? now : null));
// Tasks, as the top bar's Needs you counts them: a task whose parts each ask is one.
const hands = $derived(waitingTasks(needs.list.filter((n) => sessions.byId.get(n.lead)?.project === project.id)));

function lead(task: string): string | null {
  for (const [session, role] of sessions.roles) if (role.kind === "coordinator" && role.task === task) return session;
  return null;
}

function notTaken(stop: Stop): NotTaken[] {
  return stop.not_taken ?? [];
}

function back(): void {
  memoryPage.open = false;
}

/** What "Plan it with the Coordinator" tells it: the person's one press instead of a prompt to write. */
const DRAFT = "Let's plan this project: the goal, what done means and the stops on the way.";

function draft(): void {
  back();
  sessions.tellCoordinator(project.id, DRAFT).catch(() => {});
}
</script>

<div class="plan" data-testid="plan-view">
  {#if plan.goal}
    <section class="goal" aria-label="Goal">
      <p class="goal-text">{plan.goal}</p>
      {#if plan.done_means}<p class="done-means">Done means: {plan.done_means}</p>{/if}
      <button type="button" class="btn quiet sm" onclick={() => workspace.openFile(FILE)}>Edit</button>
    </section>
  {/if}
  {#if hands > 0}
    <p class="hands" data-testid="plan-hands">
      <span class="warm" aria-hidden="true"></span>
      {hands === 1 ? "1 task waits for you." : `${hands} tasks wait for you.`}
      <button type="button" class="btn sm" onclick={back}>Show</button>
    </p>
  {/if}
  {#if stops.length === 0}
    <p class="empty" data-testid="plan-empty">
      {plan.goal ? "No stops yet." : "No plan yet."}
      <button type="button" class="btn sm" onclick={draft}>Plan it with the Coordinator</button>
    </p>
  {:else}
    <ol class="line" aria-label="Stops">
      {#if folded > 0}
        <li class="stop done folded">
          <button type="button" class="station" aria-expanded="false" onclick={() => (unfolded = true)}>
            <span class="dot" aria-hidden="true"></span>
            <span class="title">{folded} done</span>
          </button>
        </li>
      {/if}
      {#each stops as stop, i (i)}
        {#if !(stop.state === "done" && i < folded)}
          {@const dropped = notTaken(stop).length}
          <li class="stop {stop.state}" class:ahead={now >= 0 ? i > now : stop.state !== "done"}>
            <button
              type="button"
              class="station"
              aria-current={stop.state === "now" ? "step" : undefined}
              aria-pressed={shown === i}
              data-testid="plan-stop"
              onclick={() => (picked = i)}
            >
              <span class="dot" aria-hidden="true"></span>
              <span class="title">{stop.title}</span>
              {#if dropped > 0}<span class="branch" title="Not taken here">{dropped} not taken</span>{/if}
            </button>
          </li>
        {/if}
      {/each}
      <li class="stop end ahead" aria-label="Goal">
        <span class="station"><span class="dot" aria-hidden="true"></span><span class="title">Goal</span></span>
      </li>
    </ol>
    {#if shown !== null && stops[shown]}
      {@const stop = stops[shown]}
      <section class="detail" aria-label={stop.title} data-testid="plan-detail">
        <h3>{stop.title}</h3>
        {#if (stop.tasks ?? []).length > 0}
          <ul class="tasks">
            {#each stop.tasks ?? [] as task (task.task)}
              {@const session = lead(task.task)}
              <li>
                {#if session}<button type="button" class="name" onclick={() => workspace.openTask(session)}
                    >{task.title}</button
                  >{:else}{task.title}{/if}
              </li>
            {/each}
          </ul>
        {:else}
          <p class="empty">No tasks here yet.</p>
        {/if}
        {#each notTaken(stop) as idea, n (n)}
          <p class="not-taken">Not taken: {idea.what}. {idea.why}</p>
        {/each}
      </section>
    {/if}
  {/if}
  {#each plan.not_taken ?? [] as idea, n (n)}
    <p class="not-taken">Not taken: {idea.what}. {idea.why}</p>
  {/each}
</div>

<style>
  .plan {
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
    container-type: inline-size;
  }
  .goal {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-1);
  }
  p {
    margin: 0;
  }
  .goal-text {
    font: var(--t-headline);
  }
  .done-means,
  .empty[data-testid="plan-empty"] {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--btn-gap);
  }
  .empty,
  .not-taken {
    font: var(--t-small);
    color: var(--text-2);
  }
  .goal button {
    margin-inline-start: calc(-1 * var(--sp-2));
  }
  .hands {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    padding: var(--sp-2) var(--sp-3);
    background: var(--s2);
    border-radius: var(--r-control);
  }
  /* The warm mark Needs you uses; the line itself stays quiet (a solid fill was the loudest thing in the window). */
  .warm {
    flex: none;
    width: 8px;
    height: 8px;
    background: var(--waits-fill);
    border-radius: 50%;
  }
  .line {
    --dot: 14px;
    --rail: 3px;
    display: flex;
    margin: 0;
    padding: var(--sp-2) 0 var(--sp-4);
    overflow-x: auto;
    list-style: none;
  }
  .stop {
    position: relative;
    flex: 1 0 96px;
    min-width: 96px;
  }
  /* The rail to the next stop: solid where the work went, dashed ahead. */
  .stop:not(.end)::after {
    content: "";
    position: absolute;
    top: calc(var(--sp-2) + var(--dot) / 2 - var(--rail) / 2);
    left: calc(50% + var(--dot) / 2);
    right: calc(-50% + var(--dot) / 2);
    border-top: var(--rail) solid var(--accent);
  }
  .stop.ahead:not(.end)::after,
  .stop.now:not(.end)::after {
    border-top-style: dashed;
    border-top-color: var(--text-3, var(--text-2));
  }
  .station {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--sp-1);
    width: 100%;
    padding: var(--sp-2) var(--sp-1);
    font: inherit;
    color: var(--text);
    text-align: center;
    background: none;
    border: 0;
    border-radius: var(--r-control);
  }
  button.station {
    cursor: pointer;
  }
  button.station:hover,
  button.station[aria-pressed="true"] {
    background: var(--sel);
  }
  .dot {
    position: relative;
    z-index: 1;
    width: var(--dot);
    height: var(--dot);
    background: var(--accent);
    border: var(--rail) solid var(--accent);
    border-radius: 50%;
  }
  .ahead .dot {
    background: var(--s1);
    border-color: var(--text-2);
  }
  .now .dot {
    background: var(--s1);
    border-color: var(--accent);
    box-shadow: 0 0 0 4px var(--accent-soft);
  }
  .end .dot {
    border-radius: 3px;
  }
  .title {
    font: var(--t-small);
    overflow-wrap: anywhere;
  }
  .now .title {
    font-weight: 600;
  }
  .ahead .title {
    color: var(--text-2);
  }
  /* An idea not taken: a short dead end off the stop. */
  .branch {
    font: var(--t-caption);
    color: var(--text-2);
  }
  .branch::before {
    content: "";
    display: inline-block;
    width: 10px;
    margin-inline-end: var(--sp-1);
    vertical-align: middle;
    border-top: 1px solid var(--text-2);
    transform: rotate(-30deg);
  }
  .detail {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-3);
    background: var(--s2);
    border-radius: var(--r-control);
  }
  h3 {
    margin: 0;
    font: var(--t-headline);
  }
  .tasks {
    margin: 0;
    padding-inline-start: var(--sp-4);
  }
  .name {
    padding: 0;
    font: inherit;
    color: inherit;
    text-align: start;
    text-decoration: underline;
    background: none;
    border: 0;
    cursor: pointer;
  }
  /* A narrow window draws the same line top to bottom. */
  @container (width < 520px) {
    .line {
      flex-direction: column;
      overflow-x: visible;
    }
    .stop {
      flex: none;
      min-width: 0;
    }
    .station {
      flex-direction: row;
      text-align: start;
    }
    .stop:not(.end)::after {
      top: calc(var(--sp-2) + var(--dot));
      bottom: calc(-1 * var(--sp-2));
      left: calc(var(--sp-1) + var(--dot) / 2 - var(--rail) / 2);
      right: auto;
      border-top: 0;
      border-left: var(--rail) solid var(--accent);
    }
    .stop.ahead:not(.end)::after,
    .stop.now:not(.end)::after {
      border-left-style: dashed;
      border-left-color: var(--text-2);
    }
  }
</style>
