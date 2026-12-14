<script lang="ts">
// The new-task box (track P): the Coordinator page's dock and the `Mod+N`
// box draw this same form over the window's one `CoordinatorBox`. `@` adds
// files and issues, `/` Claude's and the project's commands; Enter starts,
// Shift+Enter is a new line. A text that starts with a Claude command runs
// as one agent: the Coordinator would read it as words. Under the field,
// one chip per question about how the task runs (owner's pick, Menus B,
// 2026-12-02); a chip shows only when it is a choice. The way it runs names
// itself only when it is not the default, the Coordinator (whose page this is). Model, effort, account
// and plan use sit in one run settings button by Start (owner's pick, 2026-12-04). Why a task cannot
// start is one line with one button, before the press. After Start the box is empty and keeps the focus.
// `!` first makes the text a command for the project's folder (docs/specs/person-commands.md): the
// box turns into a terminal line, and the output waits in the conversation for the next message.
import CaptureButton from "../agents/CaptureButton.svelte";
import ContextInput from "../agents/ContextInput.svelte";
import { dictation } from "../agents/dictation.svelte";
import LinkedRepos from "../agents/LinkedRepos.svelte";
import MicButton from "../agents/MicButton.svelte";
import { providers } from "../agents/providers.svelte";
import QuoteChip from "../agents/QuoteChip.svelte";
import SeesToggle from "../agents/SeesToggle.svelte";
import SlashMenu from "../agents/SlashMenu.svelte";
import { claudeSignIn, projectTerminal } from "../agents/setup/sign-in.svelte";
import type { How } from "../home/new-task.svelte";
import { announce } from "../kit/announce.svelte";
import Popover from "../kit/Popover.svelte";
import RunSettings from "../levels/RunSettings.svelte";
import { MODELS } from "../levels/rule";
import type { AgentKind, Project, SessionId } from "../lib/protocol";
import { later } from "../list/later.svelte";
import { ProjectPolicy } from "../policy/policy.svelte";
import { settings as settingsPane } from "../settings/panes.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { IconName } from "../shell/icons";
import { CommandHistory } from "../task/command-history";
import { commandOf, fieldText, taskCommands } from "../task/commands.svelte";
import { errorText } from "../task/open-task.svelte";
import { coordinatorBox } from "./dock.svelte";
import { coordinatorThread, yourLines } from "./thread.svelte";

let {
  project,
  id,
  onstarted,
  onran,
  onescape,
  answering = false,
  onstop,
}: {
  project: Project;
  /** The field's id, unique in the window. */
  id: string;
  /** After Start: the task's session, or "" when the message went to the Coordinator to answer. */
  onstarted?: (session: SessionId, title: string) => void;
  /** After a `!` command started: its output shows in the Coordinator's conversation. */
  onran?: () => void;
  /** Escape in the field; the box keeps the draft. */
  onescape?: () => void;
  /** The Coordinator answers now: with nothing typed, the send button is Stop. */
  answering?: boolean;
  onstop?: () => void;
} = $props();

const { transport, workspace } = useOvra();
const box = coordinatorBox(transport);
const dictate = dictation(transport);
const composer = box.composer;
const agents = providers(transport);
const threads = coordinatorThread(transport);
/** The person's earlier lines to this Coordinator, which Up in the empty box brings back. */
const sent = $derived(yourLines(threads.entries(project.id)));

let field = $state<HTMLTextAreaElement>();
let slash = $state<SlashMenu>();
let context = $state<ContextInput>();
type Menu = "agent" | "how" | "tries" | "repos";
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

