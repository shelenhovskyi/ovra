<script lang="ts">
// The new-task box (track P): the Coordinator page's dock and the `Mod+N`
// box draw this same form over the window's one `CoordinatorBox`. `@` adds
// files and issues, `/` Claude's and the project's commands; Enter starts,
// Shift+Enter is a new line. A text that starts with a Claude command runs
// as one agent: the Coordinator would read it as words. Under the field,
// one chip per question about how the task runs (owner's pick, Menus B,
// 2026-12-02); a chip shows only when it is a choice. The way it runs names
// itself only when it is not the default, the Coordinator (whose page this is). Why a task cannot
// start is one line with one button, before the press. After Start the box is empty and keeps the focus.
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
import type { IconName } from "../shell/icons";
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
  /** After Start: the task's session, or "" when the message went to the Coordinator to answer. */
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
type Menu = "agent" | "how" | "account" | "model" | "tries" | "repos";
/** Which chip's menu is open. */
let menu = $state<Menu | null>(null);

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

/** How a task runs: one short name and one short line each (Settings B / Menus B, 2026-12-02). */
type Way = { id: How; label: string; line: string; icon: IconName };
const COORDINATOR: Way = { id: "coordinator", label: "Coordinator", line: "Splits it among agents", icon: "branch" };
const HOW: Way[] = [
  COORDINATOR,
  { id: "solo", label: "One agent", line: "Works in a separate copy", icon: "agent" },
  { id: "folder", label: "In my folder", line: "Changes your own files", icon: "folder" },
  { id: "research", label: "Research only", line: "Reads, changes nothing", icon: "search" },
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
      (h.id !== "coordinator" || composer.repos.length === 0) &&
      (composer.agent === "claude" ||
        h.id === "solo" ||
        (h.id === "folder" && agents.info(composer.agent)?.capabilities.enforced_policy === true)),
  ),
);
const way = $derived(HOW.find((h) => h.id === composer.runs) ?? COORDINATOR);
const account = $derived(composer.account ?? accounts.projectAccount);
const modelName = $derived(
  composer.model === null ? "Default model" : (MODELS.find((m) => m.id === composer.model)?.label ?? ""),
);
const blocker = $derived(composer.blocker);

/** Opens one chip's menu, or closes it when it is open. */
function toggle(which: Menu): void {
  menu = menu === which ? null : which;
}

/** An answer closes its menu: each menu asks one question. */
function pick(set: () => void): void {
  set();
  menu = null;
}

/** Why an account cannot start a task now, as a short line; null when it can. */
function accountLine(id: string): string | null {
  const state = accounts.list.find((a) => a.account.id === id);
  if (!state || accountStatus(state).ok) return id === accounts.projectAccount ? "Default for this project" : null;
  return accounts.signedOut(id) ? "Signed out" : "Not ready";
}

function openSettings(group: "agents" | "extras"): void {
  menu = null;
  settingsPane.pane = group;
  settingsWindow.show();
}

function pickAgent(agent: AgentKind): void {
  composer.agent = agent;
  if (!ways.some((h) => h.id === composer.how)) composer.how = ways[0]?.id ?? "solo";
  menu = null;
}

/** `/model opus` in a new task picks the model chip's choice: Ovra starts Claude with it. */
function pickCommand(command: string, arg: string): boolean {
  if (command !== "model") return false;
  composer.chooseModel(MODELS.find((m) => m.id === arg)?.id ?? null);
  return true;
}

function refresh(): void {
  slash?.refresh();
  context?.refresh();
}

