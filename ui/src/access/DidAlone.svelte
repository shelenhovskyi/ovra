<script lang="ts">
// A task's "What it did without asking" (docs/specs/redesign-board.md, A4):
// one read of the activity log per session of the task (its coordinator and
// every part), the calls a rule or its level let through, newest first.
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { AuditEntry, SessionInfo } from "../lib/protocol";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { byReason, didAlone } from "./did-alone";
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
const groups = $derived(byReason(rows));
/** Calls of more than one session: each row names who made it, so two parts' same step reads as two. */
const several = $derived(new Set(rows.map((row) => row.session)).size > 1);

function who(id: string | null): string {
  if (!id) return "";
  if (id === session.id) return sessions.roles.get(id)?.kind === "coordinator" ? "Coordinator" : "";
  return sessions.partTitle(id) ?? sessions.name(id);
}
/** The rows the person opened to read their whole input. */
let open = $state<number[]>([]);

function toggle(seq: number): void {
  open = open.includes(seq) ? open.filter((s) => s !== seq) : [...open, seq];
}
</script>

<div class="did" data-testid="did-alone">
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if entries === null}
    <p class="line">Reading the activity log…</p>
  {:else}
    <p class="line">{didAloneLead(rows.length, cut)}</p>
    {#each groups as group (group.why)}
      <section aria-label={group.why}>
        <h3 class="why"><span>{group.why}</span><span class="n">{group.rows.length}</span></h3>
        <ul>
          {#each group.rows as row (row.seq)}
            {@const shown = open.includes(row.seq)}
            <li>
              <button
                type="button"
                class="row"
                aria-expanded={row.input ? shown : undefined}
                disabled={!row.input}
                onclick={() => toggle(row.seq)}
              >
                <span class="verb">{row.verb}</span>
                <code class:whole={shown}>{row.input ?? ""}</code>
                {#if several}<span class="who" data-testid="did-alone-who">{who(row.session)}</span>{/if}
                <time title={row.full}>{row.at}</time>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  {/if}
  <button type="button" class="btn quiet sm log" onclick={onlog}>Open the activity log<Icon name="chevron-right" small /></button>
</div>

<style>
  .did {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .why {
    display: flex;
    justify-content: space-between;
    gap: var(--sp-2);
    margin: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  ul {
    display: flex;
    flex-direction: column;
    margin: 0 calc(-1 * var(--sp-2));
    padding: 0;
    list-style: none;
  }
  /* One line: the verb, its input cut at the end, the time. Pressed, the input shows whole. */
  .row {
    display: grid;
    grid-template-columns: 5.5em minmax(0, 1fr) auto;
    gap: var(--sp-3);
    align-items: baseline;
    width: 100%;
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    font: var(--t-small);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-sm);
  }
  .row:has(.who) {
    grid-template-columns: 5.5em minmax(0, 1fr) minmax(0, max-content) auto;
  }
  .who {
    overflow: hidden;
    max-width: 12em;
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .row:not(:disabled):hover {
    background: var(--s2);
  }
  .row:disabled {
    cursor: default;
    opacity: 1;
  }
  .verb {
    overflow: hidden;
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  code {
    overflow: hidden;
    font: 400 13px / 18px var(--mono);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  code.whole {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  time {
    /* --text-2: --text-3 is 3.7:1, under the 4.5:1 small text needs. */
    color: var(--text-2);
    font: var(--t-small);
    font-variant-numeric: tabular-nums;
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
  /* Its label on the rows' text line: the capsule pulls back by its padding
     instead of dropping it, so its hover fill still holds the label. */
  .did > :global(:is(.btn, #kit).log) {
    align-self: flex-start;
    margin-inline-start: calc(-1 * var(--btn-pad));
  }
</style>
