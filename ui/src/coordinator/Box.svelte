<script lang="ts">
// The new-task box (track P): the Coordinator page's dock and the `Mod+N`
// box draw this same form over the window's one `CoordinatorBox`. `@` adds
// files and issues, `/` the project's commands; Enter starts, Shift+Enter
// is a new line. Why a task cannot start is one line with one button,
// before the press. After Start the box is empty and keeps the focus.
import ContextInput from "../agents/ContextInput.svelte";
import LinkedRepos from "../agents/LinkedRepos.svelte";
import { providers } from "../agents/providers.svelte";
import SlashMenu from "../agents/SlashMenu.svelte";
import { accountStatus } from "../agents/setup/account-texts";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import type { How } from "../home/new-task.svelte";
import Popover from "../kit/Popover.svelte";
import type { AgentKind, AgentModel, Project, SessionId } from "../lib/protocol";
import { settings as settingsPane } from "../settings/panes.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { coordinatorBox } from "./dock.svelte";

let {
  project,
  id,
  onstarted,
  onescape,
}: {
  project: Project;
  /** The field's id, unique in the window. */
  id: string;
  onstarted?: (session: SessionId, title: string) => void;
  /** Escape in the field; the box keeps the draft. */
  onescape?: () => void;
} = $props();

const { transport, workspace } = useOvra();
const box = coordinatorBox(transport);
const composer = box.composer;
const agents = providers(transport);
const accounts = claudeAccounts(transport);

let field = $state<HTMLTextAreaElement>();
let slash = $state<SlashMenu>();
let context = $state<ContextInput>();
/** Which of the box's menus is open. */
let menu = $state<"more" | "repos" | null>(null);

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
const switches = $derived(ways.slice(1));
/** The line beside Options: where it runs, how, and who. */
const summary = $derived(
  [
    composer.repos.length > 0 ? `${project.name} and ${composer.repos.length} more` : `All of ${project.name}`,
    composer.how !== "coordinator" ? HOW.find((h) => h.id === composer.how)?.label.split(",")[0] : "",
    agents.name(composer.agent),
    composer.agent === "claude" && accounts.list.length > 1
      ? accounts.name(composer.account ?? accounts.projectAccount)
      : "",
  ]
    .filter(Boolean)
    .join(" · "),
);
const blocker = $derived(composer.blocker);

function openSettings(group: "agents" | "extras"): void {
  menu = null;
  settingsPane.pane = group;
  settingsWindow.show();
}

function pickAgent(agent: AgentKind): void {
  composer.agent = agent;
  if (!ways.some((h) => h.id === composer.how)) composer.how = ways[0]?.id ?? "solo";
}

function refresh(): void {
  slash?.refresh();
  context?.refresh();
}

async function start(): Promise<void> {
  const session = await composer.start();
  if (session !== null) onstarted?.(session, composer.started?.title ?? "");
  field?.focus();
}

function keydown(event: KeyboardEvent): void {
  if (slash?.keydown(event) || context?.keydown(event)) return;
  if (event.code === "Escape" && !event.defaultPrevented && onescape) {
    event.preventDefault();
    onescape();
    return;
  }
  const composing = event.isComposing || event.keyCode === 229;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey && !composing) {
    event.preventDefault();
    void start();
  }
}

/** Puts the focus in the field, at the end of a draft. */
export function focus(): void {
  field?.focus();
  field?.setSelectionRange(composer.text.length, composer.text.length);
}
</script>

<form
  class="box"
  onsubmit={(event) => {
    event.preventDefault();
    void start();
  }}
