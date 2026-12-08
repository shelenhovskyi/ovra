<script lang="ts">
// The git panel of one project, for people new to git: the branch, what is
// new on the remote or not uploaded yet, then either "Everything is saved" or the
// changed files and one Commit. Staging (two lists) shows only when asked for
// in the More menu, during a merge or the like, or when part of the changes
// is staged already. Results are announced in a live region; focus stays on
// the list after an action.
import { tick } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { listCommands } from "../keys/commands";
import UndoLine from "../kit/UndoLine.svelte";
import type { GitOperation, ProjectId } from "../lib/protocol";
import { openContextMenu } from "../menu/context-menu.svelte";
import { useOvra } from "../shell/context";
import EmptyState from "../shell/EmptyState.svelte";
import Icon from "../shell/Icon.svelte";
import AssistCard from "./AssistCard.svelte";
import { ACTION_ITEM } from "./assist";
import { Assist } from "./assist.svelte";
import Branches from "./Branches.svelte";
import CommitBox from "./CommitBox.svelte";
import FileSection from "./FileSection.svelte";
import { diffOpened, focusList, focusMessage, focusNextStep, focusRow } from "./focus";
import { changedFiles, describePaths, fileLists, GitModel, showsStaging } from "./model.svelte";
import { openFromGit } from "./open";
import { agentFiles, listTitle } from "./whose";

let { project }: { project: ProjectId } = $props();
const { transport, workspace } = useOvra();

// svelte-ignore state_referenced_locally
const model = new GitModel(transport, project);
// svelte-ignore state_referenced_locally
const assist = new Assist(transport, model);
$effect(() => () => {
  assist.dispose();
  model.dispose();
});

let terminalNote = $state("");

const status = $derived(model.state.kind === "ready" ? model.state.status : null);
const lists = $derived(fileLists(status?.files ?? []));
/** A repository with no commits and nothing changed: nothing to stage, commit or list yet. */
const fresh = $derived(
  !!status &&
    !status.head &&
    status.files.length === 0 &&
    !status.operation &&
    status.truncated === 0 &&
    !model.discarded,
);

/** Staging shows: the commit takes what is staged, not every change. */
const staging = $derived(!!status && showsStaging(status, model.choosing));
/** Nothing to commit: no change, no merge or the like under way. */
const clean = $derived(!!status && status.files.length === 0 && !status.operation && status.truncated === 0);
const changed = $derived(changedFiles(status?.files ?? []));
const sessions = agentSessions(transport);
/** Files a task working in this folder changed, with its name; the rest are the person's. */
const owners = $derived(agentFiles(sessions.reviews.values(), project, (id) => sessions.name(id)));
const owner = (path: string) => owners.get(path);
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

let moreButton = $state<HTMLElement>();

/** The More menu: the agent's help, History, staging, changing the last commit, a terminal. */
function more(): void {
  const box = moreButton?.getBoundingClientRect();
  const forced = !!status && showsStaging(status, false);
  const asks = status ? Assist.available(status) : [];
  openContextMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0, returnFocus: moreButton }, [
    ...asks.map((action) => ({
      label: ACTION_ITEM[action],
      disabled: assist.busy,
      run: () => void assist.run(action),
    })),
    asks.length > 0 && "separator",
    { label: model.logOpen ? "Hide history" : "Show history", run: () => model.toggleLog() },
    !forced && {
      label: model.choosing ? "Commit all changes" : "Choose files to commit",
      run: () => {
        model.choosing = !model.choosing;
      },
    },
    !!status?.head && {
      label: model.amend ? "Keep the last commit as it is" : "Change last commit…",
      run: async () => {
        model.amend = !model.amend;
        await tick();
        if (model.amend) focusMessage();
      },
    },
    "separator",
    { label: "Open terminal", run: openTerminal },
  ]);
}

/**
 * The one way to the remote that applies now, in the top row: get new commits first,
 * then upload, or upload a branch the remote does not have yet.
 */
const next = $derived.by(() => {
  if (!status) return null;
  if (status.upstream && status.behind > 0) return "pull" as const;
  if (status.upstream && status.ahead > 0) return "push" as const;
  if (!status.upstream && status.branch && status.head && status.publish_to) return "publish" as const;
  return null;
});

const OPERATION: Record<GitOperation, string> = {
  merge: "A merge is in progress.",
  rebase: "A rebase is in progress.",
  cherry_pick: "A cherry-pick is in progress.",
  revert: "A revert is in progress.",
  bisect: "A bisect is in progress.",
};

