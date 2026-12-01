<script lang="ts">
// "Second opinion" (`docs/specs/second-opinion.md`): on a press, another
// agent, another vendor's where one is ready, reads the changes and lists
// problems. Only when the person turned it on in Settings > Agents. The
// answer is plain text and decides nothing; a problem reaches the agent
// that made the change only through the comment box, when the person sends it.
import { agentPrefs } from "../agents/prefs.svelte";
import { providerName } from "../agents/providers.svelte";
import type { AgentKind, ReviewItem } from "../lib/protocol";
import type { Reading } from "./reading.svelte";
import { type Opinion, problemComment, reviewers } from "./second-opinion";

let {
  reading,
  item,
  task,
  author,
  startable,
  onselect,
  onask,
}: {
  reading: Reading<Opinion>;
  item: ReviewItem;
  task: string;
  /** The agent that made the change, if known. */
  author: AgentKind | null;
  startable: readonly AgentKind[];
  onselect: (path: string) => void;
  /** Puts a comment for the agent in the comment box, for the person to send. */
  onask: (text: string) => void;
} = $props();

const offered = $derived(reviewers(author, startable, item.mode === "isolated"));
let chosen = $state<AgentKind | null>(null);
const agent = $derived(chosen && offered.includes(chosen) ? chosen : (offered[0] ?? null));
const current = $derived(reading.state(item.id));
const stale = $derived(reading.stale(item));
const name = $derived(current ? providerName(current.agent) : "");

function ask(): void {
  if (agent) void reading.start(item, task, agent);
}
</script>

{#if agentPrefs.secondOpinion && (current || (agent && item.files.length > 0))}
  {#if !current && agent}
    <div class="ask">
      <button
        type="button"
        class="btn sm"
        data-testid="inbox-second-opinion"
        title={`${providerName(agent)} reads the changes and lists problems. It changes nothing and uses ${providerName(agent)}'s plan.`}
        onclick={ask}>Second opinion</button
      >
      {#if offered.length > 1}
        <select
          class="sm"
          aria-label="Agent for the second opinion"
          data-testid="inbox-second-opinion-agent"
          value={agent}
          onchange={(e) => (chosen = e.currentTarget.value as AgentKind)}
        >
          {#each offered as id (id)}
            <option value={id}>{providerName(id)}</option>
          {/each}
        </select>
      {/if}
    </div>
  {:else if current?.kind === "starting" || current?.kind === "running"}
    <div class="line" data-testid="inbox-second-opinion-running">
      <p role="status">{name} is reading the changes…</p>
      <button type="button" class="btn sm" onclick={() => reading.stop(item.id)}>Stop</button>
    </div>
  {:else if current?.kind === "error"}
    <div class="line error" data-testid="inbox-second-opinion-error">
      <p role="alert">{current.message}</p>
      <span class="buttons">
        <button type="button" class="btn sm" onclick={() => void reading.start(item, task, current.agent)}
          >Try again</button
        >
        <button type="button" class="btn quiet sm" onclick={() => reading.dismiss(item.id)}>Dismiss</button>
      </span>
    </div>
  {:else if current?.kind === "done"}
    <section class="card" aria-labelledby="inbox-opinion-title" data-testid="inbox-opinion">
      <h4 id="inbox-opinion-title">Second opinion · {name}</h4>
      {#if current.result.problems.length === 0}
        <p>No problems found.</p>
      {:else}
        <ul aria-label="Problems found">
          {#each current.result.problems as problem, i (i)}
            <li>
              <span class="severity {problem.severity}">{problem.severity}</span>
              <button type="button" class="link" title={problem.path} onclick={() => onselect(problem.path)}
                >{problem.path.split("/").at(-1)}{problem.line === null ? "" : `:${problem.line}`}</button
              >
              {problem.text}
              <button
                type="button"
                class="btn quiet sm"
                data-testid="inbox-opinion-send"
                title="Puts this in the comment box; you edit and send it."
                onclick={() => onask(problemComment(problem))}>Send to the agent</button
              >
            </li>
          {/each}
        </ul>
      {/if}
      {#if stale}
        <p class="hint warn" data-testid="inbox-opinion-stale">On earlier files: the changes moved on since.</p>
      {/if}
      <p class="hint">{name} wrote this; check the diff.</p>
      <div class="buttons">
        <button type="button" class="btn sm" onclick={() => void reading.start(item, task, current.agent)}
          >Ask again</button
        >
        <button type="button" class="btn quiet sm" onclick={() => reading.dismiss(item.id)}>Hide</button>
      </div>
    </section>
  {/if}
{/if}

<style>
  .ask {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    align-self: flex-start;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1) var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .line p {
    flex: 1 1 12em;
    min-width: 0;
    margin: 0;
  }
  .error {
    flex-direction: column;
    align-items: flex-start;
  }
  .error p {
    flex: none;
    color: var(--danger);
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-2);
    background: var(--s2);
    border-radius: var(--r-lg, var(--radius));
    font-size: var(--fs-ui);
    user-select: text;
  }
  h4 {
    margin: 0;
    font-size: var(--fs-ui);
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    overflow-wrap: anywhere;
  }
  .severity {
    display: inline-block;
    min-width: 4.5em;
    font: var(--t-small);
    color: var(--text-2);
  }
  .severity.high {
    color: var(--danger);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
  .hint {
    font: var(--t-small);
    color: var(--text-2);
  }
  .warn {
    color: var(--warn, var(--text-2));
  }
</style>
