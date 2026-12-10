<script lang="ts">
// The task sheet's composer (docs/specs/redesign-board.md, T2): what waits to
// be sent after this step, side questions and their answers, and one field
// with one round Send button. `@` adds context, `/` offers templates,
// Claude's commands (they go to Claude as typed) and `/btw`; `!` first makes
// the reply a command for the task's sandbox (docs/specs/person-commands.md).
// Enter sends, Shift+Enter is a new line. What a press does comes
// from the open-task model.

import AccessChip from "../access/AccessChip.svelte";
import { asides as sideQuestions } from "../agents/asides.svelte";
import CaptureButton from "../agents/CaptureButton.svelte";
import ContextInput from "../agents/ContextInput.svelte";
import type { Suggestion } from "../agents/context.svelte";
import { dictation } from "../agents/dictation.svelte";
import MicButton from "../agents/MicButton.svelte";
import { personMessages } from "../agents/message-history";
import { latestPassport } from "../agents/passport";
import QueuedMessages from "../agents/QueuedMessages.svelte";
import QuoteChip from "../agents/QuoteChip.svelte";
import SeesToggle from "../agents/SeesToggle.svelte";
import SideAnswers from "../agents/SideAnswers.svelte";
import SlashMenu from "../agents/SlashMenu.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { browserPicks, pickLabel } from "../browser/picks.svelte";
import LevelChip from "../levels/LevelChip.svelte";
import type { SessionInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { CommandHistory } from "./command-history";
import { fieldText, taskCommands } from "./commands.svelte";
import type { OpenTask } from "./open-task.svelte";

let {
  task,
  session,
  agent,
  onlink,
}: { task: OpenTask; session: SessionInfo; agent: string; onlink?: (href: string) => void } = $props();

const { transport } = useOvra();
const asides = sideQuestions(transport);
const picks = browserPicks(transport);
const browsers = sessionBrowsers(transport);
const dictate = dictation(transport);

let field = $state<HTMLTextAreaElement>();
let slash = $state<SlashMenu>();
let context = $state<ContextInput>();

// A browser panel's "Ask the agent" lands in the field, after what is there.
$effect(() => {
  if (!picks.asks.has(session.id)) return;
  const text = picks.takeAsk(session.id);
  if (!text) return;
  const draft = task.reply.trimEnd();
  task.reply = draft ? `${draft}\n\n${text}` : text;
  field?.focus();
});

/** Elements picked in the session's browser, sent with the next message. */
const chips = $derived(picks.of(session.id));
/** The session's browser pages, offered as screenshots in the `@` menu. */
const pages = $derived(
  browsers.of(session.id).map(
    (page): Suggestion => ({
      what: { kind: "page", page: page.id },
      label: "Screenshot",
      detail: page.title || page.url,
    }),
  ),
);
const passport = $derived(latestPassport(task.messages ?? [])?.passport);
/** The commands the session's Claude said it knows when it last started. */
const known = $derived(passport?.commands ?? []);
/** The model it said it started with, named under the field as it runs. */
const running = $derived(passport?.model);
/** Says `/` and `!` as Claude's own box does (owner, 2026-12-08); the agent's name is the field's label. */
const placeholder = $derived(task.canCommand ? "Type / for commands or ! for the shell" : "Type / for commands");
/** The reply runs as a command: no `/` or `@` menus, which would get in the way of shell text. */
const command = $derived(task.command !== null);
/**
 * What the field shows: a command without its `!`, which the field takes as
 * the switch into command mode (the "shell" pill says it), as in Claude's box.
 * Read from the reply itself, so the field follows every change of it.
 */
const shown = (): string => (task.canCommand ? fieldText(task.reply) : task.reply);
function typed(value: string): void {
  task.reply = command ? `!${value}` : value;
}
/** Up and Down in a one-line command go through the commands run in this task. */
const history = new CommandHistory(() => taskCommands(transport).history({ session: session.id }));

/** Puts focus in the field, as after "Edit" of a queued message. */
export function focus(): void {
  field?.focus();
}

function refresh(): void {
  slash?.refresh();
  context?.refresh();
}

/** Enter sends; Shift+Enter is a new line, and Enter that ends an IME composition is not a send. */
function onkeydown(event: KeyboardEvent): void {
  // Backspace in an empty command leaves command mode, as it came: by its `!`.
  if (command && event.code === "Backspace" && field?.value === "") {
    event.preventDefault();
    task.reply = "";
    return;
  }
  if (command) {
    const back = history.key(event, task.reply);
    if (back !== null) {
      event.preventDefault();
      task.reply = back;
      return;
    }
  } else if (slash?.keydown(event) || context?.keydown(event)) return;
  const composing = event.isComposing || event.keyCode === 229;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey && !composing) {
    event.preventDefault();
    if (task.canSend) {
      history.reset();
      void task.send();
    }
  }
}
</script>