function openTerminal(): void {
  const command = listCommands().find((c) => c.id === "terminal.new");
  terminalNote = command ? "" : "No terminal is available here.";
  void command?.run();
}

/** `git init`, then focus on the panel it opens up: a changed file, else its first button. */
async function setUp(): Promise<void> {
  if (model.busy || !(await model.init())) return;
  await tick();
  focusList("changes");
  const panel = document.querySelector<HTMLElement>("[data-testid=git]");
  if (!panel?.contains(document.activeElement)) panel?.querySelector<HTMLElement>("button")?.focus();
}

function showDiff(path: string, staged: boolean): void {
  diffOpened({ project, path, staged });
  workspace.gitDiff = { project, path, staged };
}

/** The path whose diff of one side is shown, for its row to say so. */
function shownDiff(staged: boolean): string | null {
  const diff = workspace.gitDiff;
  return diff?.project === project && diff.staged === staged ? diff.path : null;
}

async function undo(): Promise<void> {
  const path = model.discarded?.paths[0];
  if (model.busy || path === undefined) return;
  await model.undoDiscard();
  await tick();
  // Back on the file that came back, else on the list or the commit message.
  focusRow(path, false);
}

/** "5 min ago", "3 days ago", or a date for older commits. */
function ago(seconds: number, now = Date.now() / 1000): string {
  const minutes = Math.max(0, Math.round((now - seconds) / 60));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.round(hours / 24);
  if (days < 30) return `${days} ${days === 1 ? "day" : "days"} ago`;
  return new Date(seconds * 1000).toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric" });
}

/** Gets or sends the commits; focus goes on to what comes next, as the button goes away. */
async function sync(what: "pull" | "push", count: number): Promise<void> {
  await (what === "pull" ? model.pull(count) : model.push(count));
  await tick();
  focusNextStep();
}

/** Hides History; focus goes back to More, where it opens from. */
async function hideLog(): Promise<void> {
  model.toggleLog();
  await tick();
  moreButton?.focus();
}

/** The commit box's height, so a row moved to by keys scrolls clear of it. */
let dockHeight = $state(0);

async function dismissGot(): Promise<void> {
  model.got = null;
  await tick();
  focusNextStep();
}
</script>

