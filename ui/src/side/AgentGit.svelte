<script lang="ts">
// Git where an agent works, read only (owner picked A, 2026-12-11, docs/specs/agent-folder.md): its branch,
// the files it has not committed (a pressed one shows its diff in the list's place, Back or Esc returns) and its
// latest commits. The agent commits; nothing here changes its folder. Read again as it works (`version`).
import { tick, untrack } from "svelte";
import { message } from "../inbox/reviews.svelte";
import Cut from "../kit/Cut.svelte";
import type { CommitInfo, ProjectId, RepoStatus, SessionId, StatusFile } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import Icon from "../shell/Icon.svelte";
import PatchView from "../viewers/PatchView.svelte";
import { patchText } from "./agent-folder";

let {
  transport,
  project,
  session,
  version = 0,
}: { transport: Transport; project: ProjectId; session: SessionId; version?: number } = $props();

const COMMITS = 30;
const LETTER: Record<string, string> = {
  added: "A",
  modified: "M",
  deleted: "D",
  renamed: "R",
  copied: "C",
  untracked: "U",
  conflicted: "C",
  type_changed: "T",
};

let status = $state<RepoStatus | null>(null);
let noRepo = $state(false);
let commits = $state<CommitInfo[]>([]);
let failed = $state<string | null>(null);
let diff = $state<{ path: string; text: string } | null>(null);
let root = $state<HTMLElement | null>(null);

async function reload(): Promise<void> {
  const of = session;
  try {
    const [s, log] = await Promise.all([
      transport.call({ method: "git.status", params: { project, session } }),
      transport.call({ method: "git.log", params: { project, session, limit: COMMITS } }).catch(() => null),
    ]);
    if (of !== session) return;
    failed = null;
    if (s.type === "git.no_repo") {
      noRepo = true;
      status = null;
    } else {
      noRepo = false;
      status = s.data;
    }
    commits = log?.data.commits ?? [];
    if (diff) void showDiff(diff.path, false);
  } catch (err) {
    if (of === session) failed = message(err);
  }
}

let shownFor: SessionId | null = null;
$effect(() => {
  void version;
  const of = session;
  untrack(() => {
    if (shownFor !== of) {
      shownFor = of;
      diff = null;
      status = null;
      commits = [];
    }
    void reload();
  });
});

function change(f: StatusFile): string {
  const c = f.unstaged ?? f.staged;
  return c ? (LETTER[c] ?? "") : "";
}

async function showDiff(path: string, focus = true): Promise<void> {
  const one = status?.files.find((f) => f.path === path);
  try {
    // What is staged shows as staged; the rest as on disk (an untracked file diffs as all added).
    const staged = !!one?.staged && !one.unstaged;
    const { data } = await transport.call({ method: "git.diff", params: { project, path, staged, session } });
    diff = { path, text: patchText(data) };
  } catch (err) {
    failed = `Could not show the changes of ${path}. ${message(err)}`;
    return;
  }
  if (!focus) return;
  await tick();
  root?.querySelector<HTMLElement>(".back")?.focus();
}

async function back(): Promise<void> {
  const path = diff?.path;
  diff = null;
  await tick();
  [...(root?.querySelectorAll<HTMLElement>(".row") ?? [])].find((row) => row.title === path)?.focus();
}

function onkeydown(event: KeyboardEvent): void {
  if (event.key !== "Escape" || !diff || event.defaultPrevented) return;
  event.preventDefault();
  event.stopPropagation();
  void back();
}

function when(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="agent-git" data-testid="agent-git" bind:this={root} {onkeydown}>
  {#if diff}
    <div class="file-head">
      <button type="button" class="btn quiet sm icon back" aria-label="Back to git" title="Back to git (Esc)" onclick={() => void back()}
        ><Icon name="chevron-left" small /></button
      >
      <span class="title" title={diff.path}><Cut text={diff.path} middle /></span>
    </div>
    <div class="diff"><PatchView text={diff.text} /></div>
  {:else}
    <div class="list">
      {#if failed}<p class="note" role="alert">{failed}</p>{/if}
      {#if noRepo}
        <p class="note">This folder is not in a git repository.</p>
      {:else if status}
        <p class="branch" data-testid="agent-branch">
          <Icon name="branch" small /><span class="name">{status.branch ?? "No branch (detached)"}</span>
        </p>
        {#if status.files.length > 0}
          <h3>Not committed</h3>
          <ul>
            {#each status.files as f (f.path)}
              <li>
                <button type="button" class="row" title={f.path} onclick={() => void showDiff(f.path)}
                  ><span class="name"><Cut text={f.path} middle /></span><span class="letter">{change(f)}</span></button
                >
              </li>
            {/each}
          </ul>
        {/if}
        {#if commits.length > 0}
          <h3>Commits</h3>
          <ul data-testid="agent-commits">
            {#each commits as c (c.id)}
              <li class="commit" title="{c.id.slice(0, 10)} · {c.author}">
                <span class="name"><Cut text={c.summary} /></span><span class="time">{when(c.time)}</span>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>
  {/if}
</div>

<style>
  .agent-git {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: var(--sp-2) var(--sp-2) var(--scroll-end, var(--sp-6));
  }
  .branch {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin: 0;
    padding: var(--sp-1) var(--sp-2);
    font-weight: 500;
  }
  h3 {
    margin: var(--sp-3) 0 var(--sp-1);
    padding: 0 var(--sp-2);
    font: var(--t-caption);
    color: var(--text-3);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row,
  .commit {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    min-height: 28px;
    padding: 0 var(--sp-2);
    border: 0;
    border-radius: var(--r-sm);
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
  }
  .row {
    cursor: pointer;
  }
  .row:hover {
    background: var(--hover);
  }
  .name {
    flex: 1;
    min-width: 0;
  }
  .letter,
  .time {
    flex: none;
    font-size: 12px;
    color: var(--text-2);
  }
  .file-head {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    border-bottom: 1px solid var(--separator);
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  .diff {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .note {
    margin: 0;
    padding: var(--sp-2);
    color: var(--text-2);
  }
</style>
