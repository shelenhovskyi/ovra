<script lang="ts">
// A task's "What it did without asking" (docs/specs/redesign-board.md, A4):
// one read of the activity log per session of the task (its coordinator and
// every part), the calls a rule or its level let through, newest first.
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { AuditEntry, SessionInfo } from "../lib/protocol";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import { didAlone } from "./did-alone";
import { didAloneLead } from "./words";

let { session, onlog }: { session: SessionInfo; onlog: () => void } = $props();

const { transport } = useOvra();
const sessions = agentSessions(transport);
const policy = new ProjectPolicy(transport);
/** The most `audit.list` gives in one page (the core's `MAX_AUDIT_PAGE`). */
const PAGE = 500;

$effect(() => () => policy.dispose());
// The project, not the session: the session is a new object at every step the agent takes.
const projectId = $derived(session.project);
$effect(() => {
  const id = projectId;
  untrack(() => void policy.show(id));
});

let entries = $state<AuditEntry[] | null>(null);
let error = $state<string | null>(null);
/** A session's page came back full: older entries were left out. */
let cut = $state(false);
/** Only the newest read is shown: an older one may answer last. */
let latest = 0;

$effect(() => {
  const ids = [session.id, ...sessions.workers(session.id)];
  const project = session.project;
  const mine = ++latest;
  Promise.all(
    ids.map((id) => transport.call({ method: "audit.list", params: { project, session: id, order: "newest_first" } })),
  )
    .then((replies) => {
      if (mine !== latest) return;
      cut = replies.some((reply) => reply.data.length >= PAGE);
      entries = replies.flatMap((reply) => reply.data);
    })
    .catch((err: unknown) => {
      if (mine === latest) error = reason(err);
    });
});

const rows = $derived(entries ? didAlone(entries, policy.rules ?? []) : []);
</script>

<div class="did" data-testid="did-alone">
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if entries === null}
    <p class="line">Reading the activity log…</p>
  {:else}
    <p class="line">{didAloneLead(rows.length, cut)}</p>
    {#if rows.length > 0}
      <ul>
        {#each rows as row (row.seq)}
          <li>
            <span class="what">{row.what}</span>
            {#if row.input}<code title={row.input}>{row.input}</code>{/if}
            <span class="line">{row.why} {row.at}</span>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
  <button type="button" class="btn quiet sm" onclick={onlog}>Open the activity log</button>
</div>

<style>
  .did {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    max-height: min(60vh, 480px);
    overflow-y: auto;
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  code {
    overflow: hidden;
    font-family: var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .line {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
  .btn {
    align-self: flex-start;
  }
</style>
