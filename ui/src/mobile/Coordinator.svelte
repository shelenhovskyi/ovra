<script lang="ts">
// A project's Coordinator on the phone (ADR 0032, item 19): its conversation
// since the person last started over, a box to tell it something, and Start
// or Not now on a task it proposed. The tasks it starts from here never run
// at Bypass; the core decides that (`crates/core/src/companion.rs`).
import { coordinatorRows } from "../coordinator/export";
import { openProposals, sinceFresh } from "../coordinator/thread.svelte";
import Icon from "../shell/Icon.svelte";
import { renderPhoneChat } from "./chat";
import Header from "./Header.svelte";
import type { Phone } from "./phone.svelte";
import { href } from "./route";

let { phone, project: asked }: { phone: Phone; project?: string } = $props();

const project = $derived(phone.project(asked ?? "")?.id ?? asked ?? phone.projects[0]?.id ?? "");
const now = $derived(sinceFresh(phone.coordinator.entries(project)).now);
const rows = $derived(coordinatorRows(now, (s) => phone.session(s)?.title || "Task"));
const proposals = $derived(new Set(openProposals(now).map((p) => p.reply_to)));
const thinking = $derived(phone.coordinator.answering(project).length > 0);
const partial = $derived(phone.coordinator.partial(project));
let text = $state("");
let sending = $state(false);

$effect(() => {
  if (project && phone.status === "open") phone.coordinator.watch(project);
});

// Lines that come while the screen shows are read here, as on the desktop.
$effect(() => {
  phone.coordinator.onScreen = project || null;
  if (project && phone.coordinator.unread(project) > 0) void phone.coordinator.read(project);
  return () => {
    phone.coordinator.onScreen = null;
  };
});

async function send(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  const said = text.trim();
  if (!said || sending || !project) return;
  sending = true;
  if (await phone.tell(project, said)) text = "";
  sending = false;
}

function pick(event: Event): void {
  location.hash = href({ screen: "coordinator", project: (event.currentTarget as HTMLSelectElement).value });
}
</script>

<Header title="Coordinator" status={phone.status} />

{#if phone.projects.length > 1}
  <select class="project" aria-label="Project" value={project} onchange={pick}>
    {#each phone.projects as p (p.id)}
      <option value={p.id}>{p.name}</option>
    {/each}
  </select>
{/if}

{#if phone.loaded && !project}
  <p class="empty">Add a project on your computer first.</p>
{:else}
  <ol class="log" aria-label="Conversation">
    {#each rows as { entry, said } (entry.id)}
      {#if entry.kind === "you"}
        <li class="you">{entry.text}</li>
      {:else if entry.kind === "started"}
        <li class="note">
          <Icon name="check" small /><a href={href({ screen: "task", session: entry.session })}>{said.text}</a>
        </li>
      {:else if entry.kind === "proposed" && proposals.has(entry.reply_to)}
        <li class="card" data-testid="proposal">
          <p>This needs a task. Shall I start it?</p>
          <span class="buttons">
            <button
              type="button"
              class="btn primary"
              onclick={() => void phone.startProposed(project, entry.reply_to)}>Start</button
            >
            <button type="button" class="btn" onclick={() => void phone.notNow(project, entry.reply_to)}>Not now</button>
          </span>
        </li>
      {:else if entry.kind !== "proposed"}
        <!-- renderPhoneChat keeps only safe tags and attributes, and no links. -->
        <li class="md">{@html renderPhoneChat(said.text)}</li>
      {/if}
    {/each}
    {#if partial}
      <li class="md">{@html renderPhoneChat(partial.text)}</li>
    {:else if thinking}
      <li class="note" role="status">Thinking…</li>
    {/if}
  </ol>

  {#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}

  <form class="compose" onsubmit={send}>
    <textarea aria-label="Message" placeholder="Tell the Coordinator…" rows="2" bind:value={text}></textarea>
    <button type="submit" class="btn primary" aria-disabled={sending || !text.trim()}>Send</button>
  </form>
{/if}

<style>
  .project {
    width: 100%;
    margin-bottom: var(--sp-3);
  }
  .empty {
    color: var(--text-2);
    text-align: center;
    padding-top: 20vh;
  }
  .log {
    list-style: none;
    padding: 0;
    margin: var(--sp-3) 0 var(--sp-5);
    display: grid;
    gap: var(--sp-3);
  }
  .log li {
    overflow-wrap: anywhere;
  }
  .you {
    justify-self: end;
    max-width: 85%;
    background: color-mix(in srgb, var(--accent) 14%, var(--s1));
    padding: var(--sp-2) var(--sp-4);
    border-radius: var(--r-lg);
    white-space: pre-wrap;
  }
  .note {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--text-2);
    font: var(--t-small);
  }
  .note :global(.icon) {
    color: var(--text-3);
    flex: none;
  }
  .card p {
    margin: 0 0 var(--sp-3);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  .md :global(p) {
    margin: 0 0 var(--sp-2);
  }
  .md :global(pre) {
    white-space: pre-wrap;
    font: 400 0.8125rem / 1.125rem var(--mono);
  }
  .error {
    color: var(--danger);
  }
  .compose {
    position: sticky;
    bottom: max(var(--sp-3), env(safe-area-inset-bottom));
    display: flex;
    align-items: flex-end;
    gap: var(--sp-2);
    padding: var(--sp-2);
    background: var(--s1);
    box-shadow: var(--card-shadow);
    border-radius: var(--r-lg);
  }
  .compose textarea {
    border: 0;
    background: transparent;
    resize: none;
    padding: var(--sp-2) var(--sp-3);
  }
  .compose textarea:focus {
    outline: none;
  }
  .compose:focus-within {
    box-shadow:
      0 0 0 1px var(--accent),
      var(--card-shadow);
  }
</style>
