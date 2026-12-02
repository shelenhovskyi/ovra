<script lang="ts">
// Settings > Setup check: everything Ovra needs on this computer
// (`setup.check`), fix first (owner's pick, Settings B, 2026-12-02): the
// answer on top, then one card for each thing that needs the person, then
// the notes, and every check that passed folded into one line. Checks again
// on request; nothing here changes anything.
import { untrack } from "svelte";
import type { SetupReport } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { IconName } from "../shell/icons";
import { openSettings } from "./commands";
import { type CheckLevel, checkRows, summary } from "./setup-check";

const { transport, workspace } = useOvra();

let report = $state<SetupReport | null>(null);
let error = $state<string | null>(null);
let busy = $state(false);

const rows = $derived(report ? checkRows(report) : []);
/** What needs the person: a problem stops tasks, a warning is worth a look. */
const todo = $derived(rows.filter((r) => r.level === "problem" || r.level === "warning"));
/** Facts that need nothing, and checks that could not be made: rows, never cards. */
const notes = $derived(rows.filter((r) => r.level === "note" || r.level === "skipped"));
const passed = $derived(rows.filter((r) => r.level === "ok"));
const ready = $derived(!rows.some((r) => r.level === "problem"));
let copied = $state<string | null>(null);
const project = $derived(workspace.project?.id ?? null);

const ICON: Record<CheckLevel, IconName> = {
  ok: "check",
  warning: "warning",
  problem: "error",
  note: "info",
  skipped: "info",
};
const LABEL: Record<CheckLevel, string> = {
  ok: "OK",
  warning: "Warning",
  problem: "Problem",
  note: "Note",
  skipped: "Not checked",
};

$effect(() => {
  void project;
  untrack(() => void check());
});