/** Whether the chosen agent works in the folder: held by Ovra's rules, or only once the project allows it. */
const canFolder = $derived.by(() => {
  const can = agents.info(composer.agent)?.capabilities;
  return { enforced: can?.enforced_policy === true, whenAllowed: can?.folder_when_allowed === true };
});
/** The project's switch for agents Ovra's rules do not hold (`AgentsInFolder`), read only when it matters. */
const policy = new ProjectPolicy(transport);
$effect(() => () => policy.dispose());
const folderSwitch = $derived(
  composer.agent !== "claude" && composer.runs === "folder" && !canFolder.enforced && canFolder.whenAllowed,
);
$effect(() => {
  if (folderSwitch && policy.project !== project.id) void policy.show(project.id);
});
/** The project's rules for the switch, as the core reads them: a deny wins over an auto rule. */
const folderRule = $derived.by(() => {
  const rules = policy.project === project.id ? policy.rules : null;
  if (rules === null) return null;
  const has = (action: string) => rules.some((r) => r.tool === "AgentsInFolder" && r.action === action);
  return has("deny") ? "denied" : has("auto") ? "allowed" : "off";
});
/** The folder waits for the person's yes: the agent there follows only its own asking. */
const folderAsk = $derived(folderSwitch && folderRule === "off");
/** The project's own policy refuses it: nothing to press here. */
const folderDenied = $derived(folderSwitch && folderRule === "denied");
let folderError = $state<string | null>(null);

async function allowFolder(): Promise<void> {
  const rules = policy.rules ?? [];
  folderError = null;
  try {
    await policy.save([...rules, { tool: "AgentsInFolder", action: "auto" }], rules);
  } catch (err) {
    folderError = errorText(err);
  }
}

/** The ways the chosen agent can run: only Claude coordinates and researches. */
const ways = $derived(
  HOW.filter(
    (h) =>
      (h.id !== "coordinator" || composer.repos.length === 0) &&
      (composer.agent === "claude" ||
        h.id === "solo" ||
        (h.id === "folder" && (canFolder.enforced || canFolder.whenAllowed))),
  ),
);
const way = $derived(HOW.find((h) => h.id === composer.runs) ?? COORDINATOR);
const blocker = $derived(composer.blocker);
// Signed out: one press signs in; the note goes once the account is ready.
const signIn = claudeSignIn(transport);

/** Opens one chip's menu, or closes it when it is open. */
function toggle(which: Menu): void {
  menu = menu === which ? null : which;
}

/** An answer closes its menu: each menu asks one question. */
function pick(set: () => void): void {
  set();
  menu = null;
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

/** `/model opus` in a new task picks the run settings' model for this task: Ovra starts Claude with it. */
function pickCommand(command: string, arg: string): boolean {
  if (command !== "model") return false;
  composer.chooseModel(MODELS.find((m) => m === arg) ?? null);
  return true;
}

function refresh(): void {
  slash?.refresh();
  context?.refresh();
}

const commands = taskCommands(transport);
/** The text is a command for the project's folder: no `/` or `@` menus and no task chips. */
const command = $derived(commandOf(composer.text));
/**
 * A command shows without its `!`: the field takes it as the switch into
 * command mode, as in Claude's box. Read from the text itself, so the field
 * follows every change of it.
 */
const shown = (): string => fieldText(composer.text);
function typed(value: string): void {
  composer.text = command !== null ? `!${value}` : value;
}
const at = $derived({ project: project.id });
const commandRuns = $derived(commands.running(at));
const history = new CommandHistory(() => commands.history({ project: project.id }));
let commandError = $state<string | null>(null);
$effect(() => void commands.load(at).catch(() => {}));

async function runCommand(): Promise<void> {
  if (!command || commandRuns) return;
  commandError = null;
  try {
    await commands.run(at, command);
    composer.text = "";
    history.reset();
    onran?.();
  } catch (err) {
    commandError = errorText(err);
  }
  field?.focus();
}

async function start(): Promise<void> {
  if (command !== null) return runCommand();
  if (folderAsk || folderDenied) return;
  const title = composer.text.trim().split("\n")[0] ?? "";
  // "" when the Coordinator was told: it answers or starts a task itself.
  const session = await composer.start();
  if (session !== null) onstarted?.(session, composer.started?.title ?? title);
  field?.focus();
}

/** Keeps what is typed for later instead of starting it (docs/specs/later.md): the first line is the title. */
async function keepForLater(): Promise<void> {
  const text = composer.text.trim();
  if (!text || command !== null) return;
  try {
    await later(transport).keep(project.id, text);
    composer.text = "";
    announce("Kept for later");
  } catch (err) {
    announce(errorText(err));
  }
  field?.focus();
}

function keydown(event: KeyboardEvent): void {
  // Backspace in an empty command leaves command mode, as it came: by its `!`.
  if (command !== null && event.code === "Backspace" && field?.value === "") {
    event.preventDefault();
    composer.text = "";
    return;
  }
  if (command !== null) {
    const back = history.key(event, composer.text);
    if (back !== null) {
      event.preventDefault();
      composer.text = back;
      return;
    }
  } else if (slash?.keydown(event) || context?.keydown(event)) return;
  if (event.code === "Escape" && !event.defaultPrevented && onescape) {
    event.preventDefault();
    onescape();
    return;
  }
  const composing = event.isComposing || event.keyCode === 229;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && event.altKey && !event.shiftKey && !composing) {
    event.preventDefault();
    void keepForLater();
    return;
  }
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey && !composing) {
    event.preventDefault();
    void start();
  }
}

