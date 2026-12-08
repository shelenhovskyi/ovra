<script lang="ts">
// "What it remembers" (ADR 0034, docs/specs/plan-and-memory.md): the notes
// the Coordinator keeps for every later conversation, newest first, in place
// of the conversation. The person edits a note, makes it a rule in AGENTS.md
// or forgets it (Undo); the Coordinator writes them. `‹ Coordinator` and Esc
// go back.
import { untrack } from "svelte";
import { RULES_FILE } from "../../catalog/teach";
import Centre from "../../centre/Centre.svelte";
import { takeLostFocus } from "../../kit/focus-lost";
import UndoLine from "../../kit/UndoLine.svelte";
import type { MemoryKind, Note, Project } from "../../lib/protocol";
import { useOvra } from "../../shell/context";
import Icon from "../../shell/Icon.svelte";
import Chips from "../setup/Chips.svelte";
import { coordinatorThread } from "../thread.svelte";
import { coordinatorNotes, memoryPage } from "./notes.svelte";
import PlanLine from "./PlanLine.svelte";
import { coordinatorPlans } from "./plan.svelte";

const { project }: { project: Project } = $props();
const { transport, workspace } = useOvra();
const store = coordinatorNotes(transport);
const threads = coordinatorThread(transport);

const KIND: Record<MemoryKind, string> = {
  preference: "Preference",
  decision: "Decision",
  fact: "Fact",
  lesson: "Lesson",
};

/** Newest first, grouped by subject (ADR 0037): notes without one first. */
const notes = $derived.by(() => {
  const all = store.notes(project.id);
  const subjects = [...new Set(all.map((n) => n.subject ?? ""))].sort((a, b) => (a === "" ? -1 : b === "" ? 1 : 0));
  return subjects.flatMap((s) => all.filter((n) => (n.subject ?? "") === s));
});
const plans = coordinatorPlans(transport);
const plan = $derived(plans.plan(project.id));
/** Without a plan the page is only what it remembers. */
const showsPlan = $derived(plan?.on === true && memoryPage.view === "plan");
const VIEWS = [
  ["plan", "Plan", "The goal, the stops on the way and what was not taken"],
  ["memory", "Memory", "What the Coordinator remembers in every conversation"],
] as const;
let editing = $state<number | null>(null);
let draft = $state("");
let forgotten = $state<Note | null>(null);
let error = $state<string | null>(null);
let frame = $state<HTMLElement>();

$effect(() => {
  const id = project.id;
  untrack(() => {
    store.load(id).catch(() => {
      error = "Could not load what it remembers.";
    });
    plans.load(id).catch(() => {});
  });
});

function day(ms: number): string {
  return new Date(ms).toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

async function run(step: () => Promise<void>, failed: string): Promise<void> {
  error = null;
  try {
    await step();
  } catch {
    error = failed;
  }
}

function edit(note: Note): void {
  forgotten = null;
  editing = note.id;
  draft = note.text;
}

async function save(note: Note): Promise<void> {
  // Enter saves, and the blur that follows finds nothing left to save.
  if (editing !== note.id) return;
  const text = draft.trim();
  editing = null;
  if (!text || text === note.text) return;
  await run(() => store.edit(project.id, note.id, text), "Could not save it. Try again.");
}

async function forget(note: Note): Promise<void> {
  forgotten = note;
  await run(() => store.forget(project.id, note), "Could not forget it. Try again.");
}

async function rule(note: Note): Promise<void> {
  forgotten = null;
  await run(() => store.makeRule(project.id, note), "Could not add it to AGENTS.md. Try again.");
}

async function undo(): Promise<void> {
  const note = forgotten;
  forgotten = null;
  if (note) await run(() => store.unforget(project.id, note), "Could not bring it back. Try again.");
}

function said(note: Note): void {
  if (note.from === undefined) return;
  memoryPage.open = false;
  threads.show(workspace, note.from);
}

function field(node: HTMLInputElement): void {
  node.focus();
  node.select();
}

function editKey(event: KeyboardEvent, note: Note): void {
  if (event.code === "Enter") {
    event.preventDefault();
    void save(note);
  } else if (event.code === "Escape") {
    event.preventDefault();
    editing = null;
  }
}

function back(): void {
  memoryPage.open = false;
}

/** Esc goes back to the conversation, unless something on top took it. */
function key(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented || editing !== null) return;
  if (!frame || frame.closest("[inert]") || document.querySelector("dialog:modal, [role=menu]")) return;
  event.preventDefault();
  back();
}
</script>

