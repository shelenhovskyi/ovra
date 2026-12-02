<script lang="ts">
// A task's Code tab (docs/specs/redesign-board.md, K2 and D8): the task's
// changes, read-only, one file at a time. On the left the changed files of
// one repository (a tab per repository for a task across several); on the
// right the chosen file's diff. No git here: the changes reach the project
// only through Keep, from the review. Files and Search of the task's copy
// wait for the core to list and search a copy (O2); "Open the whole project"
// opens the project's Code sheet over the task.
import { message, reviewInbox } from "../inbox/reviews.svelte";
import Cut from "../kit/Cut.svelte";
import type { ProjectId, SessionId } from "../lib/protocol";
import CopyFile from "../review/CopyFile.svelte";
import { shapeOf } from "../review/copy-file";
import { taskItems } from "../review/model";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import PatchView from "../viewers/PatchView.svelte";
import { baseName, changedRepos, changeWord, shownFile } from "./changes";
import { showCode } from "./show";
import { taskFiles } from "./task-links";

let { session }: { session: SessionId } = $props();

const { transport, workspace } = useOvra();
// svelte-ignore state_referenced_locally
const inbox = reviewInbox(transport);

const repos = $derived(changedRepos(taskItems(session, inbox.items)));
let wantedRepo = $state<ProjectId | null>(null);
const repo = $derived(repos.find((r) => r.project === wantedRepo) ?? repos[0]);
/** A task in the person's own folder has no copy: its changes are on disk already. */
const inFolder = $derived(repo?.item.mode === "direct");
// The chosen file is kept per task, so a link in an answer can choose it and the tab finds it again.
const file = $derived(shownFile(repo, taskFiles.get(session) ?? null));

/** Names of the task's other repositories, asked for once there is more than one. */
let names = $state<Record<ProjectId, string>>({});
$effect(() => {
  if (repos.length < 2) return;
  let live = true;
  transport
    .call({ method: "projects.list" })
    .then(({ data }) => {
      if (live) names = Object.fromEntries(data.map((p) => [p.id, p.name]));
    })
    .catch(() => {});
  return () => {
    live = false;
  };
});
function repoName(project: ProjectId): string {
  return project === workspace.project?.id ? workspace.project.name : (names[project] ?? project);
}

/** An image, or a new table, is drawn from the task's copy instead of its diff. */
const deciding = $derived(repo?.item.state === "open" || repo?.item.state === "published");
const shape = $derived(file && deciding ? shapeOf(file.path, file.kind) : null);

/** The shown file's diff; null while it loads, or an error in words. */
let patch = $state<string | null>(null);
let failed = $state<string | null>(null);
$effect(() => {
  const id = repo?.item.id;
  const path = file?.path;
  // An item that changed brings the diff again.
  void inbox.changes;
  patch = null;
  failed = null;
  if (!id || !path) return;
  let live = true;
  inbox
    .diff(id, path)
    .then((found) => {
      if (live) patch = found.patch;
    })
    .catch((err: unknown) => {
      if (live) failed = `Could not show the changes of ${path}. ${message(err)}`;
    });
  return () => {
    live = false;
  };
});

function chooseRepo(project: ProjectId): void {
  wantedRepo = project;
  taskFiles.delete(session);
}
</script>

