<script lang="ts">
// A project's Coordinator on the phone (ADR 0032, item 19): its conversation
// since the person last started over, a box to tell it something, and Start
// or Not now on a task it proposed. The tasks it starts from here never run
// at Bypass; the core decides that (`crates/core/src/companion.rs`). How
// much it decides alone is picked here too (ADR 0028): never the access.
import EditSent from "../agents/EditSent.svelte";
import { coordinatorRows } from "../coordinator/export";
import { awayLine, awayNext, itemWord } from "../coordinator/report";
import { DECIDES } from "../coordinator/setup/words";
import { openProposals, sinceFresh } from "../coordinator/thread.svelte";
import { WORD } from "../kit/status";
import type { Decides, ReportItem } from "../lib/protocol";
import { waitingTasks } from "../needs/queue";
import Icon from "../shell/Icon.svelte";
import { awayBlock, inAway, type Seen } from "./away";
import Compose from "./Compose.svelte";
import { renderPhoneChat } from "./chat";
import Header from "./Header.svelte";
import Mark from "./Mark.svelte";
import PhoneReact from "./PhoneReact.svelte";
import type { Phone } from "./phone.svelte";
import { longPress } from "./press";
import { href } from "./route";
import Screen from "./Screen.svelte";
import { phoneNeeds, phoneTasks } from "./tasks";

let {
  phone,
  project: asked,
  seen = null,
  back = Date.now(),
}: {
  phone: Phone;
  project?: string;
  /** When the phone was put away, and when it came back: "While you were away" sums what came between. */
  seen?: Seen | null;
  back?: number;
} = $props();

const project = $derived(phone.project(asked ?? "")?.id ?? asked ?? phone.projects[0]?.id ?? "");
/** Home's or a group's Coordinator: it hands asks on and has no tasks or settings of its own. */
const over = $derived(project === "home" || project.startsWith("group:"));
const now = $derived(sinceFresh(phone.coordinator.entries(project)).now);
const away = $derived(over ? null : awayBlock(now, seen, back));
/** The tasks the away block names are said there once. */
const rows = $derived(
  coordinatorRows(now, (s) => phone.session(s)?.title || "Task").filter(({ entry }) => !inAway(entry, away)),
);
const tasks = $derived(phoneTasks(phone));
/** Each task's word now, as Tasks says it. */
function wordOf(item: ReportItem) {
  return tasks.find((t) => t.lead === item.session)?.word ?? itemWord(item);
}
const awayStep = $derived(away && awayNext(away.done, waitingTasks(phoneNeeds(phone)) > 0, wordOf));
const awayHref = $derived(
  awayStep?.kind === "needs"
    ? href({ screen: "home" })
    : awayStep?.kind === "look"
      ? href({ screen: "review", session: awayStep.session })
      : awayStep
        ? href({ screen: "task", session: awayStep.session })
        : null,
);
const proposals = $derived(new Set(openProposals(now).map((p) => p.reply_to)));
const thinking = $derived(phone.coordinator.answering(project).length > 0);
const partial = $derived(phone.coordinator.partial(project));
let text = $state("");
let sending = $state(false);
/** The person's line being edited in place. */
let editing = $state<number | null>(null);
/** The next task asks before each step: a phone may lower a task's level, never raise it. */
let askFirst = $state(false);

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

async function send(): Promise<void> {
  const said = text.trim();
  if (!said || sending || !project) return;
  sending = true;
  if (await phone.tell(project, said, askFirst)) text = "";
  sending = false;
}

const decides = $derived(phone.coordinator.decides(project));

function setDecides(event: Event): void {
  const picked = (event.currentTarget as HTMLSelectElement).value as Decides;
  void phone.coordinator.setDecides(project, picked).catch((err: unknown) => {
    phone.error = err instanceof Error ? err.message : String(err);
  });
}

function pick(event: Event): void {
  location.hash = href({ screen: "coordinator", project: (event.currentTarget as HTMLSelectElement).value });
}
/** The Coordinator line whose quick reactions are open. */
let picking = $state<number | null>(null);
</script>