<svelte:window onkeydown={key} />

<div class="memory" bind:this={frame}>
  <Centre label={plan?.on ? "Plan" : "What it remembers"} place="coordinator-memory">
    {#snippet trail()}
      <button type="button" class="btn quiet sm" data-testid="memory-back" onclick={back} {@attach takeLostFocus}
        ><Icon name="chevron-left" small />Coordinator</button
      >
    {/snippet}
    {#snippet actions()}
      <!-- Plan and Memory on the title's row, the size of every switch there. -->
      {#if plan?.on}
        <Chips
          label="Show"
          testid="memory-views"
          choices={VIEWS}
          value={memoryPage.view}
          line={false}
          onpick={(v) => (memoryPage.view = v)}
        />
      {/if}
    {/snippet}
    {#snippet body()}
      <div class="page" data-testid="memory-page">
        {#if showsPlan && plan}
          <PlanLine {project} {plan} />
        {:else}
        {#if forgotten}<UndoLine text="Forgot “{forgotten.text}”." onundo={() => void undo()} testid="memory-undo" />{/if}
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        {#if notes.length === 0}
          <p class="empty">Nothing yet. Tell the Coordinator how you like things done and it keeps it here.</p>
        {:else}
          <ul class="notes">
            {#each notes as note (note.id)}
              <li class="note" data-testid="memory-note">
                {#if editing === note.id}
                  <input
                    type="text"
                    aria-label="Note"
                    maxlength="200"
                    bind:value={draft}
                    use:field
                    onkeydown={(e) => editKey(e, note)}
                    onblur={() => void save(note)}
                  />
                {:else}
                  <p class="text">{note.text}</p>
                {/if}
                <p class="from">
                  {KIND[note.kind]} ·
                  {#if note.subject}{note.subject} ·{/if}
                  {#if note.from !== undefined}<button type="button" class="link" onclick={() => said(note)}
                      >you said</button
                    >{" "}·{/if}
                  {day(note.at_ms)}
                </p>
                <div class="buttons">
                  <button type="button" class="btn quiet sm" onclick={() => edit(note)}>Edit</button>
                  <button
                    type="button"
                    class="btn quiet sm"
                    title="Add it under Rules in AGENTS.md, which every agent reads"
                    onclick={() => void rule(note)}>Make it a rule</button
                  >
                  <button type="button" class="btn quiet sm" data-testid="memory-forget" onclick={() => void forget(note)}
                    >Forget</button
                  >
                </div>
              </li>
            {/each}
          </ul>
        {/if}
        <button type="button" class="btn quiet sm rules" onclick={() => workspace.openFile(RULES_FILE)}
          ><Icon name="rules" small />Rules every agent reads: {RULES_FILE}</button
        >
        {/if}
      </div>
    {/snippet}
  </Centre>
</div>

<style>
  .memory {
    position: relative;
    height: 100%;
    min-width: 0;
  }
  .page {
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
    padding: var(--sp-4) var(--centre-inset) var(--sp-8);
  }
  .notes {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .note {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    padding: var(--sp-3);
    background: var(--s2);
    border-radius: var(--r-control);
  }
  .text,
  .from,
  .empty,
  .error {
    margin: 0;
  }
  .from,
  .empty {
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  .link {
    padding: 0;
    font: inherit;
    color: inherit;
    text-decoration: underline;
    background: none;
    border: 0;
    cursor: pointer;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
    margin-inline-start: calc(-1 * var(--sp-2));
  }
  .rules {
    align-self: flex-start;
  }
</style>