<div class="task-code" data-testid="task-code">
  <section class="side" aria-label="Changed files">
    {#if repos.length > 1}
      <div class="repos" role="tablist" aria-label="Repository">
        {#each repos as r (r.project)}
          <button
            type="button"
            role="tab"
            aria-selected={r === repo}
            title={repoName(r.project)}
            onclick={() => chooseRepo(r.project)}
            ><Cut text={repoName(r.project)} /><span class="count">· {r.files.length}</span></button
          >
        {/each}
      </div>
    {/if}
    {#if repo}
      <h3>
        {repo.files.length === 1 ? "1 changed file" : `${repo.files.length} changed files`}
        {inFolder ? "in your folder" : "in the task's copy"}
      </h3>
      <ul class="files">
        {#each repo.files as f (f.path)}
          <li>
            <button
              type="button"
              class="row"
              aria-current={f.path === file?.path ? "true" : undefined}
              title={f.path}
              onclick={() => taskFiles.set(session, f.path)}
            >
              <Icon name="file" small />
              <span class="name"><Cut text={baseName(f.path)} /></span>
              <span class="word">{changeWord(f)}</span>
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="empty">This task has not changed any files yet.</p>
    {/if}
  </section>
  <section class="file" aria-label={file ? `Changes in ${file.path}` : "Changes"}>
    <div class="file-head">
      <Icon name="file" small />
      <span class="path">{#if file}<Cut text={file.path} middle />{/if}</span>
      <button
        type="button"
        class="btn quiet sm"
        title="Opens the project as it is on your disk. Closing it brings you back here."
        onclick={() => showCode(workspace)}><Icon name="external" small />Open the whole project</button
      >
    </div>
    <div class="diff" tabindex="-1">
      {#if shape && repo && file}
        <CopyFile {transport} id={repo.item.id} path={file.path} {shape} version={inbox.changes} />
      {:else if failed}
        <p class="empty" role="alert">{failed}</p>
      {:else if patch !== null}
        <PatchView text={patch} />
      {/if}
    </div>
  </section>
  <!-- A task in the person's folder has nothing to keep: its heading says where the changes are. -->
  {#if !inFolder}
    <div class="foot">
      <button
        type="button"
        class="btn sm"
        onclick={() => workspace.openSheet({ kind: "task", session, tab: "review" })}>Open review</button
      >
    </div>
  {/if}
</div>

<style>
  .task-code {
    flex: 1;
    display: grid;
    grid-template-columns: minmax(200px, 260px) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) auto;
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }
  .side {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    background: var(--s1);
    border-right: 1px solid var(--separator);
  }
  .repos {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
    padding: var(--sp-2) var(--sp-2) 0;
  }
  .repos button {
    display: inline-flex;
    gap: var(--sp-1);
    max-width: 100%;
    height: var(--ctl-sm);
    align-items: center;
    padding: 0 var(--sp-3);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
  }
  .repos button[aria-selected="true"] {
    font-weight: 600;
    color: var(--text);
    background: var(--btn);
  }
  .count {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  h3 {
    margin: 0;
    padding: var(--sp-3) var(--pad-panel) var(--sp-1);
    font: var(--t-caption);
    font-weight: 600;
    color: var(--text-2);
  }
  .files {
    margin: 0;
    padding: 0 var(--sp-1) var(--sp-2);
    list-style: none;
  }
  .row {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    width: 100%;
    height: var(--row);
    padding: 0 var(--sp-3);
    font: inherit;
    font-size: var(--fs-ui);
    color: var(--text);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-xs);
  }
  .row:hover {
    background: var(--sel);
  }
  .row[aria-current="true"] {
    background: var(--sel-focus);
  }
  .name {
    display: flex;
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
  }
  .word {
    flex: none;
    font: var(--t-caption);
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .file {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .file-head {
    display: flex;
    flex: none;
    gap: var(--gap-ctl);
    align-items: center;
    height: var(--ctl-lg);
    padding: 0 var(--sp-2) 0 var(--pad-panel);
    border-bottom: 1px solid var(--separator);
  }
  .path {
    display: flex;
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
    font-size: var(--fs-ui);
  }
  .diff {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .diff:focus {
    outline: none;
  }
  .empty {
    margin: 0;
    padding: var(--sp-3) var(--pad-panel);
    color: var(--text-2);
  }
  .foot {
    grid-column: 1 / -1;
    display: flex;
    gap: var(--gap-ctl);
    align-items: center;
    justify-content: flex-end;
    min-width: 0;
    min-height: var(--ctl-lg);
    padding: var(--sp-1) var(--sp-2) var(--sp-1) var(--pad-panel);
    font-size: var(--fs-ui);
    color: var(--text-2);
    background: var(--s1);
    border-top: 1px solid var(--separator);
  }
  /* Short enough for the narrow side; wraps rather than cut. */
  /* In a narrow place (the side at Side width) the list sits above the file, as the project's Code does. */
  @container code-place (max-width: 640px) {
    .task-code {
      grid-template-columns: minmax(0, 1fr);
      /* The list as tall as its rows, up to two fifths; the diff takes the rest. */
      grid-template-rows: fit-content(40%) minmax(0, 1fr) auto;
    }
    .side {
      border-right: 0;
      border-bottom: 1px solid var(--separator);
    }
  }
</style>