{#snippet top()}
  <Header title="Coordinator" status={phone.status} retry={() => phone.retry()}>
    {#snippet sub()}
      {#if phone.projects.length > 1}
        {#if !over}<Mark projects={phone.projects} id={project} />{/if}
        <select class="project bare" aria-label="Project" value={project} onchange={pick}>
          <!-- Home and each group have a Coordinator over their projects (ADR 0038). -->
          <option value="home">Home</option>
          {#each phone.groups as g (g.id)}
            <option value="group:{g.id}">{g.name}</option>
          {/each}
          {#each phone.projects as p (p.id)}
            <option value={p.id}>{p.name}</option>
          {/each}
        </select>
      {:else if phone.project(project)}
        <Mark projects={phone.projects} id={project} />{phone.project(project)?.name}
      {/if}
      {#if project && !over}
        {" · "}<select
          class="bare decides"
          aria-label="Decides"
          title={DECIDES.find(([v]) => v === decides)?.[2]}
          value={decides}
          onchange={setDecides}
        >
          {#each DECIDES as [value, label] (value)}
            <option {value}>{label}</option>
          {/each}
        </select>
      {/if}
    {/snippet}
  </Header>
{/snippet}

{#snippet foot()}
  <Compose label="Message" placeholder="Tell the Coordinator…" busy={sending} bind:value={text} onsend={() => void send()}>
    {#snippet extra()}
      <button
        type="button"
        class="ask-first"
        aria-pressed={askFirst}
        title="A task it starts asks before each step"
        onclick={() => (askFirst = !askFirst)}>Ask first</button
      >
    {/snippet}
  </Compose>
{/snippet}

<Screen {top} foot={project ? foot : undefined} stick>
{#if phone.loaded && !project}
  <p class="empty">Add a project on your computer first.</p>
{:else}
  <ol class="log" aria-label="Conversation">
    {#each rows as { entry, said } (entry.id)}
      {#if away && entry.id === away.before}{@render awayLines()}{/if}
      {#if entry.kind === "reacted"}
        <!-- A yes by reaction: the chip under the answer says it. -->
      {:else if entry.kind === "you" && editing === entry.id}
        <li class="you editing">
          <EditSent
            text={entry.text}
            oncancel={() => (editing = null)}
            onsave={(text) => {
              editing = null;
              void phone.editLine(project, entry.id, text);
            }}
          />
        </li>
      {:else if entry.kind === "you"}
        <li class="you">
          <!-- A long press on the person's own words edits them (docs/specs/edit-message.md); what was attached
               at the computer is edited there. -->
          <span {@attach (el) => (entry.context?.length ? undefined : longPress(el, () => (editing = entry.id)))}
            >{entry.text}</span
          >{#if entry.edited}<span class="edited">edited</span>{/if}
          <PhoneReact reactions={entry.reactions ?? []} agent="Coordinator" mine />
        </li>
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
        <li>
          <div class="md" {@attach (el) => longPress(el, () => (picking = entry.id))}>{@html renderPhoneChat(said.text)}</div>
          <PhoneReact
            reactions={entry.reactions ?? []}
            picking={picking === entry.id}
            agent="Coordinator"
            onreact={(emoji, on) => void phone.reactLine(project, entry.id, emoji, on)}
            onclose={() => (picking = null)}
          />
        </li>
      {/if}
    {/each}
    {#if away && (away.before === null || !rows.some(({ entry }) => entry.id === away.before))}{@render awayLines()}{/if}
    {#if partial}
      <li class="md">{@html renderPhoneChat(partial.text)}</li>
    {:else if thinking}
      <li class="note" role="status">Thinking…</li>
    {/if}
  </ol>

  {#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}
{/if}
</Screen>

<!-- What finished while the phone was away, as the computer's Coordinator page says it (round 13, 3A). -->
{#snippet awayLines()}
  {#if away}
    <li class="away" data-testid="phone-away">
      <p class="note">While you were away · {away.words}</p>
      <ul>
        {#each away.done as item (item.session)}
          {@const line = awayLine(item)}
          <li>
            <a href={href({ screen: "task", session: item.session })}>{phone.session(item.session)?.title || "Task"}</a>
            {" · "}{WORD[wordOf(item)]}
            {#if line}<p class="note">{line}</p>{/if}
          </li>
        {/each}
      </ul>
      {#if awayStep && awayHref}<a class="btn" href={awayHref} data-testid="phone-away-next">{awayStep.label}</a>{/if}
    </li>
  {/if}
{/snippet}

<style>
  .away ul {
    list-style: none;
    padding: 0;
    margin: var(--sp-2) 0;
    display: grid;
    gap: var(--sp-2);
  }
  .away p {
    margin: 0;
  }
  /* The project's name, opening the list of projects: a word, not a field. */
  .project,
  .decides {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--accent);
    font: inherit;
    /* A taller target than the line it sits in. */
    padding: var(--sp-3) 0;
    margin-block: calc(-1 * var(--sp-3));
  }
  .empty {
    color: var(--text-2);
    text-align: center;
    padding-top: 20vh;
  }
  .log {
    list-style: none;
    padding: 0;
    margin: 0;
    display: grid;
    /* A track no wider than the screen: a wide table scrolls in its own box. */
    grid-template-columns: minmax(0, 1fr);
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
  .you.editing {
    width: 85%;
  }
  .edited {
    margin-left: var(--sp-2);
    color: var(--text-2);
    font-size: 0.8125rem;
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
  .error {
    color: var(--danger);
  }
  .ask-first {
    flex: none;
    height: max(44px, 2.75rem);
    padding: 0 var(--sp-3);
    border-radius: 1.375rem;
    border: 1px solid var(--separator);
    background: var(--s1);
    color: var(--text-2);
  }
  .ask-first[aria-pressed="true"] {
    color: var(--accent);
    border-color: var(--accent);
  }
</style>