<section class="git" aria-labelledby="git-title" data-testid="git" style:scroll-padding-bottom="{dockHeight}px">
  <h2 id="git-title" class="visually-hidden">Git</h2>
  <p class="visually-hidden" role="status" data-testid="git-announce">{model.notice}</p>
  <!-- A hook or gpg may wait for input Ovra cannot give: say so, and let the person stop it. -->
  {#if model.slow}
    <div class="first" data-testid="git-running">
      <p role="status">
        {model.stopping ? "Stopping…" : `${model.slow === "commit" ? "Committing" : "Switching branches"}: git or a hook is still running.`}
      </p>
      <button type="button" class="btn quiet sm" aria-disabled={model.stopping} onclick={() => void model.cancel()}
        >Cancel</button
      >
    </div>
  {/if}

  {#if model.state.kind === "loading"}
    <p class="hint">Loading git status…</p>
  {:else if model.state.kind === "no_repo"}
    <div class="no-repo" data-testid="git-no-repo">
      <EmptyState headline="Not a git repository" line="Git keeps a history, so you can review and undo changes." />
      <!-- The panel's one primary action, so a newcomer sees a button, not a line of text. -->
      <button type="button" class="btn primary" onclick={() => void setUp()}>Set up git</button>
    </div>
    {#if model.error?.scope === "setup"}
      <p class="error" role="alert" data-testid="git-setup-error">{model.error.message}</p>
    {/if}
  {:else if model.state.kind === "error"}
    <p class="error" role="alert" data-testid="git-error">{model.state.message}</p>
    <button class="btn sm" type="button" onclick={() => model.refresh()}>Try again</button>
  {:else if status && fresh}
    <Branches {model} {status} />
    <EmptyState
      testid="git-fresh"
      headline="No changes"
      line="Git is set up. Add files, then commit them to keep a first version."
    />
  {:else if status}
    <div class="top">
      <Branches {model} {status} />
      {#if next === "pull" && status.upstream}
        <button
          type="button"
          class="btn primary"
          data-testid="git-pull"
          title={`Pull: bring ${plural(status.behind, "new commit")} from ${status.upstream}${status.ahead > 0 ? ", then upload yours" : ""}`}
          aria-disabled={model.busy}
          onclick={() => void sync("pull", status.behind)}
          ><Icon name="download" small />{model.syncing === "pull" ? "Getting…" : `Get ${status.behind}`}</button
        >
      {:else if next === "push" && status.upstream}
        <button
          type="button"
          class="btn primary"
          data-testid="git-push"
          title={`Push: send ${plural(status.ahead, "commit")} to ${status.upstream}. They are only on this computer.`}
          aria-disabled={model.busy}
          onclick={() => void sync("push", status.ahead)}
          ><Icon name="upload" small />{model.syncing === "push" ? "Uploading…" : `Upload ${status.ahead}`}</button
        >
      {:else if next === "publish" && status.branch && status.publish_to}
        {@const branch = status.branch}
        {@const remote = status.publish_to}
        <button
          type="button"
          class="btn primary"
          data-testid="git-publish"
          title={`Push: ${branch} is only on this computer. Publish it to ${remote} and keep the two connected.`}
          aria-disabled={model.busy}
          onclick={() => void model.publish(branch, remote)}
          ><Icon name="upload" small />{model.syncing === "publish" ? "Uploading…" : "Upload branch"}</button
        >
      {/if}
      <button
        type="button"
        class="btn quiet icon"
        aria-label="More"
        title="Ask agent, History and more"
        aria-haspopup="menu"
        data-testid="git-more"
        bind:this={moreButton}
        onclick={more}><Icon name="more" /></button
      >
    </div>
    {#if model.error?.scope === "sync"}
      <div class="sync-error">
        <p class="error" role="alert" data-testid="git-sync-error">{model.error.message}</p>
        <button type="button" class="btn sm" onclick={openTerminal}>Open terminal</button>
      </div>
    {/if}
    {#if terminalNote}
      <p class="hint" role="status">{terminalNote}</p>
    {/if}
    {#if model.got !== null}
      <div class="sync" data-testid="git-got">
        <p><strong>Got {plural(model.got, "commit")}</strong></p>
        <div class="buttons">
          {#if status.head && !assist.busy}
            <button
              type="button"
              class="btn sm"
              onclick={() => {
                model.got = null;
                void assist.run("pulled");
              }}>What's new?</button
            >
          {/if}
          <button class="btn quiet sm" type="button" onclick={() => void dismissGot()}>Dismiss</button>
        </div>
      </div>
    {/if}
    <AssistCard {assist} />
    {#if status.operation}
      <p class="operation" data-testid="git-operation">
        {OPERATION[status.operation]} Resolve, stage and commit to finish.
      </p>
    {/if}
    {#if model.discarded}
      <div class="undo" role="group" aria-label="Undo discard">
        <UndoLine
          text="Discarded the changes to {describePaths(model.discarded.paths)}."
          busy={model.busy}
          testid="git-undo-discard"
          onundo={undo}
        />
      </div>
    {/if}
    {#if model.error?.scope === "files"}
      <p class="error" role="alert" data-testid="git-files-error">{model.error.message}</p>
    {/if}
    {#if clean}
      <EmptyState
        testid="git-clean"
        headline="Everything is saved"
        line="No changes since the last commit."
      />
      {#if model.committed && !model.amend}
        <p class="ok" role="status" data-testid="git-committed">
          Committed {model.committed.commit.id.slice(0, 7)}: {model.committed.commit.summary}
        </p>
      {/if}
    {/if}
    {#if lists.conflicts.length > 0}
      <FileSection
        {model}
        kind="conflicts"
        title="Conflicts"
        files={lists.conflicts}
        shownDiff={null}
        onopen={(path) => openFromGit(workspace, path, "edit")}
        ondiff={showDiff}
        onfocuslost={focusMessage}
      />
    {/if}
    {#if staging}
      <FileSection
        {model}
        kind="staged"
        title="Staged: goes in the commit"
        files={lists.staged}
        shownDiff={shownDiff(true)}
        onopen={(path) => openFromGit(workspace, path)}
        ondiff={showDiff}
        onfocuslost={() => focusList("changes")}
      />
      <FileSection
        {model}
        kind="changes"
        title="Changes"
        files={lists.changes}
        shownDiff={shownDiff(false)}
        onopen={(path) => openFromGit(workspace, path)}
        ondiff={showDiff}
        onfocuslost={focusMessage}
      />
    {:else if changed.length > 0}
      <FileSection
        {model}
        kind="changes"
        simple
        title={listTitle(
          changed.map((f) => f.path),
          owners,
        )}
        {owner}
        files={changed}
        shownDiff={shownDiff(false) ?? shownDiff(true)}
        onopen={(path) => openFromGit(workspace, path)}
        ondiff={showDiff}
        onfocuslost={focusMessage}
      />
    {/if}
    {#if status.truncated > 0}
      <p class="hint" data-testid="git-truncated">
        {status.truncated.toLocaleString("en-US")} more changed {status.truncated === 1 ? "file is" : "files are"} not shown.
      </p>
    {/if}
    {#if model.logOpen}
      <section class="log" aria-labelledby="git-log-title">
        <div class="log-head">
          <h3 id="git-log-title">History</h3>
          <button type="button" class="btn quiet sm" onclick={() => void hideLog()}>Hide</button>
        </div>
        {#if model.log === null}
          <p class="hint">Loading commits…</p>
        {:else if model.log.length === 0}
          <p class="hint">No commits yet.</p>
        {:else}
          <ul aria-label="History" data-testid="git-log">
            {#each model.log as commit (commit.id)}
              <!-- No title: it would read the full 40-character id before each summary. -->
              <li>
                <span class="summary" title={commit.summary}>{commit.summary}</span>
                <span class="meta">{commit.id.slice(0, 7)} · {commit.author} · {ago(commit.time)}</span>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}
    {#if !clean || model.amend}
      <!-- At the panel's foot, like a chat's message box: the list scrolls above it. -->
      <div class="dock" bind:clientHeight={dockHeight}>
        <CommitBox {model} {status} {assist} {staging} quiet={next !== null} />
      </div>
    {/if}
  {/if}
</section>

<style>
  .top {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-1);
  }
  .top > :global(:first-child) {
    flex: 1;
  }
  .sync {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-3) var(--sp-3);
    font-size: var(--fs-ui);
    background: var(--accent-soft);
    border-radius: var(--radius);
  }
  .sync .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  .sync-error {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  /* The commit box stays at the panel's foot while the list scrolls. */
  .dock {
    position: sticky;
    bottom: calc(-1 * var(--pad-panel));
    margin-top: auto;
    margin-bottom: calc(-1 * var(--pad-panel));
    padding: var(--sp-2) 0 var(--pad-panel);
    background: var(--s1);
  }
  .git {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    height: 100%;
    min-height: 0;
    /* Text on the panel's --pad-panel line, under the header's title; the first row's
       buttons (Upload, Get) keep --sp-2 clear of the header's line. */
    padding: var(--sp-2) var(--pad-panel) var(--scroll-end);
    background: var(--s1);
    box-sizing: border-box;
    overflow-x: hidden;
    overflow-y: auto;
  }
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .hint {
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .error {
    font-size: var(--fs-ui);
    color: var(--danger);
  }
  .ok {
    font-size: var(--fs-ui);
    color: var(--ok);
  }
  .operation {
    padding: var(--sp-2) var(--sp-3);
    font-size: var(--fs-ui);
    background: var(--warn-soft);
    border-radius: var(--radius);
  }
  button {
    align-self: flex-start;
    padding: 2px var(--sp-3);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text-2);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  button:hover {
    color: var(--text);
    background: var(--s3);
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  button:not(.btn)[aria-disabled="true"] {
    opacity: 0.6;
  }
  .no-repo {
    display: flex;
    flex-direction: column;
  }
  /* In line with the empty state's text. */
  .no-repo .primary {
    margin-inline: var(--sp-4);
  }
  .first {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    font-size: var(--fs-ui);
    background: var(--accent-soft);
    border-radius: var(--radius);
  }
  .undo {
    padding: var(--sp-1) var(--sp-3);
  }
  .log-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .log h3 {
    margin: 0;
    font-size: var(--fs-ui);
    font-weight: 600;
    color: var(--text-2);
  }
  .log ul {
    margin: 2px 0 0;
    padding: 0;
    list-style: none;
  }
  .log li {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: var(--sp-1) var(--sp-1) var(--sp-1) var(--sp-3);
  }
  .summary,
  .meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    font-size: var(--fs-ui);
    color: var(--text-2);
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
