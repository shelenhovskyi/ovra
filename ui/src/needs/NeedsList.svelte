<script lang="ts">
// The rows of the open Needs you list (docs/specs/redesign-board.md, N3):
// as they were when it opened, in walk order. A row opens its task's sheet;
// an approval is answered in its row. An answered row stays where it was,
// as high as it was, and says so: nothing moves under the pointer.
import ApprovalBox from "../approvals/ApprovalBox.svelte";
import Cut from "../kit/Cut.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH } from "../kit/status";
import type { PermissionRequest, SessionId } from "../lib/protocol";
import type { Need, Row } from "./queue";
import { rowText, waited } from "./rows";

let {
  rows,
  now,
  title,
  openTask = null,
  mark = () => null,
  away = () => "",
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
  /** Where a request runs when that is not its usual place (`runsAway`), said on its box. */
  away?: (request: PermissionRequest) => string;
  onopen: (need: Need) => void;
} = $props();
</script>

{#if rows.length === 0}
  <p class="empty">Nothing is waiting for you.</p>
{:else}
  <ul class="rows">
    {#each rows as row (row.need.key)}
      {@const text = rowText(row.need)}
      {@const glyph = WORD_GLYPH[text.word]}
      {@const risk = row.need.kind === "approval" && !row.settled ? mark(row.need.session) : null}
      {@const boxed = openTask !== row.need.lead && (row.need.what === "tool" || row.need.what === "site")}
      {@const since = row.settled ? "no longer waits" : waited(row.need.since, now)}
      <li class="row" data-testid="needs-row" data-settled={row.settled}>
        <button
          type="button"
          class="open"
          aria-current={openTask === row.need.lead ? "true" : undefined}
          onclick={() => onopen(row.need)}
        >
          {#if row.settled}
            <StatusGlyph kind="done" /><span class="word">Answered</span>
          {:else}
            <StatusGlyph kind={glyph.kind} still={glyph.still} /><span class="word waits">{WORD[text.word]}</span>
          {/if}
          <span class="what"
            ><Cut text={row.need.session === row.need.lead ? title(row.need.lead) : `${title(row.need.lead)} · ${title(row.need.session)}`} />{" "}<span class="line"
              ><!-- The box below says what it wants: the line does not say it again. -->{#if !boxed}<Cut text={text.line} />{/if}{#if risk}<span class="risk" data-testid="needs-risk">{boxed ? "" : "· "}{risk}</span>{/if}{#if since}<span
                class="since">· {since}</span
              >{/if}</span
            ></span
          >
        </button>
        {#if openTask !== row.need.lead}
          {#if row.need.what === "tool"}
            <ApprovalBox asked={{ kind: "tool", request: row.need.request }} runs={away(row.need.request)} compact />
          {:else if row.need.what === "site"}
            <ApprovalBox asked={{ kind: "site", ask: row.need.ask }} compact />
          {/if}
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .empty {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-caption);
  }
  .empty {
    font: var(--t-small);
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
    flex-direction: column;
    gap: var(--sp-1);
    min-width: 0;
  }
  .row :global([data-testid="approval-box"]) {
    margin: 0 var(--sp-2) var(--sp-2);
  }
  .open {
    display: grid;
    /* The title takes the rest; how long it waits follows the line under it, so a long title is not squeezed. */
    grid-template-columns: auto calc(var(--sp-12) * 2 + var(--sp-6)) minmax(0, 1fr);
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .open:hover {
    background: var(--s3);
  }
  .open[aria-current="true"] {
    background: var(--s2);
  }
  .word {
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
  }
  .word.waits {
    color: var(--waits);
  }
  .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .line,
  .since {
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
  }
  .line {
    display: flex;
    gap: var(--sp-1);
    min-width: 0;
  }
  /* Warm only where it is a risk (P0-3), as on the task's access chip. */
  .risk {
    flex: none;
    color: var(--warn);
  }
  .since {
    flex: none;
  }
</style>
