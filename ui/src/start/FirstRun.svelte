<script lang="ts">
// The board's first run (docs/specs/redesign-board.md, G5): what shows while
// no project is open. Three steps: an agent, the project's folder, the first
// task. Step 1 says the agent runs on the person's own account, billed there;
// its install help comes from the core (`InstallHint`) and is open from the start, so nothing jumps. Step 2 is open at once too: a person
// whose agent broke still reaches their projects. A known project opens the
// board; a folder chosen the first time asks for the first task in step 3.
// The page starts at the step that needs the person: a ready agent and a
// chosen folder are one line each (who bills and the folder's path in their
// tooltips; Settings > Agents and each task's More say who bills, ADR 0006),
// and step 3 shows once a folder is chosen (owner 2026-12-04, 2026-12-06:
// cut explanations rather than add help buttons).
import { untrack } from "svelte";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import SetupCard from "../agents/setup/AgentSetup.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { billingText } from "../agents/setup/claude-texts";
import type { Project } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import FolderBrowser from "../tree/FolderBrowser.svelte";
import { FolderOpener } from "../tree/folder-opener.svelte";
import ProjectList from "../tree/ProjectList.svelte";
import { firstAgent, stepStates } from "./steps";

const { transport, workspace } = useOvra();
const accounts = claudeAccounts(transport);
const names = providers(transport);
const sessions = agentSessions(transport);

/** Whether any project was known when the first run showed: then a chosen folder opens the board. */
let known = $state<boolean | null>(null);
/** The folder chosen here the first time, waiting for its first task. */
let chosen = $state<Project | null>(null);
let task = $state("");
let busy = $state(false);
let error = $state<string | null>(null);
let field = $state<HTMLTextAreaElement>();

const opener = new FolderOpener(transport, (project) => {
  if (known === false) {
    chosen = project;
    queueMicrotask(() => field?.focus());
  } else workspace.project = project;
});

$effect(() =>
  untrack(() => {
    void accounts.ensure(null).catch(() => undefined);
    transport
      .call({ method: "projects.list" })
      .then(({ data }) => (known = data.length > 0))
      .catch(() => (known = true));
  }),
);

const claude = $derived(accounts.signedIn?.setup);
const agent = $derived(firstAgent(claude !== undefined, names.startable));
const states = $derived(stepStates(accounts.overview ? agent !== null : null, chosen !== null));
const billing = $derived(claude ? billingText(claude) : null);

async function start(): Promise<void> {
  const project = chosen;
  const prompt = task.trim();
  if (!project || !prompt || !agent || busy) return;
  busy = true;
  error = null;
  try {
    // Through the Coordinator: its conversation, where the person lands, holds their line and "Started".
    if (agent === "claude") await sessions.startTask(project.id, prompt, [], "claude", null, true);
    else await sessions.startAttempts(project.id, prompt, [agent], [], null, false, [], true);
    workspace.project = project;
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  } finally {
    busy = false;
  }
}

/** Enter starts, Shift+Enter makes a new line: as in the Coordinator box the person lands on. */
function onkeydown(event: KeyboardEvent): void {
  const composing = event.isComposing || event.keyCode === 229;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey && !composing) {
    event.preventDefault();
    void start();
  }
}
</script>

