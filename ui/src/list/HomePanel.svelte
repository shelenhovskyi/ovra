<script lang="ts">
// The panel while Home is picked on the project rail (owner's design, R3):
// what waits for the person in every open project, one row per task with
// what it asks under its name and its project's mark at the end, then what
// is ready to look at, and one line at the foot about the work going on.
// Nothing else. A row opens its task in its own project.
import { agentSessions } from "../agents/sessions.svelte";
import { coordinatorThread, openProposals } from "../coordinator/thread.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { atWork, WORD_GLYPH } from "../kit/status";
import type { Project, ProjectId, SessionId } from "../lib/protocol";
import { liveNeeds } from "../needs/live.svelte";
import { projectOfNeed } from "../needs/project";
import { type Need, needFor } from "../needs/queue";
import { rowText } from "../needs/rows";
import { useOvra } from "../shell/context";
import ProjectMark from "../shell/ProjectMark.svelte";
import { homeRows, workLine } from "./home-rows";

let {
  projects,
  onopen,
  oncoordinator,
}: {
  /** The open projects. */
  projects: Project[];
  onopen: (id: SessionId) => void;
  /** Opens a project's Coordinator, where its proposals wait. */
  oncoordinator: (project: ProjectId) => void;
} = $props();

const { transport } = useOvra();
const sessions = agentSessions(transport);
const needs = liveNeeds(transport);
const threads = coordinatorThread(transport);
const byId = $derived(new Map(projects.map((p) => [p.id, p])));

const rows = $derived(
  homeRows(
    needs.list,
    (need: Need) => projectOfNeed(transport, need),
    projects.map((p) => ({ project: p.id, proposals: openProposals(threads.entries(p.id)).map((x) => x.text) })),
  ),
);
/** Agents at work that wait for nothing of the person's: the ones that do are rows above. */
const working = $derived(
  workLine(
    projects.map(
      (p) =>
        sessions.shown(p.id).filter((s) => atWork(s, sessions.setupFailed(s.id)) && needFor(needs.list, s.id) === null)
          .length,
    ),
  ),
);
const titleOf = (lead: SessionId) => sessions.byId.get(lead)?.title || "Task";
</script>

<div class="home">
  <h2 class="title">Home</h2>
  <div class="body">
    {#if rows.asks.length > 0}
      <h3 class="group">Needs you · {rows.asks.length}</h3>
      <ul>
        {#each rows.asks as row (row.key)}
          {@const project = row.project ? byId.get(row.project) : undefined}
          <li>
            <button
              type="button"
              class="row"
              data-row="home:{row.key}"
              tabindex="-1"
              onclick={() => (row.need ? onopen(row.need.lead) : row.project && oncoordinator(row.project))}
            >
              <span class="glyph"
                ><StatusGlyph kind={row.need ? WORD_GLYPH[rowText(row.need).word].kind : "needs-you"} /></span
              >
              <span class="two">
                <span class="name">{row.need ? titleOf(row.need.lead) : "Coordinator"}</span>
                <span class="line">{row.need ? rowText(row.need).line : row.text || "Wants to start a task"}</span>
              </span>
              {#if project}<ProjectMark {project} small />{/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if rows.ready.length > 0}
      <h3 class="group">Ready to review · {rows.ready.length}</h3>
      <ul>
        {#each rows.ready as need (need.key)}
          {@const project = byId.get(projectOfNeed(transport, need) ?? "")}
          <li>
            <button type="button" class="row" data-row="home:{need.key}" tabindex="-1" onclick={() => onopen(need.lead)}>
              <span class="glyph"><StatusGlyph kind="ready" /></span>
              <span class="two"><span class="name">{titleOf(need.lead)}</span></span>
              {#if project}<ProjectMark {project} small />{/if}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    {#if rows.asks.length === 0 && rows.ready.length === 0}<p class="none">Nothing waits for you.</p>{/if}
  </div>
  {#if working}<p class="foot">{working}</p>{/if}
</div>

<style>
  .home {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .title {
    flex: none;
    margin: 0;
    padding: var(--sp-3) var(--sp-3) var(--sp-3) var(--sp-4);
    font: var(--t-title, 600 19px / 1.2 var(--font));
    border-bottom: 1px solid var(--separator);
  }
  .body {
    flex: 1;
    min-height: 0;
    padding: var(--sp-2);
    overflow: auto;
  }
  .group {
    margin: var(--sp-3) 0 var(--sp-1);
    padding: 0 var(--sp-3);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-3);
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    font: inherit;
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .row:hover {
    background: var(--hover);
  }
  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    height: 1lh;
  }
  .two {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .name,
  .line {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .name {
    font-weight: 500;
  }
  .line {
    color: var(--text-2);
    font: var(--t-caption);
  }
  .none {
    margin: var(--sp-3);
    color: var(--text-2);
  }
  .foot {
    flex: none;
    margin: 0;
    padding: var(--sp-3) var(--sp-4);
    color: var(--text-2);
    font: var(--t-caption);
    border-top: 1px solid var(--separator);
  }
</style>