/** Puts the focus in the field, at the end of a draft. */
export function focus(): void {
  field?.focus();
  field?.setSelectionRange(shown().length, shown().length);
}
</script>

<div class="new-box">
<form
  class="msg-field bare"
  class:command={command !== null}
  onsubmit={(event) => {
    event.preventDefault();
    void start();
  }}
>
  {#if command === null && composer.quote}<span class="above"><QuoteChip quote={composer.quote} oncancel={() => (composer.quote = null)} /></span>{/if}
  {#if command !== null}
    <p class="msg-command" data-testid="command-chip"><Icon name="terminal" small /><b>Command</b> <span>Runs in the project's folder; what it prints shows here</span></p>
  {:else}
    <button
      type="button"
      class="btn quiet icon msg-plus"
      aria-label="Add context"
      title="Add a file or an issue (@)"
      onclick={() => context?.start()}><Icon name="plus" /></button
    >
    <CaptureButton capture={async () => context?.capture()} />
  {/if}
  <textarea
    {id}
    class="msg-text"
    aria-label={command !== null ? "Command to run in the project's folder" : "Tell the Coordinator what to do"}
    placeholder={command !== null ? "" : "Type / for commands or ! for the shell"}
    spellcheck={command === null}
    autocorrect="off"
    bind:this={field}
    bind:value={shown, typed}
    oninput={refresh}
    onclick={refresh}
    onkeydown={keydown}
  ></textarea>
  {#if command === null}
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
    {sent}
    id="{id}-context"
    wide
  />
  <MicButton bind:value={composer.text} {field} key="coordinator-{id}" />
  {/if}
  {#if command !== null}
    <button type="submit" class="btn primary icon msg-send run" aria-label="Run" disabled={!command || commandRuns} title="Run (Enter)"
      ><Icon name="play" /></button
    >
  {:else if answering && onstop && !composer.canStart}
    <button
      type="button"
      class="btn primary icon msg-send"
      aria-label="Stop"
      title="Stops this answer; you can write again"
      data-testid="coordinator-stop"
      onclick={onstop}><Icon name="stop" /></button
    >
  {:else}
    {#if composer.text.trim() !== ""}<button
        type="button"
        class="btn quiet icon msg-send msg-later"
        aria-label="Later"
        title="Keep for later (Alt+Enter)"
        onclick={() => void keepForLater()}><Icon name="clock" /></button
      >{/if}
    <button
      type="submit"
      class="btn primary icon msg-send"
      aria-label="Start"
      title="Start (Enter)"
      disabled={!composer.canStart || folderAsk || folderDenied}><Icon name="send" /></button
    >
  {/if}
</form>
  {#if command !== null}
    {#if commandError ?? commandRuns}
      <p class="note" data-testid="command-hint" class:alert={commandError !== null} role={commandError ? "alert" : undefined}>
        {commandError ?? "Another command runs here: stop it or wait for it."}
      </p>
    {/if}
  {:else if folderDenied}
    <p class="note">The project's policy keeps {agents.name(composer.agent)} out of your folder.</p>
  {:else if folderAsk}
    <p class="note" role={folderError ? "alert" : undefined}>
      <span
        >{folderError ??
          `In your folder ${agents.name(composer.agent)} follows only its own asking, not Ovra's rules.`}</span
      >
      <button type="button" class="btn sm" onclick={() => void allowFolder()}>Allow in this project</button>
    </p>
  {:else if blocker}
    <p class="note">
      <span>{blocker.text}</span>
      <!-- The quiet way round first, so the way on stands at the end, where Start stands. -->
      {#if blocker.instead}
        {@const account = blocker.instead.account}
        <button
          type="button"
          class="btn quiet sm"
          title="Start with this account instead, here and in other projects"
          onclick={() => void composer.useAccount(account)}>{blocker.instead.label}</button
        >
      {/if}
      {#if blocker.action && "open" in blocker.action}
        {@const session = blocker.action.open}
        <button type="button" class="btn sm" onclick={() => workspace.openTask(session)}>{blocker.action.label}</button>
      {:else if blocker.action && "signIn" in blocker.action}
        {@const account = blocker.action.signIn}
        <button
          type="button"
          class="btn sm"
          aria-disabled={signIn.account !== null}
          title={signIn.command(account) ?? undefined}
          onclick={() => signIn.start(account, projectTerminal(workspace) ?? (() => {}))}
          >{signIn.waiting(account) ? "Waiting for sign-in…" : blocker.action.label}</button
        >
      {:else if blocker.action}
        {@const group = blocker.action.settings}
        <button type="button" class="btn sm" onclick={() => openSettings(group)}>{blocker.action.label}</button>
      {/if}
    </p>
  {:else if composer.error}
    <p class="note" role="alert">{composer.error}</p>
  {:else if dictate.problem}
    <p class="note" role="alert">{dictate.problem}</p>
  {/if}
  <div class="msg-under">
    {#if command === null}
    <div class="chips" role="group" aria-label="How this task runs">
      {#if agents.startable.length > 1}
        <span class="anchor">
          <button
            type="button"
            class="btn quiet sm msg-word chip"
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
            class="btn quiet sm msg-word chip"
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
      {#if composer.offersAttempts}
        <span class="anchor">
          <button
            type="button"
            class="btn quiet sm msg-word chip"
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
            class="btn quiet sm msg-word chip"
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
          class="btn quiet sm msg-word chip"
          class:on={composer.plan}
          aria-pressed={composer.plan}
          onclick={() => (composer.plan = !composer.plan)}>Plan first</button
        >
      {/if}
    </div>
    <SeesToggle />
    {#if composer.agent === "claude"}<RunSettings {composer} />{/if}
    {/if}
  </div>
</div>

<style>
  /* Later stands right before Start, both at the field's right end. */
  :is(.btn, #kit).msg-later + :is(.btn, #kit).msg-send {
    margin-inline-start: 0;
  }
  .note.alert {
    color: var(--danger);
  }
  .grow {
    flex: 1;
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
  .new-box {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .above {
    flex-basis: 100%;
    padding: var(--sp-1) var(--sp-1) 0;
  }
  .note {
    padding-inline: var(--sp-2);
  }
  /* The task's settings, one quiet word per question under the field: the words are the summary. */
  .chips {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--sp-1) var(--sp-2);
    min-width: 0;
  }
  .anchor {
    position: relative;
    flex: none;
  }
  .up {
    position: absolute;
    right: 0;
    bottom: calc(100% + var(--sp-2));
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
</style>
