<script lang="ts">
// The Coordinator field, fixed at the bottom of Needs you. A press or Mod+N
// opens the same composer upward in the same place, as wide as the column;
// `@` adds files and issues, `/` the project's commands, and files can be
// dropped or pasted. Start leaves the field empty with the focus in it.
// Why a task cannot start is one line with one button, before the press.
import ContextInput from "../agents/ContextInput.svelte";
import LinkedRepos from "../agents/LinkedRepos.svelte";
import { providers } from "../agents/providers.svelte";
import SlashMenu from "../agents/SlashMenu.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import Popover from "../kit/Popover.svelte";
import type { AgentKind, AgentModel, ProjectId } from "../lib/protocol";
import { openTask } from "../sheet/memory.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { Composer, How } from "./new-task.svelte";
import Started, { type Notice } from "./Started.svelte";

let {
  composer,
  project,
  height = $bindable(0),
  field = $bindable(),
  onstarted,
  notice = null,
  ondismiss = () => {},
}: {
  composer: Composer;
  project: { id: ProjectId; name: string };
  /** How tall it is now, so the column can be scrolled clear of it. */
  height?: number;
  field?: HTMLTextAreaElement;
  onstarted?: () => void;
  /** The line over the field: a task started or archived, or what changed while the person was away. */
  notice?: Notice | null;
  ondismiss?: () => void;
} = $props();

const { transport, workspace } = useOvra();
const agents = providers(transport);
const accounts = claudeAccounts(transport);

/** Other projects a task could change too (ADR 0018): with none, there is one repository and no chip. */
let others = $state(0);
$effect(() => {
  if (!composer.offersRepos) return;
  let gone = false;
  transport
    .call({ method: "projects.list" })
    .then(({ data }) => {
      if (!gone) others = data.filter((p) => p.id !== project.id).length;
    })
    .catch(() => {
      // Nothing to link: the chip stays hidden.
    });
  return () => {
    gone = true;
  };
});

/** Which of the composer's menus is open. */
let menu = $state<"more" | "repos" | null>(null);

const HOW: { id: How; label: string; tip: string }[] = [
  {
    id: "coordinator",
    label: "Coordinator",
    tip: "Splits the task and gives the parts to agents, each in its own copy",
  },
  { id: "solo", label: "One agent, no Coordinator", tip: "One agent works on it in its own copy" },
  {
    id: "folder",
    label: "Work in my folder, not in a copy",
    tip: "Changes your files directly; edits and commands ask first",
  },
  { id: "research", label: "Research only, change nothing", tip: "Reads the project and the web and reports back" },
];
const MODELS: { id: AgentModel | null; label: string }[] = [
  { id: null, label: "Account's default" },
  { id: "opus", label: "Opus" },
  { id: "sonnet", label: "Sonnet" },
  { id: "haiku", label: "Haiku" },
];

/** The ways the chosen agent can run: only Claude coordinates and researches. */
const ways = $derived(
  HOW.filter(
    (h) =>
      composer.agent === "claude" ||
      h.id === "solo" ||
      (h.id === "folder" && agents.info(composer.agent)?.capabilities.enforced_policy === true),
  ),
);
/** What More says beside its name when something other than the default is chosen. */
const chosen = $derived(
  [
    composer.how !== "coordinator" ? HOW.find((h) => h.id === composer.how)?.label.split(",")[0] : "",
    composer.agent !== "claude" ? agents.name(composer.agent) : "",
  ]
    .filter(Boolean)
    .join(" · "),
);

function pickAgent(agent: AgentKind): void {
  composer.agent = agent;
  if (!ways.some((h) => h.id === composer.how)) composer.how = ways[0]?.id ?? "solo";
}
const keys = formatShortcut(liveKeys("Mod+N", inBrowserTab()), isApple());

let slash = $state<SlashMenu>();
let context = $state<ContextInput>();

const blocker = $derived(composer.blocker);

function refresh(): void {
  slash?.refresh();
  context?.refresh();
}

async function start(): Promise<void> {
  if ((await composer.start()) !== null) onstarted?.();
  field?.focus();
}

