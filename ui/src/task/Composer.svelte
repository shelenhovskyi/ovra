<script lang="ts">
// The task sheet's composer (docs/specs/redesign-board.md, T2): what waits to
// be sent after this step, side questions and their answers, and one field
// with one round Send button. `@` adds context, `/` offers templates,
// Claude's commands (they go to Claude as typed) and `/btw`; `!` first makes
// the reply a command for the task's sandbox (docs/specs/person-commands.md).
// Enter sends, Shift+Enter is a new line. What a press does comes
// from the open-task model.

import { asides as sideQuestions } from "../agents/asides.svelte";
import ContextInput from "../agents/ContextInput.svelte";
import type { Suggestion } from "../agents/context.svelte";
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
import { taskCommands } from "./commands.svelte";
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
/** The commands the session's Claude said it knows when it last started. */
const known = $derived(latestPassport(task.messages ?? [])?.passport.commands ?? []);
/** Says `!` wherever it makes a command, whether the agent works or waits: the same words in every panel of one kind. */
// The agent's own name, said once here rather than over each of its messages.
const placeholder = $derived(task.canCommand ? `Message ${agent}, or ! to run a command` : `Message ${agent}`);
/** The reply runs as a command: no `/` or `@` menus, which would get in the way of shell text. */
const command = $derived(task.command !== null);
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
    class="box bare"
    class:command
    onsubmit={(event) => {
      event.preventDefault();
      void task.send();
    }}
  >
    <label for="task-message" class="visually-hidden">{command ? "Command to run in the task's folder" : `Message to ${agent}`}</label>
    {#if task.quote && !command}<QuoteChip quote={task.quote} oncancel={() => (task.quote = null)} />{/if}
    {#if command}<span class="mode" data-testid="command-chip"><Icon name="terminal" small />Command</span>{/if}
    <textarea id="task-message" rows="1" {placeholder} spellcheck={!command} bind:this={field} bind:value={task.reply} oninput={refresh} onclick={refresh} {onkeydown}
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
      id="task-message-context"
    />
    {/if}
    {#if chips.length > 0}
      <ul class="chips" aria-label="Picked elements, sent with the message">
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
    <div class="row">
      {#if task.queueLine && !command}<span class="line">{task.queueLine}</span>{/if}
      {#if !command}
        <SeesToggle session={session.id} />
        <LevelChip {session} up />
        <button
          type="button"
          class="btn quiet icon"
          aria-label="Add context"
          title="Add a file, selection, problem or terminal output (@)"
          onclick={() => context?.start()}><Icon name="at" /></button
        >
      {/if}
      <button
        type="submit"
        class="btn primary icon send"
        class:run={command}
        aria-label={task.sendLabel}
        title={task.sendTitle ?? task.sendLabel}
        disabled={!task.canSend}><Icon name={command ? "play" : "send"} /></button
      >
    </div>
  </form>
  {#if command}
    <p class="hint" data-testid="command-hint">
      {task.commandRuns
        ? "Another command of this task runs: stop it or wait for it."
        : `Runs in this task's folder; ${agent} sees the output with your next message. Up for earlier commands.`}
    </p>
  {/if}
  {#if task.error}<p class="error" role="alert">{task.error}</p>{/if}
</div>

<style>
  .composer {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .box {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--sp-4);
    background: var(--s1);
    border: 1px solid var(--ctl-edge);
    border-radius: var(--r-xl);
  }
  .box:focus-within {
    border-color: var(--accent);
  }
  /* A command reads as code, and the box says so before Enter, not after: its own colour, not the focus one. */
  .box.command {
    background: color-mix(in srgb, var(--warn-soft) 60%, var(--s1));
    border-color: var(--warn);
    box-shadow: 0 0 0 1px var(--warn);
  }
  .box.command textarea {
    font-family: var(--mono);
    font-size: 13px;
  }
  /* The kit's primary fill, in the command's colour: its rule outranks a class, so the colours it reads change. */
  .send.run {
    --accent: var(--warn);
    --accent-ink: var(--page);
  }
  .mode {
    display: inline-flex;
    align-self: center;
    align-items: center;
    gap: var(--sp-1);
    padding: 0 var(--sp-2);
    height: var(--ctl-sm);
    font: var(--t-caption);
    color: var(--warn);
    background: var(--warn-soft);
    border-radius: var(--r-control);
    white-space: nowrap;
  }
  .hint {
    margin: 0;
    padding-inline: var(--sp-4);
    font: var(--t-small);
    color: var(--text-2);
  }
  textarea {
    flex: 1;
    min-width: 0;
    min-height: var(--ctl);
    max-height: 40vh;
    /* One line is as tall as the buttons: the box is no taller than its row. */
    padding: var(--sp-1) 0;
    font: var(--t-body);
    color: var(--text);
    background: none;
    border: none;
    resize: none;
    field-sizing: content;
  }
  textarea:focus {
    outline: none;
  }
  textarea::placeholder {
    color: var(--text-2);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .line {
    font: var(--t-small);
    color: var(--text-2);
  }
  .chips {
    flex-basis: 100%;
    order: -1;
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    padding-left: var(--sp-2);
    font: var(--t-small);
    background: var(--s3);
    border-radius: var(--r-control);
  }
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--danger);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
