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
import { accountStatus } from "../agents/setup/account-texts";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import Popover from "../kit/Popover.svelte";
import type { AgentKind, AgentModel, ProjectId } from "../lib/protocol";
import { settings as settingsPane } from "../settings/panes.svelte";
import { settingsWindow } from "../settings/window.svelte";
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
/** The ways other than the first one that fits, each a switch: on is that way, off the first again. */
const switches = $derived(ways.slice(1));
/** What More says beside its name when something other than the default is chosen. */
const chosen = $derived(
  [
    composer.how !== "coordinator" ? HOW.find((h) => h.id === composer.how)?.label.split(",")[0] : "",
    composer.agent !== "claude" ? agents.name(composer.agent) : "",
    // With several accounts, which one runs it is always in sight.
    composer.agent === "claude" && accounts.list.length > 1
      ? accounts.name(composer.account ?? accounts.projectAccount)
      : "",
  ]
    .filter(Boolean)
    .join(" · "),
);

/** Opens Settings on the page that fixes it. */
function openSettings(group: "agents" | "extras"): void {
  settingsPane.pane = group;
  settingsWindow.show();
}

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
      <Icon name="network" />
      <span class="hint" class:draft={composer.text !== ""}>{composer.text || "Tell the Coordinator what to do"}</span>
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
        rows="4"
        placeholder="Tell the Coordinator what to do"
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
          {:else if blocker.action && "account" in blocker.action}
            {@const id = blocker.action.account}
            <button type="button" class="btn sm" onclick={() => void composer.useAccount(id)}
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
        {#if composer.offersRepos && others > 0}
          <span class="anchor">
            <button
              type="button"
              class="btn quiet sm"
              aria-haspopup="dialog"
              aria-expanded={menu === "repos"}
              title="Other repositories this task changes too"
              onclick={() => (menu = menu === "repos" ? null : "repos")}
              ><Icon name="folder" small /><span class="ell"
                >{project.name}{composer.repos.length > 0 ? ` and ${composer.repos.length} more` : ""}</span
              ><Icon name="chevron" small /></button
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
            ><Icon name="sliders" small /><span class="ell">More{chosen ? ` · ${chosen}` : ""}</span></button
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
                  {#if composer.agent === "claude" && accounts.list.length > 1}
                    <p class="cap">Claude account</p>
                    {#each accounts.list as state (state.account.id)}
                      {@const ok = accountStatus(state).ok}
                      <button
                        type="button"
                        class="item"
                        role="menuitemradio"
                        aria-checked={(composer.account ?? accounts.projectAccount) === state.account.id}
                        onclick={() => (composer.account = state.account.id)}
                        >{state.account.name}{#if state.account.id === accounts.projectAccount}<span class="aside"
                            >default</span
                          >{/if}{#if !ok}<span class="aside"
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
                      <button
                        type="button"
                        class="item quiet"
                        onclick={() => {
                          menu = null;
                          workspace.place.settings = "extras";
                        }}><span class="grow">{name}</span><Icon name="chevron-right" small /></button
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
  /* Concept B's Coordinator bar: a capsule closed, a 24 px island open, the
     whole bar ringed in the accent while it holds the focus. */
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
  .composer.open {
    padding: var(--pad-panel);
    border-radius: var(--r-lg);
  }
  .composer:focus-within {
    box-shadow: 0 0 0 2px var(--accent), var(--card-shadow);
  }
  .closed {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    height: var(--ctl-lg);
    padding: 0 var(--sp-3) 0 var(--sp-2);
    color: var(--text-2);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-pill);
    cursor: text;
  }
  .closed:focus-visible {
    outline: 0;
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
    gap: var(--sp-3);
  }
  /* Four lines of 15 px text on the bar itself: no field inside the field. */
  textarea {
    display: block;
    width: 100%;
    height: calc(var(--sp-6) * 4 - var(--sp-2));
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
    padding: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .note span {
    flex: 1;
    min-width: 0;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--btn-gap);
  }
  /* The options are quiet words with an icon; the first one's icon lines up
     with the text above. */
  .row .anchor .btn {
    gap: var(--sp-2);
    min-width: 0;
    max-width: 100%;
    padding: 0 var(--sp-2);
  }
  .row > .anchor:first-child {
    margin-left: calc(-1 * var(--sp-2));
    min-width: 0;
  }
  .ell {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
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
  .aside {
    color: var(--text-2);
    font-weight: 400;
  }
  .item:hover {
    background: var(--s3);
  }
  .item[role="menuitemradio"][aria-checked="true"] {
    color: var(--accent);
    font-weight: 600;
  }
  .item.quiet {
    color: var(--text-2);
  }
  .item.quiet :global(.icon) {
    margin-left: auto;
  }
  .item .grow {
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
    transition: background var(--dur-1) var(--ease-out);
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
    transition: transform var(--dur-1) var(--ease-out);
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
    .composer {
      border: 1px solid CanvasText;
    }
  }
</style>
