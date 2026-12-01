<script lang="ts">
// The Coordinator page (docs/specs/redesign-list.md, track P): the centre
// when the pinned row is selected. A fixed header (title, project, the
// access chip for new tasks), the conversation (the person's messages, the
// tasks they started, and, last, what waits for the person now), and the
// new-task box as the dock. It never opens the side by itself and never
// shows a commit form. Lines that arrive while it is on screen are read.
import { tick, untrack } from "svelte";
import NewTasksChip from "../access/NewTasksChip.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { announce } from "../kit/announce.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import Box from "./Box.svelte";
import { coordinatorBox } from "./dock.svelte";
import { coordinatorThread } from "./thread.svelte";
import { awayWords, waits } from "./waits";

const { transport, workspace } = useOvra();
const threads = coordinatorThread(transport);
const box = coordinatorBox(transport);
const sessions = agentSessions(transport);
const needs = liveNeeds(transport);

const project = $derived(workspace.project);
const entries = $derived(project ? threads.entries(project.id) : []);
const waiting = $derived(project ? waits(needs.list, (lead) => sessions.byId.get(lead)?.project === project.id) : []);

let scroller = $state<HTMLElement>();
let dock = $state<Box>();

$effect(() => {
  const id = project?.id ?? null;
  if (!id) return;
  untrack(() => {
    threads.watch(id);
    box.project = id;
    threads.onScreen = id;
  });
  return () => {
    if (threads.onScreen === id) threads.onScreen = null;
  };
});

// On screen, every line is read: the row goes quiet.
$effect(() => {
  if (project && threads.unread(project.id) > 0) void threads.read(project.id);
});

// New lines show at the bottom; a line asked for ("From your message") is
// brought into view and focused instead.
$effect(() => {
  const count = entries.length;
  const shown = threads.shown;
  if (count === 0 && shown === null) return;
  void tick().then(() => {
    if (shown !== null) {
      const line = scroller?.querySelector<HTMLElement>(`[data-entry="${shown}"]`);
      if (!line) return;
      threads.shown = null;
      line.scrollIntoView?.({ block: "center" });
      line.focus();
    } else if (scroller) scroller.scrollTop = scroller.scrollHeight;
  });
});

/** "While you were away": how long the window was left, once the person is back after a break. */
let leftAt = $state<number | null>(null);
let away = $state<string | null>(null);
function visibility(): void {
  if (document.hidden) leftAt = Date.now();
  else if (leftAt !== null) {
    away = awayWords(Date.now() - leftAt);
    leftAt = null;
  }
}

function titleOf(session: string): string {
  return sessions.byId.get(session)?.title || "the task";
}

function started(_session: string, title: string): void {
  announce(`Started "${title}".`);
}

/** Puts the focus in the dock (`Mod+N` on this page). */
export function focus(): void {
  dock?.focus();
}
</script>

<svelte:document onvisibilitychange={visibility} />

{#if project}
  <section class="page" aria-label="Coordinator">
    <header>
      <div class="head">
        <h1>Coordinator</h1>
        <p class="sub">{project.name}</p>
      </div>
      <NewTasksChip {project} />
    </header>
    <div class="scroll" bind:this={scroller}>
      <ol class="talk" role="log" aria-label="Conversation with the Coordinator">
        <li class="said">
          <p class="who">Coordinator</p>
          <p>
            I'm the Coordinator. Say what you want done in the box below: I start a task for it, or split a big job into
            parts. Each task works in a <b>separate copy</b> of your project; its changes reach your folders when you keep
            a result.
          </p>
        </li>
        {#each entries as entry (entry.id)}
          {#if entry.kind === "you"}
            <li class="you" data-entry={entry.id} tabindex="-1"><p>{entry.text}</p></li>
          {:else if entry.kind === "started"}
            {@const session = entry.session}
            <li class="said" data-entry={entry.id} tabindex="-1">
              <p class="who">Coordinator</p>
              <p class="line">
                <span>Started "{titleOf(session)}". I will say here when it needs you or is ready.</span>
                <button type="button" class="btn sm" onclick={() => workspace.openTask(session)}>Open</button>
              </p>
            </li>
          {:else}
            <li class="said" data-entry={entry.id} tabindex="-1">
              <p class="who">Coordinator</p>
              <p>Could not start it: {entry.message}</p>
            </li>
          {/if}
        {/each}
        {#if waiting.length > 0 || away}
          <li class="said" data-testid="coordinator-waits">
            <p class="who">Coordinator</p>
            <p>
              {away ? `${away} ` : ""}{waiting.length > 0 ? "These wait for you:" : "Nothing waits for you now."}
            </p>
            {#if waiting.length > 0}
              <ul class="waits">
                {#each waiting as wait (wait.need.lead)}
                  <li>
                    <button type="button" onclick={() => workspace.openTask(wait.need.lead)}>
                      <span class="w">{wait.word}</span>
                      <span class="t">{titleOf(wait.need.lead)}</span>
                      <span class="v">{wait.verb}</span>
                      <Icon name="chevron-right" small />
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/if}
      </ol>
    </div>
    <div class="dock">
      <Box bind:this={dock} {project} id="coordinator-dock" onstarted={started} />
    </div>
  </section>
{/if}

<style>
  .page {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    height: 100%;
    min-height: 0;
  }
  header,
  .talk,
  .dock {
    width: 100%;
    max-width: calc(var(--sp-16) * 13);
    margin: 0 auto;
    padding-inline: var(--pad-panel);
  }
  header {
    display: flex;
    align-items: flex-end;
    gap: var(--gap-ctl);
    padding-block: var(--sp-5) var(--sp-4);
    border-bottom: 1px solid var(--separator);
  }
  .head {
    flex: 1;
    min-width: 0;
  }
  h1 {
    margin: 0;
    font: var(--t-title3);
  }
  .sub {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .scroll {
    min-height: 0;
    overflow: auto;
  }
  .talk {
    display: flex;
    flex-direction: column;
    gap: var(--sp-5);
    margin-block: 0;
    padding-block: var(--sp-5);
    list-style: none;
  }
  .talk p {
    margin: 0;
    font: var(--t-body);
  }
  .who {
    margin-bottom: var(--sp-2) !important;
    color: var(--text-2);
    font: var(--t-caption) !important;
    font-weight: 600 !important;
  }
  .you {
    align-self: flex-end;
    max-width: 85%;
    padding: var(--sp-3) var(--sp-4);
    white-space: pre-wrap;
    background: var(--s3);
    border-radius: var(--r-lg);
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
  }
  .line span {
    flex: 1;
    min-width: 0;
  }
  [tabindex="-1"]:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: var(--sp-1);
  }
  .waits {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: var(--sp-3) 0 0;
    padding: 0;
    list-style: none;
  }
  .waits button {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: 100%;
    min-height: var(--ctl-lg);
    padding: 0 var(--sp-4);
    color: var(--text);
    font: var(--t-body);
    text-align: start;
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
  }
  .waits button:hover {
    background: var(--s3);
  }
  .w {
    flex: none;
    color: var(--waits);
  }
  .t {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .v {
    flex: none;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .dock {
    padding-block: var(--sp-3) var(--sp-4);
    border-top: 1px solid var(--separator);
  }
</style>
