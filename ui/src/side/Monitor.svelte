<script lang="ts">
// The side's Monitor tab, there with Settings > Extras > Resource usage on
// (owner: usage shows on request), or when an agent profiled a task's
// command: its flame graph shows first. A task: itself and each part; the
// project: each task that runs or keeps a copy. Memory and CPU come from the
// core's samples (`resources.sample`, every 2 s while agents run), a copy's
// size from its last count. Under them, what all copies take and the git
// history they share instead of holding it again.
import KeptCopies from "../agents/KeptCopies.svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { resourcesTip } from "../agents/resources";
import { agentSessions } from "../agents/sessions.svelte";
import Cut from "../kit/Cut.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { Copies, DiskUsage, KeptCopy, ProjectId, SessionId, SessionInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Flame from "./Flame.svelte";
import { busiest, cleanedText, computerText, cpuText, diskText, type MonitorRow, memoryText, row } from "./monitor";

const { info, project }: { info: SessionInfo | null; project: ProjectId | null } = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);

const diskOf = (id: SessionId): DiskUsage | null => {
  const role = sessions.roles.get(id);
  return role?.kind === "worker" ? role.disk : null;
};
const resourcesOf = (id: SessionId) => sessions.resources.get(id);

/** The task and its parts, one row each; on the project, each task with its parts summed. */
const rows = $derived.by((): MonitorRow[] => {
  if (info) {
    const parts = sessions.workers(info.id);
    const own = row(info.id, [info.id], resourcesOf, diskOf);
    return [own, ...parts.map((id) => row(id, [id], resourcesOf, diskOf))].filter(
      (r, at) => at === 0 || r.memory !== null || r.disk !== null,
    );
  }
  if (!project) return [];
  const leads = sessions.shown(project).filter((s) => {
    const role = sessions.roles.get(s.id);
    return role?.kind !== "worker" || role.coordinator === null;
  });
  return busiest(leads.map((s) => row(s.id, [s.id, ...sessions.workers(s.id)], resourcesOf, diskOf)));
});

/** What all the project's copies take and the history they share; asked when the tab opens and each minute. */
let copies = $state<Copies | null>(null);
let busy = $state(false);
/** What the last Clean up did, until the stopped tasks change. */
let cleaned = $state<string | null>(null);
/** The copies the last Clean up left, with why. */
let kept = $state<KeptCopy[]>([]);
const COPIES_EVERY_MS = 60_000;
$effect(() => {
  const asked = project;
  copies = null;
  cleaned = null;
  kept = [];
  if (!asked) return;
  /** Stopped tasks at the last count: a change brings Clean up back. */
  let seen: number | null = null;
  const read = () =>
    transport
      .call({ method: "orchestration.copies", params: { project: asked } })
      .then(({ data }) => {
        const now: Copies = data;
        if (asked !== project) return;
        if (seen !== null && now.stopped !== seen) {
          cleaned = null;
          kept = [];
        }
        seen = now.stopped;
        copies = now;
      })
      // A front end without tasks has no copies.
      .catch(() => undefined);
  void read();
  const timer = setInterval(() => void read(), COPIES_EVERY_MS);
  return () => clearInterval(timer);
});

async function cleanUp(): Promise<void> {
  const of = project;
  if (!of) return;
  busy = true;
  try {
    const before = copies;
    const { data } = await transport.call({ method: "orchestration.clean_up", params: { project: of } });
    if (of !== project) return;
    cleaned = cleanedText(before, data);
    kept = data.kept ?? [];
    copies = data;
  } catch {
    // The line shows what the core last said.
  } finally {
    busy = false;
  }
}

function tip(r: MonitorRow): string {
  const res = sessions.resources.get(r.id);
  const own = res && info ? resourcesTip(res, r.disk) : "";
  return own || sessions.name(r.id);
}

const DISK_TIP =
  "Files a copy cloned from your project share space with it until changed, so a copy may take less than shown.";
</script>