function keydown(event: KeyboardEvent): void {
  if (slash?.keydown(event) || context?.keydown(event)) return;
  if (event.code === "Escape" && !event.defaultPrevented) {
    event.preventDefault();
    composer.open = false;
    return;
  }
  const composing = event.isComposing || event.keyCode === 229;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey && !composing) {
    event.preventDefault();
    void start();
  }
}

/** Opens the composer and puts the focus in its field. */
export async function focus(): Promise<void> {
  composer.open = true;
  await Promise.resolve();
  field?.focus();
  // A draft or a handed-over text goes on where it ends.
  field?.setSelectionRange(composer.text.length, composer.text.length);
}
</script>

<div class="composer" class:open={composer.open} data-testid="coordinator-field" bind:clientHeight={height}>
  {#if notice}<Started {notice} {ondismiss} />{/if}
  {#if !composer.open}
    <button
      type="button"
      class="closed"
      title="Tell the Coordinator what to do ({keys})"
      aria-label="New task{composer.text ? ': draft' : ''}"
      onclick={() => void focus()}
    >
      <Icon name="plus" />
      <span class="hint" class:draft={composer.text !== ""}>{composer.text || "What should be done?"}</span>
      <kbd>{keys}</kbd>
    </button>
  {:else}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void start();
      }}
    >
      <textarea
        id="coordinator-field"
        aria-label="New task for the Coordinator"
        rows="3"
        placeholder="What should be done?"
        title="The Coordinator splits the task and gives the parts to agents"
        bind:this={field}
        bind:value={composer.text}
        oninput={refresh}
        onclick={refresh}
        onkeydown={keydown}
      ></textarea>
      <SlashMenu
        bind:this={slash}
        {field}
        bind:value={composer.text}
        project={project.id}
        commands={composer.agent === "claude"}
        id="coordinator-slash"
      />
      <ContextInput
        bind:this={context}
        {field}
        bind:value={composer.text}
        project={project.id}
        target={composer.target}
        id="coordinator-context"
      />
      {#if blocker}
        <p class="note">
          <span>{blocker.text}</span>
          {#if blocker.action && "open" in blocker.action}
            {@const session = blocker.action.open}
            <button type="button" class="btn sm" onclick={() => openTask(workspace, session)}
              >{blocker.action.label}</button
            >
          {:else if blocker.action}
            {@const settings = blocker.action.settings}
            <button type="button" class="btn sm" onclick={() => (workspace.place.settings = settings)}
              >{blocker.action.label}</button
            >
          {/if}
        </p>
      {:else if composer.error}
        <p class="note" role="alert">{composer.error}</p>
      {/if}
      <div class="row">
        {#if composer.offersRepos && others > 0}
          <span class="anchor">
            <button
              type="button"
              class="btn quiet sm"
              aria-haspopup="dialog"
              aria-expanded={menu === "repos"}
              title="Other repositories this task changes too"
              onclick={() => (menu = menu === "repos" ? null : "repos")}
              >{project.name}{composer.repos.length > 0 ? ` and ${composer.repos.length} more` : ""}</button
            >
            {#if menu === "repos"}
              <div class="up">
                <Popover label="Repositories for this task" onclose={() => (menu = null)}>
                  <LinkedRepos project={project.id} bind:picked={composer.repos} />
                </Popover>
              </div>
            {/if}
          </span>
        {/if}
        <span class="anchor">
          <button
            type="button"
            class="btn quiet sm"
            aria-haspopup="dialog"
            aria-expanded={menu === "more"}
            onclick={() => (menu = menu === "more" ? null : "more")}
            ><Icon name="settings" small />More{chosen ? ` · ${chosen}` : ""}</button
          >
          {#if menu === "more"}
            <div class="up">
              <Popover label="For this task" onclose={() => (menu = null)}>
                <div class="menu">
                  {#if agents.startable.length > 1}
                    <p class="cap">Agent</p>
                    {#each agents.startable as agent (agent)}
                      <button
                        type="button"
                        class="item"
                        role="menuitemradio"
                        aria-checked={composer.agent === agent}
                        onclick={() => pickAgent(agent)}>{agents.name(agent)}</button
                      >
                    {/each}
                  {/if}
                  <p class="cap">How it works</p>
                  {#each ways as way (way.id)}
                    <button
                      type="button"
                      class="item"
                      role="menuitemradio"
                      aria-checked={composer.how === way.id}
                      title={way.tip}
                      onclick={() => (composer.how = way.id)}>{way.label}</button
                    >
                  {/each}
                  {#if composer.offersPlan}
                    <label class="item check">
                      <input type="checkbox" bind:checked={composer.plan} />
                      Show me a plan first
                    </label>
                  {/if}
                  {#if composer.agent === "claude" && accounts.list.length > 1}
                    <p class="cap">Account</p>
                    {#each accounts.list as state (state.account.id)}
                      <button
                        type="button"
                        class="item"
                        role="menuitemradio"
                        aria-checked={(composer.account ?? accounts.projectAccount) === state.account.id}
                        onclick={() => (composer.account = state.account.id)}>{state.account.name}</button
                      >
                    {/each}
                  {/if}
                  {#if composer.offersModel}
                    <p class="cap">Model</p>
                    {#each MODELS as model (model.label)}
                      <button
                        type="button"
                        class="item"
                        role="menuitemradio"
                        aria-checked={composer.model === model.id}
                        onclick={() => (composer.model = model.id)}>{model.label}</button
                      >
                    {/each}
                  {/if}
                  {#if composer.offersAttempts}
                    <p class="cap">Attempts, each in its own copy</p>
                    {#each [1, 2, 3] as tries (tries)}
                      <button
                        type="button"
                        class="item"
                        role="menuitemradio"
                        aria-checked={composer.tries === tries}
                        onclick={() => (composer.tries = tries)}>{tries === 1 ? "1 attempt" : `${tries} attempts`}</button
                      >
                    {/each}
                  {/if}
                </div>
              </Popover>
            </div>
          {/if}
        </span>
        <span class="grow"></span>
        <button type="button" class="btn quiet" onclick={() => (composer.open = false)}>Close</button>
        <button type="submit" class="btn primary" disabled={!composer.canStart}>Start task</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .composer {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    padding: var(--sp-2);
    background: var(--s2);
    border-radius: var(--r-xl);
    box-shadow: var(--card-shadow);
  }
  .closed {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    min-height: var(--ctl-lg);
    padding: 0 var(--sp-3);
    color: var(--text-2);
    font: var(--t-body);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-pill);
    cursor: text;
  }
  .closed:hover {
    background: var(--s3);
  }
  .hint {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .hint.draft {
    color: var(--text);
  }
  kbd {
    flex: none;
    padding: 0 var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    border: 1px solid var(--separator);
    border-radius: var(--r-xs);
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--gap-ctl);
  }
  textarea {
    width: 100%;
    min-height: calc(var(--sp-16) + var(--sp-6));
    max-height: 40vh;
    padding: var(--sp-3);
    color: var(--text);
    font: var(--t-body);
    background: transparent;
    border: 0;
    border-radius: var(--r-lg);
    resize: none;
  }
  .note {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    margin: 0;
    padding: 0 var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .note span {
    flex: 1;
    min-width: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
  }
  .grow {
    flex: 1;
  }
  .anchor {
    position: relative;
  }
  .up {
    position: absolute;
    bottom: calc(100% + var(--sp-2));
    left: 0;
    z-index: 2;
    width: max-content;
    max-width: calc(var(--sp-16) * 5);
  }
  .menu {
    display: flex;
    flex-direction: column;
  }
  .cap {
    margin: var(--sp-2) var(--sp-3) var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
  }
  .cap:first-child {
    margin-top: 0;
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl-sm);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
  }
  .item:hover {
    background: var(--s3);
  }
  .item[aria-checked="true"] {
    color: var(--accent);
    font-weight: 600;
  }
  @media (forced-colors: active) {
    .composer {
      border: 1px solid CanvasText;
    }
  }
</style>