function text(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

/** The latest check asked for: an answer to an earlier one (another project's) is dropped. */
let asked = 0;

async function check(): Promise<void> {
  const mine = ++asked;
  busy = true;
  copied = null;
  try {
    const answer = (await transport.call({ method: "setup.check", params: { project } })).data;
    if (mine !== asked) return;
    report = answer;
    error = null;
  } catch (err) {
    if (mine === asked) error = text(err);
  } finally {
    if (mine === asked) busy = false;
  }
}

function copy(command: string): void {
  navigator.clipboard
    ?.writeText(command)
    .then(() => (copied = command))
    .catch(() => (copied = null));
}

function open(url: string): void {
  transport.call({ method: "open.url", params: { url } }).catch((err: unknown) => (error = text(err)));
}
</script>

<div class="setup" data-testid="setup-check" aria-busy={busy}>
  <div class="head">
    <!-- One status, always there, so a screen reader hears each new answer. -->
    <p class="summary" class:ready={report && ready} role="status">
      {#if report && ready}<Icon name="check" small /><span
          >Ovra is ready to work{#if todo.length > 0}<span class="line">{summary(rows)}</span>{/if}</span
        >{:else if report}{summary(rows)}{:else if !error}Checking…{/if}
    </p>
    <button type="button" class="btn sm" disabled={busy} onclick={() => void check()}>Check again</button>
  </div>
  {#if error}<p class="error" role="alert">Could not check: {error}</p>{/if}
  {#if report}
    {#if todo.length > 0}
      <h3>{ready ? "Worth a look" : "Fix to start tasks"}</h3>
      <ul class="cards" aria-label="To fix">
        {#each todo as row (row.id)}
          <li class="card {row.level}" data-testid={`setup-${row.id}`}>
            <p class="card-title">
              <span class="tile" role="img" aria-label={LABEL[row.level]}><Icon name={ICON[row.level]} small /></span>
              <!-- "No sandbox: …" names its row itself: no "Sandbox:" before it. -->
              <span
                >{#if !row.title.toLowerCase().includes(row.name.toLowerCase())}<span class="name">{row.name}:</span>{" "}{/if}{row.title}</span
              >
            </p>
            {#each row.commands as command (command.command)}
              <div class="cmd">
                {#if command.label}<span class="label">{command.label}</span>{/if}
                <code>{command.command}</code>
                <button type="button" class="btn sm" title={command.command} onclick={() => copy(command.command)}
                  >{copied === command.command ? "Copied" : "Copy"}</button
                >
              </div>
            {/each}
            {#if row.fix}<p class="fix">{row.fix}</p>{/if}
            {#if row.link || row.pane}
              <div class="actions">
                {#if row.link}
                  {@const link = row.link}
                  <button type="button" class="btn sm" onclick={() => open(link.url)}>{link.label}</button>
                {/if}
                {#if row.pane}
                  {@const pane = row.pane}
                  <button type="button" class="btn sm" onclick={() => openSettings(pane)}>Open Agents settings</button>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if notes.length > 0 || passed.length > 0}
      <ul class="rows" aria-label="Checks">
        {#each notes as row (row.id)}
          <li class="row note" data-testid={`setup-${row.id}`}>
            <span class="tile" role="img" aria-label={LABEL[row.level]}><Icon name={ICON[row.level]} small /></span>
            <span class="text"
              ><span class="title">{row.title}</span>{#if row.fix}<span class="line">{row.fix}</span>{/if}
              {#each row.commands as command (command.command)}
                <span class="cmd">
                  {#if command.label}<span class="label">{command.label}</span>{/if}
                  <code>{command.command}</code>
                  <button type="button" class="btn sm" title={command.command} onclick={() => copy(command.command)}
                    >{copied === command.command ? "Copied" : "Copy"}</button
                  >
                </span>
              {/each}
            </span>
          </li>
        {/each}
        {#if passed.length > 0}
          <li class="row">
            <details>
              <summary
                ><span class="tile ok" aria-hidden="true"><Icon name="check" small /></span><span class="text"
                  ><span class="title"
                    >{passed.length === 1 ? "1 check passed" : `${passed.length} checks passed`}</span
                  ><span class="line">{passed.map((r) => r.name).join(", ")}</span></span
                ><Icon name="chevron" small /></summary
              >
              <ul aria-label="Checks that passed">
                {#each passed as row (row.id)}
                  <li class="passed" data-testid={`setup-${row.id}`}>
                    <span class="mark {row.level}" role="img" aria-label={LABEL[row.level]}
                      ><Icon name={ICON[row.level]} small /></span
                    >
                    <span class="text"
                      ><span class="title">{row.title}</span>{#if row.fix}<span class="line">{row.fix}</span
                        >{/if}</span
                    >
                  </li>
                {/each}
              </ul>
            </details>
          </li>
        {/if}
      </ul>
    {/if}
  {/if}
</div>

<style>
  .setup {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    max-width: 560px;
  }
  p,
  h3 {
    margin: 0;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
  }
  .summary {
    flex: 1;
    min-width: 0;
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  h3 {
    margin: var(--sp-1) 0 calc(var(--sp-1) * -1) var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
  }
  .summary.ready {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-3) var(--sp-4);
    color: var(--ok);
    font: var(--t-headline);
    background: var(--ok-soft);
    border-radius: var(--r-md);
  }
  .summary .line {
    display: block;
  }
  .cards {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-3) var(--sp-4);
    background: var(--s2);
    border-radius: var(--r-md);
  }
  .card-title {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    font: var(--t-headline);
    overflow-wrap: anywhere;
  }
  .name {
    font-weight: 400;
    color: var(--text-2);
  }
  .tile {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    color: var(--text-2);
    background: var(--s3);
    border-radius: var(--r-xs);
  }
  .problem .tile {
    color: var(--danger);
    background: var(--danger-soft);
  }
  .warning .tile {
    color: var(--warn);
    background: var(--warn-soft);
  }
  .tile.ok {
    color: var(--ok);
    background: var(--ok-soft);
  }
  .cmd {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-1) var(--sp-1) var(--sp-1) var(--sp-3);
    background: var(--s3);
    border-radius: var(--r-sm);
  }
  .cmd code {
    flex: 1;
    min-width: 0;
  }
  .label {
    color: var(--text-2);
    font: var(--t-caption);
  }
  .fix,
  .line {
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 400;
    overflow-wrap: anywhere;
  }
  code {
    font: 13px / 18px var(--mono);
    overflow-wrap: anywhere;
    user-select: all;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
  /* Notes and what passed: one island of rows, as everywhere in Settings. */
  .rows {
    background: var(--s2);
    border-radius: var(--r-md);
  }
  .row .cmd {
    margin-top: var(--sp-1);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: 44px;
    padding: var(--sp-2) var(--sp-4);
  }
  .row + .row {
    border-top: 1px solid var(--separator);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    overflow-wrap: anywhere;
  }
  details {
    flex: 1;
    min-width: 0;
  }
  summary {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    color: var(--text);
    cursor: default;
    list-style: none;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary > :global(.icon) {
    color: var(--text-3);
    transition: transform var(--dur-2) var(--ease-out);
  }
  details[open] summary > :global(.icon) {
    transform: rotate(180deg);
  }
  .passed {
    display: flex;
    gap: var(--sp-3);
    padding: var(--sp-2) 0 0 var(--sp-1);
  }
  .mark {
    flex: none;
    padding-top: 2px;
    width: calc(var(--ctl-sm) - var(--sp-1));
  }
  .mark.ok {
    color: var(--ok);
  }
  .mark.skipped {
    color: var(--text-2);
  }
  @media (forced-colors: active) {
    .summary.ready,
    .card,
    .rows {
      border: 1px solid CanvasText;
    }
  }
</style>