<div class="monitor" data-testid="monitor">
  {#if info}<Flame session={info.id} />{/if}
  {#if agentPrefs.showResources}
  {#if sessions.system}
    <p class="computer" data-testid="monitor-computer">
      <span class="label">This computer</span><span class="num">{computerText(sessions.system)}</span>
    </p>
  {/if}

  {#if rows.length > 0}
    <table>
      <thead>
        <tr>
          <th scope="col" class="name">{info ? "Agent" : "Task"}</th>
          <th scope="col">Memory</th>
          <th scope="col">CPU</th>
          <th scope="col" title={DISK_TIP}>Copy</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as r (r.id)}
          <tr data-testid="monitor-row">
            <th scope="row" class="name" title={tip(r)}>
              {#if info}<Cut text={r.id === info.id ? "This task" : (sessions.partTitle(r.id) ?? sessions.name(r.id))} />{:else}<button
                  type="button"
                  class="go"
                  onclick={() => workspace.openTask(r.id)}><Cut text={sessions.name(r.id)} /></button
                >{/if}
            </th>
            <td class="num">{memoryText(r)}</td>
            <td class="num">{cpuText(r)}</td>
            <td class="num" title={r.disk ? DISK_TIP : undefined}>{diskText(r.disk)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="empty">No task runs and no task copies are on disk.</p>
  {/if}

  {#if copies?.disk && copies.disk.bytes > 0}
    <div class="totals">
      <p class="line" data-testid="monitor-copies">
        <span class="label">All task copies</span>
        {#if copies.stopped > 0 && cleaned === null}<button
            type="button"
            class="btn sm"
            disabled={busy}
            aria-busy={busy}
            title="Removes the copies of stopped tasks and their build output. A copy whose work waits for you stays."
            onclick={() => void cleanUp()}
            >{#if busy}<StatusGlyph kind="working" />Cleaning up…{:else}Clean up{/if}</button
          >{/if}<span class="num" title={DISK_TIP}>{diskText(copies.disk)}</span>
      </p>
      {#if cleaned}
        <p class="note" role="status" data-testid="monitor-cleaned">{cleaned}</p>
        {#if kept.length > 0}<KeptCopies {transport} {kept} open={(id) => workspace.openTask(id)} />{/if}
      {/if}
      {#if copies.history}
        <p class="line" data-testid="monitor-history">
          <span class="label" title="Git keeps the project's history once; every copy reads it from there."
            >Shared git history</span
          ><span class="num">{diskText(copies.history).replace("≤ ", "")}</span>
        </p>
      {/if}
    </div>
  {/if}
  {/if}
</div>

<style>
  .monitor {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
  }
  p {
    margin: 0;
  }
  .computer,
  .line {
    display: flex;
    gap: var(--sp-3);
    align-items: baseline;
    font: var(--t-small);
  }
  .label {
    flex: 1;
    min-width: 0;
    color: var(--text-2);
  }
  .num {
    color: var(--text);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .note {
    color: var(--text-2);
    font: var(--t-small);
  }
  .totals {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding-top: var(--sp-3);
    border-top: 1px solid var(--separator);
  }
  /* The value keeps to the Copy column's edge; the button sits before it
     without making its line taller than the others. */
  .line .btn {
    align-self: center;
    margin-block: calc((1lh - var(--ctl-sm)) / 2);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font: var(--t-small);
    table-layout: fixed;
  }
  thead th {
    padding: 0 0 var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    text-align: right;
  }
  th.name {
    width: auto;
    text-align: left;
  }
  thead th:not(.name) {
    width: 6em;
  }
  /* A copy's size takes more than the other numbers: "≤ 248 MB". */
  thead th:last-child {
    width: 7em;
  }
  /* Right-aligned numbers never run into the one before them. */
  thead th:not(.name) {
    padding-inline-start: var(--sp-3);
  }
  tbody th,
  td {
    padding: var(--sp-1) 0;
    border-top: 1px solid var(--separator);
  }
  tbody th {
    overflow: hidden;
    font-weight: 400;
    text-align: left;
  }
  td {
    padding-inline-start: var(--sp-3);
    text-align: right;
  }
  .go {
    display: block;
    max-width: 100%;
    padding: 0;
    overflow: hidden;
    color: var(--text);
    font: inherit;
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-xs);
  }
  .go:hover {
    text-decoration: underline;
  }
  .empty {
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