<!-- It scrolls only in a window too short for it. -->
<main class="first" data-testid="first-run" data-scroll-fallback>
  <header>
    <h1>Welcome to Ovra</h1>
  </header>
  {#if opener.browsing}
    <FolderBrowser {transport} {opener} onclose={() => (opener.browsing = false)} />
  {/if}
  <ol>
    <li
      class={states[0]}
      class:line={states[0] === "done" && !billing?.warning}
      aria-current={states[0] === "now" ? "step" : undefined}
      data-testid="step-agent"
    >
      <span class="num" aria-hidden="true">{#if states[0] === "done"}<Icon name="check" small />{:else}1{/if}</span>
      <div class="text">
        {#if states[0] === "done" && !billing?.warning}
          <p class="note" title={billing?.paid ?? "Billed to your own account."}>
            <strong>{names.name(agent ?? "claude")} is ready</strong>
          </p>
        {:else if states[0] === "done"}
          <h2>{names.name(agent ?? "claude")} is ready</h2>
          {#if billing?.warning}
            <p class="warning" role="note">{billing.warning}</p>
          {:else}
            <p class="note">
              {billing?.paid ?? "Billed to your own account."}
            </p>
          {/if}
        {:else}
          <h2>Choose an agent</h2>
          <p class="note">
            It runs on your own account, which is billed for usage.
          </p>
          {#if accounts.overview}
            <SetupCard open plain />
            <p class="note">
              Gemini or Codex instead?
              <button type="button" class="btn quiet sm" onclick={() => openSettings("agents")}
                >Set them up in Settings</button
              >
            </p>
          {:else}
            <p class="note" role="status">Looking for agents on this computer…</p>
          {/if}
        {/if}
      </div>
    </li>
    <li
      class={states[1]}
      class:line={chosen !== null}
      aria-current={states[1] === "now" ? "step" : undefined}
      data-testid="step-folder"
    >
      <span class="num" aria-hidden="true">{#if states[1] === "done"}<Icon name="check" small />{:else}2{/if}</span>
      <div class="text">
        {#if chosen}
          <p class="note" title={chosen.root}><strong>{chosen.name}</strong></p>
        {:else}
          <h2>Choose your project folder</h2>
          <ProjectList {transport} {opener} bare />
        {/if}
      </div>
    </li>
    {#if chosen}
    <li class={states[2]} aria-current={states[2] === "now" ? "step" : undefined} data-testid="step-task">
      <span class="num" aria-hidden="true">3</span>
      <div class="text">
        <h2>Your first task</h2>
        {#if chosen}
          <textarea
            bind:this={field}
            bind:value={task}
            rows="3"
            placeholder="e.g. Add a health check to the API"
            aria-label="Your first task"
            {onkeydown}
          ></textarea>
          {#if error}<p class="error" role="alert">{error}</p>{/if}
          {#if !agent}<p class="note">Set up an agent in step 1 to start it.</p>{/if}
          <div class="buttons">
            <button type="button" class="btn quiet" onclick={() => (workspace.project = chosen)}
              >Open the project without a task</button
            >
            <button
              type="button"
              class="btn primary"
              disabled={busy || !agent || task.trim() === ""}
              onclick={() => void start()}
              title="Start task (Enter)"
              data-testid="first-start">{busy ? "Starting…" : "Start task"}</button
            >
          </div>
        {/if}
      </div>
    </li>
    {/if}
  </ol>
</main>

<style>
  .first {
    box-sizing: border-box;
    height: 100%;
    padding: var(--sp-16) var(--sp-8) var(--scroll-end);
    overflow-y: auto;
    background: var(--s1);
  }
  header,
  ol {
    max-width: 640px;
    margin: 0 auto;
  }
  h1 {
    margin: 0 0 var(--sp-8);
    font: var(--t-title1);
  }
  ol {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    gap: var(--sp-4);
    padding: var(--sp-5);
    background: var(--s2);
    border-radius: var(--r-lg);
    box-shadow: 0 0 0 1px var(--separator);
  }
  li.later {
    background: transparent;
  }
  /* A ready agent: one quiet line, no card. */
  li.line {
    padding: 0 var(--sp-5);
    background: transparent;
    box-shadow: none;
  }
  li.line {
    align-items: center;
  }
  li.line strong {
    color: var(--text);
    font-weight: 600;
  }
  .num {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
    background: var(--s3);
    border-radius: var(--r-pill);
  }
  .now .num {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--sp-3);
    min-width: 0;
  }
  h2 {
    margin: 0;
    font: var(--t-title3);
    line-height: var(--ctl-sm);
  }
  .later h2 {
    color: var(--text-2);
  }
  .note,
  .warning,
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .warning {
    color: var(--text);
  }
  .error {
    color: var(--danger);
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    font: var(--t-body);
    color: var(--text);
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
    resize: vertical;
  }
  textarea::placeholder {
    color: var(--text-2);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
</style>
