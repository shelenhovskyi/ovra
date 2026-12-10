<script lang="ts">
// The Coordinator over a group of projects, or over all of them (Home), in
// the centre (docs/specs/project-groups.md, ADR 0038). It has no tasks: it
// answers from what the projects show, or hands each part of an ask to the
// project's own Coordinator, whose page then shows it and its work.
import AgentText from "../agents/AgentText.svelte";
import { MessageHistory } from "../agents/message-history";
import Pulse from "../kit/Pulse.svelte";
import type { Project, ProjectId } from "../lib/protocol";
import { intoProject } from "../needs/project";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { openProjects, projectMark, projectTitle } from "../shell/open-projects.svelte";
import { coordinatorThread, yourLines } from "./thread.svelte";

let { over, name }: { over: ProjectId; name: string } = $props();

const { transport, workspace } = useOvra();
const threads = coordinatorThread(transport);
$effect(() => threads.watch(over));
const entries = $derived(threads.entries(over));
const answering = $derived(threads.answering(over).length > 0);

let text = $state("");
let error = $state<string | null>(null);
let sending = $state(false);
/** Up in the empty box brings back the person's earlier lines here. */
const history = new MessageHistory();

/** Sends the person's words; the core writes their line and the one that answers it. */
async function send(): Promise<void> {
  const words = text.trim();
  if (!words || sending) return;
  sending = true;
  error = null;
  try {
    await transport.call({ method: "coordinator.send", params: { project: over, text: words } });
    text = "";
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    sending = false;
  }
}

/** Every project, open in the window or not: Home is over all of them. */
let known = $state<Project[]>([]);
$effect(() => {
  void transport.call({ method: "projects.list" }).then(
    (r) => (known = r.data),
    () => {},
  );
});

/** The project an ask went to, by id. */
function projectOf(id: ProjectId): Project | undefined {
  return openProjects().list.find((p) => p.id === id) ?? known.find((p) => p.id === id);
}

/** Opens that project's Coordinator, where the handed ask and its work show. */
async function openProject(id: ProjectId): Promise<void> {
  try {
    await intoProject(transport, workspace, id);
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
    return;
  }
  workspace.openCoordinator();
}
</script>

<section class="over" aria-label="{name} Coordinator">
  <header>
    <h2>{name}</h2>
  </header>
  <ol class="lines" aria-live="polite">
    {#each entries as entry (entry.id)}
      {#if entry.kind === "you"}
        <li class="you" data-entry={entry.id}>{entry.text}</li>
      {:else if entry.kind === "reply"}
        <li class="said" data-entry={entry.id}><AgentText text={entry.text} onlink={() => {}} /></li>
      {:else if entry.kind === "handed_to"}
        {@const to = projectOf(entry.project)}
        <li class="said handed" data-entry={entry.id} data-testid="over-handed">
          <button type="button" class="to" onclick={() => void openProject(entry.project)}>
            <span class="mark" aria-hidden="true">{projectMark(to?.name ?? "a project")}</span>
            <!-- With the repository it sits in, as the task list names it: two projects may share a name. -->
            {to ? projectTitle(to) : "a project"}
          </button>
          <p>{entry.text}</p>
        </li>
      {:else if entry.kind === "not_started"}
        <li class="said error" data-entry={entry.id}>{entry.message}</li>
      {/if}
    {/each}
    {#if answering}<li class="said thinking"><Pulse word="Reading the projects" /></li>{/if}
  </ol>
  <form
    class="msg-field bare"
    onsubmit={(event) => {
      event.preventDefault();
      void send();
    }}
  >
    <textarea
      class="msg-text"
      aria-label="Message to the {name} Coordinator"
      placeholder="Ask about {name}, or what to do across it"
      rows="1"
      bind:value={text}
      onkeydown={(event) => {
        const box = event.currentTarget;
        const back = event.isComposing
          ? null
          : history.key(event, text, box.selectionStart, box.selectionEnd, yourLines(entries));
        if (back !== null) {
          event.preventDefault();
          text = back;
          queueMicrotask(() => box.setSelectionRange(back.length, back.length));
          return;
        }
        if (event.code === "Enter" && !event.shiftKey && !event.isComposing) {
          event.preventDefault();
          void send();
        }
      }}
    ></textarea>
    <button type="submit" class="btn primary icon msg-send" aria-label="Send" title="Send (Enter)" disabled={!text.trim() || sending}
      ><Icon name="send" /></button
    >
  </form>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .over {
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
    width: min(100%, var(--read-w));
    height: 100%;
    margin-inline: auto;
    padding: var(--pad-panel);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg, 16px);
  }
  .lines {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--sp-4);
    margin: 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }
  .you {
    align-self: flex-end;
    max-width: 85%;
    padding: var(--sp-3) var(--sp-4);
    white-space: pre-wrap;
    background: var(--accent-soft);
    border-radius: var(--r-lg);
  }
  .handed {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding-inline-start: var(--sp-4);
    border-inline-start: 2px solid var(--separator);
  }
  .handed p {
    margin: 0;
    white-space: pre-wrap;
  }
  .to {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: var(--sp-2);
    padding: 0;
    color: var(--text-2);
    background: none;
    border: 0;
    cursor: pointer;
  }
  .mark {
    font-size: 11px;
    font-weight: 600;
  }
  .error {
    color: var(--danger);
  }
  .msg-field {
    flex: none;
  }
</style>
