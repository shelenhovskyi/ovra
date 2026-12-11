<script lang="ts">
// "More" in a task sheet's header (docs/specs/redesign-board.md, T3): first what
// the page hands it (Undo, Commit…, Access), then Details
// (who pays, how it runs, what it used), What it did without asking, Rename,
// where it came from (your message, the task it is part of),
// the task's Terminal and Preview tabs while it has them, "Continue in terminal" once it stopped
// (docs/specs/terminal-sessions.md), "Push and open a pull request" once its changes were kept,
// "Next task on top of this…" while one agent's changes wait for review (docs/specs/task-after-task.md),
// find in the conversation and the conversation as Markdown (copy, or save in the project), and Archive.
// Archive asks first only when parts of the task still work: stopping them is no step Undo takes back.

import DidAlone from "../access/DidAlone.svelte";
import { canFollow } from "../agents/after";
import { markdownFileName, markdownOf, taskBlocks } from "../agents/export";
import { findHere } from "../agents/find.svelte";
import Passport from "../agents/Passport.svelte";
import { latestPassport } from "../agents/passport";
import { agentPrefs } from "../agents/prefs.svelte";
import SaveMarkdown from "../agents/SaveMarkdown.svelte";
import { sandboxGaps, sandboxLine, sandboxState } from "../agents/sandbox";
import { agentSessions, usageText } from "../agents/sessions.svelte";
import { billedShort, paidText } from "../agents/setup/claude-texts";
import { canStartAgain, startAgainFrom } from "../agents/start-again";
import { isBusy, isEnded } from "../agents/status";
import PrDialog from "../inbox/PrDialog.svelte";
import { canOpenKeptPr } from "../inbox/pull-request";
import { reviewInbox } from "../inbox/reviews.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import { scrollEnd } from "../kit/scroll-end";
import type { AgentMessage, SessionInfo } from "../lib/protocol";
import type { ReviewItem } from "../lib/protocol/review";
import { type MenuEntry, openContextMenu } from "../menu/context-menu.svelte";
import { taskLink } from "../outside/links";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { TaskTab } from "../shell/workspace.svelte";
import { showTerminal } from "../terminal/open-in";

let {
  session,
  messages,
  agent,
  kept,
  tabs,
  actions = [],
  repos = [],
  onarchived,
  onshow,
}: {
  session: SessionInfo;
  messages: AgentMessage[];
  /** The agent's display name. */
  agent: string;
  /** The task's review once its changes were kept, for the pull request. */
  kept: ReviewItem | null;
  /** The tabs the task has besides its conversation, review and code. */
  tabs: TaskTab[];
  /** What the page puts first: Undo, Commit…, Access. */
  actions?: MenuEntry[];
  /** The repositories the task changes, said in Details when there are several. */
  repos?: string[];
  /** The task went to the archive: the sheet closes. */
  onarchived: () => void;
  /** Where Terminal, Preview and the whole log open; without it, in the task's sheet. */
  onshow?: (tab: "terminal" | "preview" | "activity") => void;
} = $props();

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const inbox = reviewInbox(transport);

let button = $state<HTMLButtonElement>();
let open = $state<"details" | "did" | "rename" | "archive" | "pr" | "save" | "next" | null>(null);
let title = $state("");
let next = $state("");
let starting = $state(false);
let error = $state<string | null>(null);
/** What a copy or a save did, under the button for a few seconds. */
let done = $state<string | null>(null);
let doneTimer: ReturnType<typeof setTimeout> | undefined;
const DONE_MS = 4000;

function said(text: string): void {
  done = text;
  clearTimeout(doneTimer);
  doneTimer = setTimeout(() => (done = null), DONE_MS);
}
$effect(() => () => clearTimeout(doneTimer));

/** The conversation as Markdown, made when asked. */
/** A part with a lead: the lead's messages to it say "Lead". */
const part = $derived(sessions.leadOf(session.id) !== session.id);
const markdown = () => markdownOf(session.title, `Task with ${agent}`, taskBlocks(messages, agent, part), new Date());

