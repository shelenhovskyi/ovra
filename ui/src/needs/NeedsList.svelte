<script lang="ts">
// The rows of the open Needs you list (docs/specs/redesign-board.md, N3), in
// walk order, one line each (owner, 2026-12-04): the task's word, its name
// and what waits. One row per task: a task with several things waiting says
// how many ("3 approvals") and opens, where each is answered (ADR 0022,
// amended 2026-12-04). A row opens its task's conversation, where the details
// are; a task's one approval is answered in its row with Deny or Allow. An answered
// row leaves the list at once: the count drops with it.
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import Cut from "../kit/Cut.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import type { PermissionRequest, Project, SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import ProjectMark from "../shell/ProjectMark.svelte";
import { type Need, perTask, type Row } from "./queue";
import { askLine, manyLine, rowText, waited } from "./rows";

let {
  rows,
  now,
  title,
  openTask = null,
  mark = () => null,
  away = () => "",
  project = () => null,
  onopen,
}: {
  rows: Row[];
  /** The clock "waiting 12 min" is read against. */
  now: number;
  /** A task's name by the session its sheet opens on. */
  title: (lead: SessionId) => string;
  /** The task whose sheet is open: its approval is answered there, not twice. */
  openTask?: SessionId | null;
  /** How the session's agent runs when that is a risk ("No sandbox"), beside its approvals. */
  mark?: (session: SessionId) => string | null;
  /** Where a request runs when that is not its usual place (`runsAway`), said in its row. */
  away?: (request: PermissionRequest) => string;
  /** The project a row belongs to, marked while several are open (docs/specs/several-projects.md). */
  project?: (need: Need) => Project | null;
  onopen: (need: Need) => void;
} = $props();

const { transport } = useOvra();
const queue = approvalQueue(transport);
const browsers = sessionBrowsers(transport);

const shown = $derived(perTask(rows));

// Deny and Allow take a press only a moment after the list opened, so a
// double click on Needs you never answers (as the approval box does).
let armed = $state(false);
$effect(() => {
  const wait = setTimeout(() => (armed = true), ARM_MS);
  return () => clearTimeout(wait);
});
let failed = $state<string | null>(null);

async function answer(need: Need, allow: boolean): Promise<void> {
  if (!armed) return;
  failed = null;
  if (need.what === "tool") {
    if (!(await queue.answer(need.request.id, allow ? "allow" : "deny"))) failed = queue.error;
  } else if (need.what === "site") {
    try {
      await browsers.answer(need.ask, allow);
    } catch (err) {
      failed = `Could not send the answer: ${err instanceof Error ? err.message : String(err)}`;
    }
  }
}

function name(need: Need): string {
  return need.session === need.lead ? title(need.lead) : `${title(need.lead)} · ${title(need.session)}`;
}
</script>

{#if shown.length === 0}
  <p class="empty">Nothing is waiting for you.</p>
{:else}
  {#if failed}<p class="failed" role="alert">{failed}</p>{/if}
  <ul class="rows">
    {#each shown as { row, more } (row.need.key)}
      {@const need = row.need}
      {@const many = more.length > 0}
      {@const asks = !many && openTask !== need.lead && (need.what === "tool" || need.what === "site")}
      {@const text = rowText(need)}
      {@const glyph = WORD_GLYPH[text.word]}
      {@const ask = asks ? askLine(need) : null}
      {@const risk = need.kind === "approval" ? mark(need.session) : null}
      {@const elsewhere = asks && need.what === "tool" ? away(need.request) : ""}
      {@const since = waited(need.since, now)}
      {@const of = project(need)}
      <li class="row" data-testid="needs-row" data-asks={asks || undefined}>
        <button
          type="button"
          class="open"
          title={ask?.whole || undefined}
          aria-current={openTask === need.lead ? "true" : undefined}
          onclick={() => onopen(need)}
        >
          {#if of}<ProjectMark project={of} small /><span class="visually-hidden">{of.name}:</span>{/if}
          <StatusGlyph kind={glyph.kind} still={glyph.still} />
          {#if !asks}<span class="word">{WORD[text.word]}</span>{/if}
          <span class="what"
            ><span class="name"><Cut text={many ? title(need.lead) : name(need)} /></span>{" "}<span class="line"
              ><Cut text={many ? manyLine([need, ...more]) : ask ? ask.line : text.line} /></span
            >{#if elsewhere}<span class="risk away" data-testid="needs-away"><Cut text={elsewhere} /></span>{/if}{#if risk}<span class="risk" data-testid="needs-risk">{risk}</span>{/if}{#if since}<span class="since"
                >{since}</span
              >{/if}</span
          >
        </button>
        {#if asks}
          <span class="answers">
            <button type="button" class="btn sm" aria-disabled={!armed} onclick={() => void answer(need, false)}
              >Deny</button
            >
            <button type="button" class="btn sm primary" aria-disabled={!armed} onclick={() => void answer(need, true)}
              >Allow</button
            >
          </span>
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .empty,
  .failed {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .failed {
    color: var(--danger);
  }
  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
    border-radius: var(--r-sm);
  }
  .row:hover {
    background: var(--s3);
  }
  .open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-2) var(--sp-3);
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .open[aria-current="true"] {
    background: var(--s2);
  }
  .word {
    flex: none;
    color: var(--waits);
    font: var(--t-small);
    white-space: nowrap;
  }
  .what {
    display: flex;
    flex: 1;
    gap: var(--sp-2);
    align-items: baseline;
    min-width: 0;
    white-space: nowrap;
  }
  .name {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 50%;
  }
  .line {
    flex: 1 1 0;
    min-width: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  /* Warm only where it is a risk (P0-3), as on the task's access chip. */
  .risk,
  .since {
    flex: none;
    font: var(--t-caption);
  }
  .risk {
    color: var(--warn);
  }
  .risk.away {
    flex: 0 1 auto;
    min-width: 0;
  }
  .since {
    color: var(--text-2);
  }
  .answers {
    display: flex;
    flex: none;
    gap: var(--btn-gap);
    padding-right: var(--sp-2);
  }
</style>