async function start(): Promise<void> {
  const title = composer.text.trim().split("\n")[0] ?? "";
  // "" when the Coordinator was told: it answers or starts a task itself.
  const session = await composer.start();
  if (session !== null) onstarted?.(session, composer.started?.title ?? title);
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
    place="new"
    bind:names={composer.commands}
    onpick={pickCommand}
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
    <div class="chips" role="group" aria-label="How this task runs">
      {#if agents.startable.length > 1}
        <span class="anchor">
          <button
            type="button"
            class="chip"
            aria-haspopup="dialog"
            aria-expanded={menu === "agent"}
            aria-label="Agent: {agents.name(composer.agent)}"
            onclick={() => toggle("agent")}>{agents.name(composer.agent)}<Icon name="chevron" small /></button
          >
          {#if menu === "agent"}
            <div class="up">
              <Popover label="Agent" onclose={() => (menu = null)}>
                <div class="menu">
                  <p class="cap">Agent</p>
                  {#each agents.startable as agent (agent)}
                    <button
                      type="button"
                      class="item"
                      role="menuitemradio"
                      aria-checked={composer.agent === agent}
                      onclick={() => pickAgent(agent)}
                      ><span class="grow">{agents.name(agent)}</span><span class="tick"
                        >{#if composer.agent === agent}<Icon name="check" small />{/if}</span
                      ></button
                    >
                  {/each}
                </div>
              </Popover>
            </div>
          {/if}
        </span>
      {/if}
      {#if ways.length > 1}
        <span class="anchor">
          <button
            type="button"
            class="chip"
            aria-haspopup="dialog"
            aria-expanded={menu === "how"}
            aria-label="How it runs: {way.label}"
            title={way.id === "coordinator" ? "How it runs: Coordinator" : undefined}
            onclick={() => toggle("how")}
            ><Icon name={way.icon} small />{#if way.id !== "coordinator"}{way.label}{/if}<Icon name="chevron" small /></button
          >
          {#if menu === "how"}
            <div class="up">
              <Popover label="How should it run?" onclose={() => (menu = null)}>
                <div class="menu">
                  {#each ways as option (option.id)}
                    <button
                      type="button"
                      class="item two"
                      role="menuitemradio"
                      aria-checked={composer.runs === option.id}
                      onclick={() => pick(() => (composer.how = option.id))}
                      ><span class="tile"><Icon name={option.icon} small /></span><span class="grow"
                        >{option.label}<span class="line">{option.line}</span></span
                      ><span class="tick">{#if composer.runs === option.id}<Icon name="check" small />{/if}</span></button
                    >
                  {/each}
                </div>
              </Popover>
            </div>
          {/if}
        </span>
      {/if}
      {#if composer.agent === "claude" && accounts.list.length > 1}
        <span class="anchor">
          <button
            type="button"
            class="chip"
            aria-haspopup="dialog"
            aria-expanded={menu === "account"}
            aria-label="Claude account: {accounts.name(account)}"
            onclick={() => toggle("account")}
            ><Icon name="person" small />{accounts.name(account)}<Icon name="chevron" small /></button
          >
          {#if menu === "account"}
            <div class="up">
              <Popover label="Claude account" onclose={() => (menu = null)}>
                <div class="menu">
                  <p class="cap">Claude account</p>
                  {#each accounts.list as state (state.account.id)}
                    {@const line = accountLine(state.account.id)}
                    <button
                      type="button"
                      class="item"
                      class:two={line !== null}
                      class:off={!accountStatus(state).ok}
                      role="menuitemradio"
                      aria-checked={account === state.account.id}
                      onclick={() => pick(() => (composer.account = state.account.id))}
                      ><span class="grow"
                        >{state.account.name}{#if line}<span class="line">{line}</span>{/if}</span
                      ><span class="tick">{#if account === state.account.id}<Icon name="check" small />{/if}</span></button
                    >
                  {/each}
                </div>
              </Popover>
            </div>
          {/if}
        </span>
      {/if}
      {#if composer.offersModel}
        <span class="anchor">
          <button
            type="button"
            class="chip"
            aria-haspopup="dialog"
            aria-expanded={menu === "model"}
            aria-label="Model: {modelName}"
            onclick={() => toggle("model")}>{modelName}<Icon name="chevron" small /></button
          >
          {#if menu === "model"}
            <div class="up">
              <Popover label="Model" onclose={() => (menu = null)}>
                <div class="menu">
                  <p class="cap">Model</p>
                  {#each MODELS as model (model.label)}
                    <button
                      type="button"
                      class="item"
                      role="menuitemradio"
                      aria-checked={composer.model === model.id}
                      onclick={() => pick(() => (composer.model = model.id))}
                      ><span class="grow">{model.label}</span><span class="tick"
                        >{#if composer.model === model.id}<Icon name="check" small />{/if}</span
                      ></button
                    >
                  {/each}
                </div>
              </Popover>
            </div>
          {/if}
        </span>
      {/if}
      {#if composer.offersAttempts}
        <span class="anchor">
          <button
            type="button"
            class="chip"
            aria-haspopup="dialog"
            aria-expanded={menu === "tries"}
            aria-label="Attempts: {composer.tries}"
            onclick={() => toggle("tries")}
            >{composer.tries === 1 ? "1 attempt" : `${composer.tries} attempts`}<Icon name="chevron" small /></button
          >
          {#if menu === "tries"}
            <div class="up">
              <Popover label="Attempts" onclose={() => (menu = null)}>
                <div class="menu">
                  <p class="cap">Attempts, each in its own copy</p>
                  {#each [1, 2, 3] as tries (tries)}
                    <button
                      type="button"
                      class="item"
                      role="menuitemradio"
                      aria-checked={composer.tries === tries}
                      onclick={() => pick(() => (composer.tries = tries))}
                      ><span class="grow">{tries === 1 ? "1 attempt" : `${tries} attempts`}</span><span class="tick"
                        >{#if composer.tries === tries}<Icon name="check" small />{/if}</span
                      ></button
                    >
                  {/each}
                </div>
              </Popover>
            </div>
          {/if}
        </span>
      {/if}
      {#if composer.offersRepos && others > 0}
        <span class="anchor">
          <button
            type="button"
            class="chip"
            class:on={composer.repos.length > 0}
            aria-haspopup="dialog"
            aria-expanded={menu === "repos"}
            onclick={() => toggle("repos")}
            >{composer.repos.length > 0 ? `${project.name} and ${composer.repos.length} more` : "Other repositories"}<Icon
              name="chevron"
              small
            /></button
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
      {#if composer.offersPlan}
        <button
          type="button"
          class="chip"
          class:on={composer.plan}
          aria-pressed={composer.plan}
          onclick={() => (composer.plan = !composer.plan)}>Plan first</button
        >
      {/if}
    </div>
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
    /* Whole lines: a height between lines shows a line cut in half at the edge. */
    min-height: 3lh;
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
    field-sizing: content;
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
    align-items: flex-end;
    gap: var(--btn-gap);
  }
  .row > .btn {
    flex: none;
  }
  /* The task's settings, one chip per question (Menus B): the chips are the summary. */
  .chips {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    gap: var(--sp-1) var(--sp-2);
    min-width: 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    height: var(--ctl-sm);
    padding: 0 var(--sp-2) 0 var(--sp-3);
    color: var(--text);
    font: var(--t-caption);
    white-space: nowrap;
    background: var(--btn);
    border: 0;
    border-radius: var(--r-pill);
  }
  .chip:hover {
    background: var(--btn-h);
  }
  .chip[aria-pressed] {
    padding-right: var(--sp-3);
  }
  .chip.on {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .chip[aria-expanded="true"] {
    box-shadow: inset 0 0 0 1px var(--accent);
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
    min-width: calc(var(--sp-16) * 3);
  }
  .cap {
    margin: var(--sp-1) var(--sp-3) var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 600;
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: var(--ctl);
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
  }
  .item:hover {
    background: var(--sel-focus);
  }
  .item.off {
    color: var(--text-2);
  }
  .line {
    display: block;
    color: var(--text-2);
    font: var(--t-caption);
    font-weight: 400;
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
  [aria-checked="true"] > .tile {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .tick {
    display: grid;
    flex: none;
    width: var(--icon-sm);
    color: var(--accent);
  }
  .grow {
    flex: 1;
    min-width: 0;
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
    .chip {
      border: 1px solid ButtonText;
    }
    .chip.on {
      color: HighlightText;
      background: Highlight;
      border-color: Highlight;
    }
    .chip[aria-expanded="true"] {
      outline: 1px solid Highlight;
    }
  }
</style>