async function copy(text: string, done: string): Promise<void> {
  error = null;
  try {
    await navigator.clipboard.writeText(text);
    said(done);
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}

const sandbox = $derived(sandboxLine(sandboxState(session), isEnded(session.status)));
const gaps = $derived(sandboxGaps(sandboxState(session), isEnded(session.status)));
const passport = $derived(agentPrefs.showPassport ? latestPassport(messages) : null);
const used = $derived(session.usage.input_tokens + session.usage.output_tokens > 0);
/** The task Archive takes: a part's page archives its whole task, as the task's row does. */
const lead = $derived(sessions.taskOf(session.id));
/** Parts of the task still work: archiving stops them, so it asks first. */
const stopsWork = $derived(
  sessions.roles.get(lead)?.kind === "coordinator" &&
    sessions.workers(lead).some((w) => isBusy(sessions.byId.get(w)?.status ?? null)),
);
const role = $derived(sessions.roles.get(session.id));
/** "Next task on top of this…" fits: one agent's copy whose changes wait for review. */
const followable = $derived(canFollow(role, sessions.waitsForReview(session.id)));
const archivable = $derived(sessions.canClose(session.id));

/** Its conversation can go on in the person's own terminal: the task stopped and the agent said how. */
const toTerminal = $derived(session.agent === "claude" && isEnded(session.status) && session.resumable);

/** Opens the project's terminal with the agent's own command to continue there, in the task's folder. */
async function continueInTerminal(): Promise<void> {
  error = null;
  try {
    const { data } = await transport.call({
      method: "agents.continue_in_terminal",
      params: { session: session.id, size: { cols: 100, rows: 30 } },
    });
    if (showTerminal(data.terminal, `${agent}: ${session.title}`, session.project)) {
      workspace.setSide({ open: true, tab: "terminal", scope: "project" });
      return;
    }
    // Nobody here could see or close it: it ends at once.
    await transport.call({ method: "terminals.close", params: { id: data.terminal } }).catch(() => {});
    error = "Open this task's project to continue it in a terminal.";
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}

/** The whole log is a sheet over the board, in this task's place. */
function log(): void {
  open = null;
  if (onshow) onshow("activity");
  else workspace.openSheet({ kind: "view", name: "audit" });
}

function show(tab: "terminal" | "preview"): void {
  if (onshow) onshow(tab);
  else workspace.openSheet({ kind: "task", session: session.id, tab });
}

async function archive(): Promise<void> {
  open = null;
  error = null;
  try {
    await sessions.close(session.id);
    if (sessions.closed.has(session.id)) onarchived();
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}

/** Starts the next task: `on_top` now on this one's work, `after_keep` once it is kept. */
async function startNext(start: "on_top" | "after_keep"): Promise<void> {
  const prompt = next.trim();
  if (!prompt || role?.kind !== "worker") return;
  starting = true;
  error = null;
  try {
    const id = await sessions.startAfter(session.project, prompt, role.task, start, session.agent);
    open = null;
    next = "";
    workspace.openTask(id);
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    starting = false;
  }
}

async function rename(): Promise<void> {
  const next = title.trim();
  if (!next || next === session.title) {
    open = null;
    return;
  }
  error = null;
  try {
    await sessions.rename(session.id, next);
    open = null;
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}

/** A menu item that opens one of the task's dialogs. */
function opens(to: typeof open): () => void {
  return () => {
    open = to;
  };
}

function menu(): void {
  const box = button?.getBoundingClientRect();
  const role = sessions.roles.get(session.id);
  // A part's ask is its lead's, not the person's: Start again belongs to the task.
  const part = role?.kind === "worker" && !!role.coordinator;
  // A function, so the open menu follows the task: Undo once a Keep lands, Archive once it stopped.
  openContextMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0, returnFocus: button ?? null }, () => [
    ...actions,
    actions.some(Boolean) && "separator",
    { label: "Details", run: opens("details") },
    session.mode !== "research" && { label: "What it did without asking", run: opens("did") },
    {
      label: "Rename…",
      run: () => {
        title = session.title;
        open = "rename";
      },
    },
    tabs.includes("terminal") && { label: "Terminal", run: () => show("terminal") },
    tabs.includes("preview") && { label: "Preview", run: () => show("preview") },
    toTerminal && { label: "Continue in terminal", run: () => void continueInTerminal() },
    kept !== null && canOpenKeptPr(kept) && { label: "Push and open a pull request…", run: opens("pr") },
    followable && { label: "Next task on top of this…", run: opens("next") },
    !part &&
      !isBusy(session.status) &&
      canStartAgain(session, sessions.reviews.get(session.id)?.state === "rejected") && {
        label: "Start again",
        run: () => startAgainFrom(transport, workspace, session.id),
      },
    "separator",
    findHere.current && { label: "Find in conversation", keys: "Mod+F", run: () => void findHere.current?.show() },
    { label: "Copy as Markdown", run: () => void copy(markdown(), "Copied as Markdown") },
    // Only the app opens `ovra://` links.
    transport.onOpenLink && { label: "Copy link", run: () => void copy(taskLink(session.id), "Copied the link") },
    { label: "Save as Markdown…", run: opens("save") },
    "separator",
    archivable && {
      label: stopsWork ? "Archive…" : "Archive",
      danger: true,
      run: () => {
        if (stopsWork) open = "archive";
        else void archive();
      },
    },
  ]);
}
</script>

<span class="more">
  <button
    type="button"
    class="btn quiet icon"
    aria-label="More"
    aria-haspopup="menu"
    title="More"
    data-testid="task-more"
    bind:this={button}
    onclick={menu}><Icon name="more" /></button
  >
  {#if open === "details"}
    <div class="place" {@attach inside}>
      <Popover label="Details" onclose={() => (open = null)}>
        <div class="details" data-testid="task-details">
          {#if repos.length > 1}<p>Changes {repos.join(", ")}.</p>{/if}
          {#if session.billing}
            <p>{billedShort(session.billing)}. {paidText(session.billing)}</p>
          {/if}
          {#if sandbox}<p>{sandbox.text}{sandbox.more ? ` ${sandbox.more}` : ""}</p>{/if}
          {#if gaps}<p>{gaps}</p>{/if}
          {#if used}<p>Total: {usageText(session.usage, session.billing)}</p>{/if}
          {#if passport}<Passport passport={passport.passport} changed={passport.changed} {agent} />{/if}
          {#if repos.length < 2 && !session.billing && !sandbox && !used && !passport}<p>{agent} has not said more yet.</p>{/if}
        </div>
      </Popover>
    </div>
  {:else if open === "did"}
    <div class="place" {@attach inside}>
      <Popover label="What it did without asking" onclose={() => (open = null)}>
        <div class="did-scroll" {@attach scrollEnd}><DidAlone {session} onlog={log} /></div>
      </Popover>
    </div>
  {:else if open === "rename"}
    <div class="place" {@attach inside}>
      <Popover label="Rename task" onclose={() => (open = null)}>
        <form
          class="details"
          data-testid="task-rename"
          onsubmit={(event) => {
            event.preventDefault();
            void rename();
          }}
        >
          <label for="task-rename-field">Task name</label>
          <!-- svelte-ignore a11y_autofocus -->
          <input id="task-rename-field" class="field" maxlength="80" autofocus bind:value={title} />
          <span class="buttons">
            <button type="button" class="btn quiet sm" onclick={() => (open = null)}>Cancel</button>
            <button type="submit" class="btn primary sm" disabled={!title.trim()}>Rename</button>
          </span>
        </form>
      </Popover>
    </div>
  {:else if open === "archive"}
    {@const parts = sessions.workers(lead).length}
    <div class="place" {@attach inside}>
      <Popover label="Archive this task?" onclose={() => (open = null)}>
        <div class="details">
          <p>Archive this task and its {parts === 1 ? "agent" : `${parts} agents`}? Working ones stop.</p>
          <span class="buttons">
            <button type="button" class="btn quiet sm" onclick={() => (open = null)}>Cancel</button>
            <button type="button" class="btn danger sm" onclick={() => void archive()}>Archive</button>
          </span>
        </div>
      </Popover>
    </div>
  {:else if open === "next"}
    <div class="place" {@attach inside}>
      <Popover label="Next task on top of this" onclose={() => (open = null)}>
        <form
          class="details"
          data-testid="task-next"
          onsubmit={(event) => {
            event.preventDefault();
            void startNext("on_top");
          }}
        >
          <label for="task-next-field">What next, building on these changes?</label>
          <!-- svelte-ignore a11y_autofocus -->
          <textarea id="task-next-field" class="field" rows="3" autofocus autocorrect="off" bind:value={next}></textarea>
          <p class="hint">On top starts now from this task's changes; keep this one first. After Keep waits for it.</p>
          <span class="buttons">
            <button
              type="button"
              class="btn quiet sm"
              disabled={!next.trim() || starting}
              onclick={() => void startNext("after_keep")}>Start after Keep</button
            >
            <button type="submit" class="btn primary sm" disabled={!next.trim() || starting}>Start on top</button>
          </span>
        </form>
      </Popover>
    </div>
  {:else if open === "pr" && kept}
    <PrDialog {inbox} item={kept} onclose={() => (open = null)} />
  {:else if open === "save"}
    <div class="place" {@attach inside}>
      <SaveMarkdown
        project={session.project}
        name={markdownFileName(session.title)}
        text={markdown}
        onclose={() => (open = null)}
        onsaved={(path) => {
          open = null;
          said(`Saved as ${path}`);
        }}
      />
    </div>
  {/if}
  {#if error}<span class="error" role="alert">{error}</span>
  {:else if done}<span class="done" role="status" data-testid="task-more-done">{done}</span>{/if}
</span>

<style>
  .more {
    position: relative;
    display: inline-flex;
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 3;
    width: min(360px, 80vw);
    margin-top: var(--sp-1);
  }
  .details {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-2);
    font: var(--t-small);
  }
  .details p {
    margin: 0;
  }
  .hint {
    color: var(--text-2);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  .error,
  .done {
    position: absolute;
    top: 100%;
    right: 0;
    font: var(--t-small);
    color: var(--danger);
    white-space: nowrap;
  }
  .done {
    color: var(--text-2);
  }
  /* In the popover the list scrolls; in the side its body does. */
  .did-scroll {
    max-height: min(60vh, 480px);
    padding-bottom: var(--end-room, 0px);
    overflow-y: auto;
  }
</style>