<div class="composer" data-testid="task-composer">
  <QueuedMessages
    queue={session.queue ?? []}
    working={task.busyAgent}
    disabled={task.busy}
    onedit={(m) => void task.editQueued(m)}
    onremove={(m) => void task.removeQueued(m)}
    onsendnow={() => void task.interrupt(session.id)}
  />
  <SideAnswers {asides} session={session.id} {onlink} />
  <form
    class="msg-field bare"
    class:command
    onsubmit={(event) => {
      event.preventDefault();
      void task.send();
    }}
  >
    <label for="task-message" class="visually-hidden">{command ? "Command to run in the task's folder" : `Message to ${agent}`}</label>
    {#if task.quote && !command}<span class="above"><QuoteChip quote={task.quote} oncancel={() => (task.quote = null)} /></span>{/if}
    {#if chips.length > 0}
      <ul class="above chips" aria-label="Picked elements, sent with the message">
        {#each chips as { pick } (pick.pick_id)}
          <li class="chip" title={pick.note || pick.selector}>
            <span>{pickLabel(pick)}</span>
            <button type="button" class="btn quiet sm" aria-label={`Remove ${pickLabel(pick)}`} onclick={() => picks.remove(session.id, pick.pick_id)}
              ><Icon name="close" small /></button
            >
          </li>
        {/each}
      </ul>
    {/if}
    {#if command}
      <p class="msg-command" data-testid="command-chip"><Icon name="terminal" small /><b>Command</b> <span>Runs in this task's folder; what it prints shows here</span></p>
    {:else}
      <button
        type="button"
        class="btn quiet icon msg-plus"
        aria-label="Add context"
        title="Add a file, selection, problem or terminal output (@)"
        onclick={() => context?.start()}><Icon name="plus" /></button
      >
      <CaptureButton capture={async () => context?.capture()} />
    {/if}
    <textarea
      id="task-message"
      class="msg-text"
      rows="1"
      placeholder={command ? "" : placeholder}
      spellcheck={!command}
      autocorrect="off"
      bind:this={field}
      bind:value={shown, typed}
      oninput={refresh}
      onclick={refresh}
      {onkeydown}
    ></textarea>
    {#if !command}
    <SlashMenu
      bind:this={slash}
      {field}
      bind:value={task.reply}
      project={session.project}
      commands={session.agent === "claude"}
      place="reply"
      {known}
      aside={task.canAside}
      id="task-message-slash"
    />
    <ContextInput
      bind:this={context}
      {field}
      bind:value={task.reply}
      project={session.project}
      target={session.id}
      extra={pages}
      sent={personMessages(task.messages ?? [])}
      id="task-message-context"
      wide
    />
    <MicButton bind:value={task.reply} {field} key="task-{session.id}" />
    {/if}
    <button
      type="submit"
      class="btn primary icon msg-send"
      class:run={command}
      aria-label={task.sendLabel}
      title={task.sendTitle ?? task.sendLabel}
      disabled={!task.canSend}><Icon name={command ? "play" : "send"} /></button
    >
  </form>
  <div class="msg-under">
    {#if command && task.commandRuns}
      <p class="msg-note" data-testid="command-hint">Another command of this task runs: stop it or wait for it.</p>
    {:else if dictate.problem && !command}
      <p class="msg-note" role="alert">{dictate.problem}</p>
    {:else if task.queueLine && !command}
      <p class="msg-note">{task.queueLine}</p>
    {/if}
    {#if !command}<SeesToggle session={session.id} />{/if}
    <LevelChip {session} up running={running} />
    <AccessChip {session} look="word" />
  </div>
  {#if task.error}<p class="error" role="alert">{task.error}</p>{/if}
</div>

<style>
  .composer {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  /* A quote or picked elements: a row of their own above the text, inside the field. */
  .above {
    flex-basis: 100%;
    padding: var(--sp-1) var(--sp-1) 0;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
    margin: 0;
    list-style: none;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    padding-left: var(--sp-2);
    font: var(--t-small);
    background: var(--s4);
    border-radius: var(--r-control);
  }
  .error {
    margin: 0;
    padding-inline: var(--sp-2);
    font: var(--t-small);
    color: var(--danger);
  }
</style>
