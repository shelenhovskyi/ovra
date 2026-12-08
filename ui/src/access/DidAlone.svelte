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
import { didAlone } from "./did-alone";
import { type Line, outline } from "./outline";
import { didAloneLead } from "./words";

let { session, onlog }: { session: SessionInfo; onlog: () => void } = $props();

const { transport, workspace } = useOvra();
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
/** The project's folder and the task's copies: paths inside read from there. */
const roots = $derived.by(() => {
  const ids = [session.id, ...sessions.workers(session.id)];
  const copies = ids.flatMap((id) => {
    const role = sessions.roles.get(id);
    return role?.kind === "worker" ? [role.worktree] : [];
  });
  const project = workspace.project?.id === session.project ? [workspace.project.root] : [];
  return [...copies, ...project];
});
const view = $derived(outline(rows, roots));
/** Calls of more than one session: each line names who made it, so two parts' same step reads as two. */
const several = $derived(new Set(rows.map((row) => row.session)).size > 1);
/** The folded line is open. */
let rest = $state(false);

function who(id: string | null): string {
  if (!id) return "";
  if (id === session.id) return sessions.roles.get(id)?.kind === "coordinator" ? "Coordinator" : "";
  return sessions.partTitle(id) ?? sessions.name(id);
}
/** The lines the person opened: one step's whole input, or each step of several. */
let open = $state<number[]>([]);

function toggle(key: number): void {
  open = open.includes(key) ? open.filter((k) => k !== key) : [...open, key];
}
</script>

<div class="did" data-testid="did-alone">
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if entries === null}
    <p class="line">Reading the activity log…</p>
  {:else}
    {#if view.steps === 0 || cut}<p class="line">{didAloneLead(view.steps, cut)}</p>{/if}
    {#each view.look as box (box.why)}
      <section class="look" aria-label={box.why}>
        <h3>{box.why}</h3>
        <ul>{#each box.lines as line (line.key)}{@render item(line)}{/each}</ul>
      </section>
    {/each}
    {#if view.rest}
      <section aria-label="Other steps">
        <button type="button" class="row fold disclose" aria-expanded={rest} onclick={() => (rest = !rest)}>
          <span class="what">{view.rest.words}</span>
        </button>
        {#if rest}<ul>{#each view.rest.lines as line (line.key)}{@render item(line)}{/each}</ul>{/if}
      </section>
    {/if}
  {/if}
  <button type="button" class="btn quiet sm log" onclick={onlog}>Open the activity log<Icon name="chevron-right" small /></button>
</div>

{#snippet item(line: Line)}
  {@const shown = open.includes(line.key)}
  {@const many = line.steps.length > 1}
  <li>
    <button
      type="button"
      class="row"
      title={line.whole ?? undefined}
      aria-expanded={many || line.whole ? shown : undefined}
      disabled={!many && !line.whole}
      onclick={() => toggle(line.key)}
    >
      <span class="what" class:whole={shown && !many}
        >{line.verb}{#if shown && !many && line.whole}{" "}<code>{line.whole}</code>{:else if line.what}{" "}<code
            >{line.what}</code
          >{/if}{#if line.where}<span class="where"
            >{" · "}{line.where}</span
          >{/if}</span
      >
      <time title={line.full}>{line.at}</time>
    </button>
    {#if several && who(line.session)}<p class="who" data-testid="did-alone-who">{who(line.session)}</p>{/if}
    {#if shown && many}
      <ul class="steps">
        {#each line.steps as step (step.seq)}
          <li><code>{step.input}</code><time title={step.full}>{step.at}</time></li>
        {/each}
      </ul>
    {/if}
  </li>
{/snippet}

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
  /* The steps its level would have asked about: the one place that asks for a look. */
  .look {
    padding: var(--sp-2);
    background: var(--warn-soft);
    border: 1px solid color-mix(in srgb, var(--warn) 35%, transparent);
    border-radius: var(--r-md);
  }
  h3 {
    margin: 0 0 0 var(--sp-2);
    color: var(--warn);
    font: var(--t-caption);
    font-weight: 600;
  }
  ul {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  section:not(.look) > ul,
  section:not(.look) > .fold {
    margin-inline: calc(-1 * var(--sp-2));
  }
  /* One line: what it did, cut at the end, and the time. Pressed, it shows whole or each step. */
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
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
  .row.fold {
    grid-template-columns: auto minmax(0, 1fr);
    gap: var(--sp-2);
    align-items: center;
    color: var(--text-2);
  }
  .row:not(:disabled):hover {
    background: var(--hover);
  }
  .row:disabled {
    cursor: default;
    opacity: 1;
  }
  .what {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .what.whole {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .where,
  .who {
    color: var(--text-2);
  }
  .who {
    margin: 0 var(--sp-2) var(--sp-1);
    overflow: hidden;
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  code {
    font: 400 13px / 18px var(--mono);
  }
  .steps {
    padding: 0 var(--sp-2) var(--sp-1) var(--sp-4);
  }
  .steps li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--sp-3);
    align-items: baseline;
  }
  .steps code {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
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
