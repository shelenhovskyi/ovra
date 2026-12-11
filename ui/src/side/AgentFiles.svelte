<script lang="ts">
// The whole folder an agent works in, read only (owner picked A, 2026-12-11, docs/specs/agent-folder.md):
// its tree, folders opened in place, and a pressed file in the tree's place with Back (Esc), as in a task's
// Changes. Read again whenever the agent did something (`version`).
import { tick, untrack } from "svelte";
import { message } from "../inbox/reviews.svelte";
import Cut from "../kit/Cut.svelte";
import type { DirEntry, FileContent, ProjectId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import FileIcon from "../shell/file-icons/FileIcon.svelte";
import Icon from "../shell/Icon.svelte";
import AgentText from "./AgentText.svelte";
import { treeRows } from "./agent-folder";

let {
  transport,
  project,
  session,
  version = 0,
}: { transport: Transport; project: ProjectId; session: SessionId; version?: number } = $props();

const GIT: Record<string, string> = {
  modified: "M",
  added: "A",
  deleted: "D",
  renamed: "R",
  untracked: "U",
  conflicted: "C",
};

let listings = $state.raw(new Map<string, DirEntry[]>());
let open = $state.raw(new Set<string>());
let failed = $state<string | null>(null);
let file = $state<FileContent | null>(null);
let root = $state<HTMLElement | null>(null);
const rows = $derived(treeRows(listings, open));

async function list(dir: string): Promise<DirEntry[] | null> {
  try {
    const { data } = await transport.call({ method: "fs.list_dir", params: { project, path: dir, session } });
    return data.entries;
  } catch (err) {
    failed = message(err);
    return null;
  }
}

/** Reads the root and every open folder again. */
async function reload(): Promise<void> {
  const of = session;
  const dirs = ["", ...open];
  const read = await Promise.all(dirs.map(async (dir) => [dir, await list(dir)] as const));
  if (of !== session) return;
  const next = new Map<string, DirEntry[]>();
  for (const [dir, entries] of read) if (entries) next.set(dir, entries);
  if (next.has("")) failed = null;
  listings = next;
  open = new Set([...open].filter((dir) => next.has(dir)));
  if (file) void show(file.path, false);
}

// Another agent starts from its folder's top; the same one is read again as it works.
let shownFor: SessionId | null = null;
$effect(() => {
  void version;
  const of = session;
  untrack(() => {
    if (shownFor !== of) {
      shownFor = of;
      open = new Set();
      file = null;
      listings = new Map();
    }
    void reload();
  });
});

async function toggle(dir: string): Promise<void> {
  if (open.has(dir)) {
    open = new Set([...open].filter((d) => d !== dir && !d.startsWith(`${dir}/`)));
    return;
  }
  const entries = await list(dir);
  if (!entries) return;
  listings = new Map(listings).set(dir, entries);
  open = new Set(open).add(dir);
}

async function show(path: string, focus = true): Promise<void> {
  try {
    const { data } = await transport.call({ method: "fs.read_file", params: { project, path, session } });
    file = data;
  } catch (err) {
    failed = `Could not read ${path}. ${message(err)}`;
    return;
  }
  if (!focus) return;
  await tick();
  root?.querySelector<HTMLElement>(".back")?.focus();
}

async function back(): Promise<void> {
  const path = file?.path;
  file = null;
  await tick();
  [...(root?.querySelectorAll<HTMLElement>(".row") ?? [])].find((row) => row.title === path)?.focus();
}

function onkeydown(event: KeyboardEvent): void {
  if (event.key !== "Escape" || !file || event.defaultPrevented) return;
  event.preventDefault();
  event.stopPropagation();
  void back();
}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="agent-files" data-testid="agent-files" bind:this={root} {onkeydown}>
  {#if file}
    <div class="file-head">
      <button type="button" class="btn quiet sm icon back" aria-label="Back to the files" title="Back to the files (Esc)" onclick={() => void back()}
        ><Icon name="chevron-left" small /></button
      >
      <span class="title" title={file.path}><Cut text={file.path} middle /></span>
    </div>
    <div class="file"><AgentText {file} /></div>
  {:else if failed && rows.length === 0}
    <p class="note" role="alert">{failed}</p>
  {:else}
    <ul class="tree" aria-label="Files">
      {#each rows as row (row.path)}
        <li>
          <button
            type="button"
            class="row"
            class:ignored={row.entry.ignored}
            style:--depth={row.depth}
            title={row.path}
            aria-expanded={row.dir ? row.open : undefined}
            onclick={() => void (row.dir ? toggle(row.path) : show(row.path))}
            ><FileIcon name={row.name} kind={row.entry.kind} open={row.open} /><span class="name"><Cut text={row.name} /></span
            >{#if row.entry.git}<span class="git {row.entry.git}">{GIT[row.entry.git]}</span>{/if}</button
          >
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .agent-files {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .tree {
    flex: 1;
    min-height: 0;
    overflow: auto;
    margin: 0;
    padding: var(--sp-2) var(--sp-2) var(--scroll-end, var(--sp-6));
    list-style: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    min-height: 28px;
    padding: 0 var(--sp-2) 0 calc(var(--sp-2) + var(--depth) * var(--sp-4));
    border: 0;
    border-radius: var(--r-sm);
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .row:hover {
    background: var(--hover);
  }
  .row.ignored {
    color: var(--text-3);
  }
  .name {
    flex: 1;
    min-width: 0;
  }
  .git {
    flex: none;
    font-size: 12px;
    color: var(--text-2);
  }
  .git.modified {
    color: var(--warn);
  }
  .git.added,
  .git.untracked {
    color: var(--ok);
  }
  .git.deleted,
  .git.conflicted {
    color: var(--danger);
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
  .file {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .note {
    margin: 0;
    padding: var(--pad-panel);
    color: var(--text-2);
  }
</style>