>
  <textarea
    {id}
    aria-label="Tell the Coordinator what to do"
    rows="3"
    placeholder="What should be done?"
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
    id="{id}-slash"
  />
  <ContextInput
    bind:this={context}
    {field}
    bind:value={composer.text}
    project={project.id}
    target={composer.target}
    id="{id}-context"
  />
  {#if blocker}
    <p class="note">
      <span>{blocker.text}</span>
      {#if blocker.action && "open" in blocker.action}
        {@const session = blocker.action.open}
        <button type="button" class="btn sm" onclick={() => workspace.openTask(session)}>{blocker.action.label}</button>
      {:else if blocker.action && "account" in blocker.action}
        {@const account = blocker.action.account}
        <button type="button" class="btn sm" onclick={() => void composer.useAccount(account)}
          >{blocker.action.label}</button
        >
      {:else if blocker.action}
        {@const group = blocker.action.settings}
        <button type="button" class="btn sm" onclick={() => openSettings(group)}>{blocker.action.label}</button>
      {/if}
    </p>
  {:else if composer.error}
    <p class="note" role="alert">{composer.error}</p>
  {/if}
  <div class="row">
    <span class="anchor">
      <button
        type="button"
        class="btn sm"
        aria-haspopup="dialog"
        aria-expanded={menu === "more"}
        onclick={() => (menu = menu === "more" ? null : "more")}>Options<Icon name="chevron" small /></button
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
              <p class="cap">For this task</p>
              {#if composer.offersPlan}
                <button
                  type="button"
                  class="item"
                  role="menuitemcheckbox"
                  aria-checked={composer.plan}
                  onclick={() => (composer.plan = !composer.plan)}
                  ><span class="grow">Show me a plan first</span><span class="sw" aria-hidden="true"></span></button
                >
              {/if}
              {#each switches as way (way.id)}
                <button
                  type="button"
                  class="item"
                  role="menuitemcheckbox"
                  aria-checked={composer.how === way.id}
                  title={way.tip}
                  onclick={() => (composer.how = composer.how === way.id ? (ways[0]?.id ?? "solo") : way.id)}
                  ><span class="grow">{way.label}</span><span class="sw" aria-hidden="true"></span></button
                >
              {/each}
              {#if composer.offersRepos && others > 0}
                <button type="button" class="item" onclick={() => (menu = "repos")}
                  ><span class="grow">Other repositories too</span><Icon name="chevron-right" small /></button
                >
              {/if}
              {#if composer.agent === "claude" && accounts.list.length > 1}
                <p class="cap">Claude account</p>
                {#each accounts.list as state (state.account.id)}
                  <button
                    type="button"
                    class="item"
                    role="menuitemradio"
                    aria-checked={(composer.account ?? accounts.projectAccount) === state.account.id}
                    onclick={() => (composer.account = state.account.id)}
                    >{state.account.name}{#if state.account.id === accounts.projectAccount}<span class="aside"
                        >default</span
                      >{/if}{#if !accountStatus(state).ok}<span class="aside"
                        >{state.setup.state.state === "signed_out" ? "signed out" : "not ready"}</span
                      >{/if}</button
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
              {#if composer.offInExtras.length > 0}
                <hr />
                <p class="cap">Turn on in Settings › Extras</p>
                {#each composer.offInExtras as name (name)}
                  <button type="button" class="item quiet" onclick={() => openSettings("extras")}
                    ><span class="grow">{name}</span><Icon name="chevron-right" small /></button
                  >
                {/each}
              {/if}
            </div>
          </Popover>
        </div>
      {:else if menu === "repos"}
        <div class="up">
          <Popover label="Repositories for this task" onclose={() => (menu = null)}>
            <LinkedRepos project={project.id} bind:picked={composer.repos} />
          </Popover>
        </div>
      {/if}
    </span>
    <span class="summary" title={summary}>{summary}</span>
    <button type="submit" class="btn primary" disabled={!composer.canStart}>Start</button>
  </div>
</form>

<style>
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    padding: var(--pad-panel);
    background: var(--s2);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
  }
  .box:focus-within {
    border-color: var(--accent);
  }
  textarea {
    display: block;
    width: 100%;
    min-height: calc(var(--sp-6) * 3);
    max-height: 40vh;
    padding: 0;
    color: var(--text);
    font: var(--t-body);
    background: transparent;
    border: 0;
    border-radius: 0;
    outline: 0;
    box-shadow: none;
    resize: none;
  }
  .note {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    margin: 0;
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
  .row .btn {
    flex: none;
    gap: var(--sp-1);
  }
  .summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .anchor {
    position: relative;
    flex: none;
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
    min-width: calc(var(--sp-16) * 4);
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
  .item[role="menuitemradio"][aria-checked="true"] {
    color: var(--accent);
    font-weight: 600;
  }
  .item.quiet,
  .aside {
    color: var(--text-2);
    font-weight: 400;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  hr {
    margin: var(--sp-2);
    border: 0;
    border-top: 1px solid var(--separator);
  }
  /* A switch, as in Settings: on is the accent with the knob at the end. */
  .sw {
    position: relative;
    flex: none;
    width: var(--sp-10);
    height: var(--sp-6);
    margin-left: var(--sp-3);
    background: var(--sel);
    border-radius: var(--r-pill);
    box-shadow: inset 0 0 0 1px var(--text-3);
  }
  .sw::after {
    content: "";
    position: absolute;
    top: var(--sp-1);
    left: var(--sp-1);
    width: var(--sp-4);
    height: var(--sp-4);
    background: var(--text-2);
    border-radius: var(--r-pill);
  }
  [aria-checked="true"] > .sw {
    background: var(--accent);
    box-shadow: none;
  }
  [aria-checked="true"] > .sw::after {
    background: var(--accent-ink);
    transform: translateX(var(--sp-4));
  }
  @media (forced-colors: active) {
    .box {
      border-color: CanvasText;
    }
    /* The accent border is flattened: an outline shows where the typing goes. */
    .box:has(textarea:focus-visible) {
      outline: 2px solid Highlight;
      outline-offset: 1px;
    }
  }
</style>
