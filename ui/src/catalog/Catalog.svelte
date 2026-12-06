<script lang="ts">
// "Skills and instructions", a main-area view: everything the open
// project's files give its agents (instructions files, skills, subagents,
// commands, hooks, tool servers), listed by kind on the left with what each
// kind is for, and the chosen one on the right: what it is for, who reads
// it, its settings, its files and its text. "Edit" edits the file in place
// (EditText.svelte), "Open file" opens it in the editor, and "New" makes an
// item from a short form (NewItem.svelte). Only the person writes, on their
// press: agents cannot change these files. Read again when one of its files
// changes. "Teach the project" (Teach.svelte) writes AGENTS.md from the
// person's answers, in place of the detail. "Personal" shows the same for
// the files of the Claude account the project runs with (`~/.claude`),
// which every session in every project loads.
import { untrack } from "svelte";
import { showCode } from "../code/show";
import type { CatalogItem, CatalogKind, Plugin } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { openContextMenu } from "../menu/context-menu.svelte";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import EmptyState from "../shell/EmptyState.svelte";
import ViewFrame from "../shell/ViewFrame.svelte";
import MarkdownView from "../viewers/MarkdownView.svelte";
import EditText from "./EditText.svelte";
import { type Files, personalFiles, projectFiles, type Scope } from "./files";
import Market from "./Market.svelte";
import NewItem from "./NewItem.svelte";
import { newKinds } from "./new-items";
import PluginDetail from "./PluginDetail.svelte";
import ServerSwitch from "./ServerSwitch.svelte";
import Teach from "./Teach.svelte";
import {
  AGENT_NAMES,
  fieldLabel,
  groups,
  KIND_NAMES,
  loadsLine,
  showsText,
  title,
  touchesCatalog,
  withoutHeader,
} from "./texts";

const { transport, workspace } = useOvra();

let items = $state<CatalogItem[] | null>(null);
let plugins = $state<Plugin[]>([]);
/** The chosen plugin's `agent|id`, shown in place of an item. */
let chosenPlugin = $state<string | null>(null);
let browsing = $state(false);
let error = $state<string | null>(null);
let filter = $state("");
let chosen = $state<string | null>(null);
/** The chosen item's text, for the path it was read from. */
let text = $state<{ path: string; text: string | null; error?: string } | null>(null);
let notice = $state("");
let teaching = $state(false);
/** The kind "New" makes now. */
let making = $state<CatalogKind | null>(null);
/** A file just made, with whether it opens for editing: chosen once a list read shows it. */
let want = $state<{ path: string; edit: boolean } | null>(null);
/** The path edited in place. */
let editing = $state<string | null>(null);
const drafts = new Map<string, { text: string; mtime: number | null }>();
let newButton = $state<HTMLButtonElement>();
let scope = $state<Scope>("project");
let latest = 0;

const project = $derived(workspace.project);
const files = $derived<Files | null>(
  project ? (scope === "project" ? projectFiles : personalFiles)(transport, project.id) : null,
);
const listed = $derived(groups(items ?? [], filter));
const flat = $derived(listed.flatMap((group) => group.items));
const shownPlugins = $derived(pluginsMatching(plugins, filter));
const plugin = $derived(plugins.find((p) => pluginKey(p) === chosenPlugin) ?? null);
const picked = $derived(flat.find((entry) => entry.key === chosen) ?? flat[0] ?? null);
const item = $derived(picked?.item ?? null);
// A server of .mcp.json says whether agents get it in its own section.
const loads = $derived(item && !item.server ? loadsLine(item.loads, project?.trusted === true) : null);

$effect(() => {
  const id = project?.id ?? null;
  void scope;
  untrack(() => {
    items = null;
    error = null;
    chosen = null;
    chosenPlugin = null;
    browsing = false;
    teaching = false;
    making = null;
    editing = null;
    want = null;
    text = null;
    if (id) void load(id);
  });
});

$effect(() =>
  transport.onEvent((event) => {
    const id = project?.id;
    if (
      id &&
      scope === "project" &&
      event.type === "fs.changed" &&
      event.data.project === id &&
      touchesCatalog(event.data.paths)
    ) {
      void load(id);
      if (item && event.data.paths.includes(item.path)) text = null;
    }
  }),
);

$effect(() => {
  const wanted = want;
  const found = wanted ? flat.find((entry) => entry.item.path === wanted.path) : undefined;
  if (wanted && found) {
    chosen = found.key;
    chosenPlugin = null;
    editing = wanted.edit ? wanted.path : null;
    want = null;
  }
});

// The chosen Markdown file's text, read when it is chosen.
$effect(() => {
  const from = files;
  const path = item && showsText(item) ? item.path : null;
  untrack(() => {
    notice = "";
    if (!from || !path || text?.path === path) return;
    text = { path, text: null };
    from
      .read(path)
      .then((file) => {
        if (text?.path !== path) return;
        text = file ? { path, text: withoutHeader(file.text) } : { path, text: null, error: "The file is gone." };
      })
      .catch((err) => {
        if (text?.path === path) text = { path, text: null, error: message(err) };
      });
  });
});

/** Reads the list; false when a newer read took its place. */
async function load(id: string): Promise<boolean> {
  const request = ++latest;
  try {
    const personal = scope === "personal";
    const reply = await transport.call({ method: "catalog.list", params: { project: id, personal } });
    if (request === latest && workspace.project?.id === id && personal === (scope === "personal")) {
      items = reply.data.items;
      plugins = reply.data.plugins;
      error = null;
      return true;
    }
  } catch (err) {
    if (request === latest) error = message(err);
  }
  return false;
}

function pluginKey(plugin: Plugin): string {
  return `${plugin.agent}|${plugin.id}`;
}

function pluginsMatching(all: Plugin[], text: string): Plugin[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  return all.filter((p) => {
    const hay = [p.name, p.id, p.description ?? ""].join(" ").toLowerCase();
    return words.every((word) => hay.includes(word));
  });
}

function pick(key: string): void {
  chosen = key;
  chosenPlugin = null;
  browsing = false;
  teaching = false;
  making = null;
}

function pickPlugin(key: string): void {
  chosenPlugin = key;
  browsing = false;
  teaching = false;
  making = null;
}

/** Install from Browse: its row is chosen once the list is read again. */
function installedPlugin(id: string): void {
  browsing = false;
  chosenPlugin = `claude|${id}`;
  const projectId = project?.id;
  if (projectId) void load(projectId);
}

function message(err: unknown): string {
  return err instanceof CoreError ? err.error.message : String(err);
}

function open(path: string): void {
  workspace.openFile(path);
  // Files show in the project's Code, which takes the view's place.
  showCode(workspace);
}

/** Teach the project saved `path`: its entry is shown once the list is read again. */
function taught(path: string): void {
  teaching = false;
  chosen = `rules|${path}|${path}|0`;
  chosenPlugin = null;
  text = null;
  const id = project?.id;
  if (id) void load(id);
}

function newMenu(): void {
  const box = newButton?.getBoundingClientRect();
  openContextMenu(
    { x: box?.left ?? 0, y: box?.bottom ?? 0, returnFocus: newButton ?? null },
    newKinds(scope).map(({ kind, label }) => ({
      label,
      run: () => {
        teaching = false;
        browsing = false;
        making = kind;
      },
    })),
  );
}

/**
 * "New" wrote `path`; a file made from a template opens for editing. One
 * the list does not show (an ignored folder) opens in the editor instead.
 */
async function made(path: string, edit: boolean): Promise<void> {
  making = null;
  filter = "";
  text = null;
  const id = project?.id;
  if (!id) return;
  want = { path, edit };
  const applied = await load(id);
  // The list read shows it (the effect chose it), or a newer read will; one
  // the list never shows (an ignored folder) opens in the editor instead.
  if (applied && want?.path === path && !flat.some((entry) => entry.item.path === path)) {
    want = null;
    if (scope === "project") open(path);
  }
}

function edited(saved: boolean): void {
  editing = null;
  if (!saved) return;
  text = null;
  const id = project?.id;
  if (id) void load(id);
}

function onListKeydown(event: KeyboardEvent): void {
  const at = flat.findIndex((entry) => entry.key === picked?.key);
  const moves: Record<string, number> = { ArrowDown: 1, ArrowUp: -1 };
  const next =
    event.code === "Home"
      ? flat[0]
      : event.code === "End"
        ? flat.at(-1)
        : event.code in moves
          ? flat[Math.max(0, Math.min(flat.length - 1, at + (moves[event.code] ?? 0)))]
          : undefined;
  if (!next) return;
  event.preventDefault();
  pick(next.key);
  const list = event.currentTarget as HTMLElement;
  list.querySelector<HTMLElement>(`[data-key="${CSS.escape(next.key)}"]`)?.focus();
}
</script>

<ViewFrame testid="catalog">
  {#snippet tools()}
    {#if project && !teaching && !making}
      <div class="scope" role="group" aria-label="Whose files">
        {#each [["project", "This project"], ["personal", "Personal"]] as const as [value, label] (value)}
          <button
            type="button"
            class="btn"
            aria-pressed={scope === value}
            title={value === "personal" ? "Yours, in every project: your Claude account's own folder" : undefined}
            onclick={() => (scope = value)}
            data-testid={`catalog-scope-${value}`}>{label}</button
          >
        {/each}
      </div>
    {/if}
    {#if items && !teaching && !making}
      <button
        type="button"
        class="btn"
        aria-haspopup="menu"
        bind:this={newButton}
        onclick={newMenu}
        data-testid="catalog-new-open">New</button
      >
    {/if}
    {#if items && items.length > 0 && !teaching && !making && scope === "project"}
      <button type="button" class="btn" onclick={() => (teaching = true)} data-testid="catalog-teach-open"
        >Teach the project</button
      >
    {/if}
    {#if items && (items.length > 0 || plugins.length > 0)}
      <input
        type="search"
        placeholder="Filter"
        aria-label="Filter skills and instructions"
        bind:value={filter}
        data-testid="catalog-filter"
      />
    {/if}
  {/snippet}
  {#if !project}
    <EmptyState centred headline="No project open" line="Open a project to see what it gives its agents." />
  {:else if error}
    <p class="error note" role="alert">
      Could not read {scope === "project" ? "the project's" : "your"} agent files: {error}
    </p>
  {:else if !items}
    <p class="muted note">Reading {scope === "project" ? "the project's" : "your"} agent files…</p>
  {:else if teaching && items.length === 0}
    <Teach {transport} project={project.id} done={taught} cancel={() => (teaching = false)} />
  {:else if making && items.length === 0}
    {#if files}<NewItem {files} kind={making} done={made} cancel={() => (making = null)} />{/if}
  {:else if items.length === 0 && scope === "personal"}
    <EmptyState
      centred
      testid="catalog-empty"
      headline="Nothing of yours here yet"
      line="Your own instructions, skills and commands load in every project. Use New to add one."
    />
  {:else if items.length === 0 && plugins.length === 0 && !browsing}
    <EmptyState
      centred
      testid="catalog-empty"
      headline="Nothing for agents here yet"
      line="Agents read instructions, skills and commands from files such as AGENTS.md, CLAUDE.md and .claude/skills. Add one and it shows here."
      actions={[
        { label: "Teach the project", run: () => (teaching = true) },
        { label: "Browse plugins", run: () => (browsing = true) },
      ]}
    />
  {:else}
    <div class="catalog">
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <nav aria-label="Skills and instructions" onkeydown={onListKeydown}>
        {#if listed.length === 0 && filter && (scope !== "project" || shownPlugins.length === 0)}
          <p class="muted note">Nothing matches “{filter}”.</p>
        {/if}
        {#each listed as group (group.kind)}
          <section aria-labelledby={`catalog-${group.kind}`}>
            <h3 id={`catalog-${group.kind}`} class="group">{group.title} <span class="count">{group.items.length}</span></h3>
            <p class="kind-line">{group.line}</p>
            <ul>
              {#each group.items as entry (entry.key)}
                <li>
                  <button
                    type="button"
                    data-key={entry.key}
                    aria-current={entry.key === picked?.key && !plugin && !browsing ? "true" : undefined}
                    tabindex={entry.key === picked?.key ? 0 : -1}
                    onclick={() => pick(entry.key)}
                  >
                    <span class="name">{title(entry.item)}</span>
                    {#if entry.item.problem}<span class="dot" title={entry.item.problem}></span>{/if}
                  </button>
                </li>
              {/each}
            </ul>
          </section>
        {/each}
        {#if scope === "project" && (!filter || shownPlugins.length > 0)}
        <section aria-labelledby="catalog-plugins" data-testid="catalog-plugins">
          <h3 id="catalog-plugins" class="group">
            Plugins {#if plugins.length > 0}<span class="count">{plugins.length}</span>{/if}
          </h3>
          <p class="kind-line">Skills, commands and tools from the agents' own stores.</p>
          <ul>
            {#each shownPlugins as entry (pluginKey(entry))}
              <li>
                <button
                  type="button"
                  aria-current={pluginKey(entry) === chosenPlugin && !browsing ? "true" : undefined}
                  onclick={() => pickPlugin(pluginKey(entry))}
                >
                  <span class="name">{entry.name}</span>
                  {#if entry.here && !entry.here.on}<span class="off">Off</span>{/if}
                  {#if entry.problem}<span class="dot" title={entry.problem}></span>{/if}
                </button>
              </li>
            {/each}
            {#if !filter}
            <li>
              <button
                type="button"
                aria-current={browsing ? "true" : undefined}
                onclick={() => {
                  browsing = true;
                  teaching = false;
                  making = null;
                }}
                data-testid="catalog-browse">Browse plugins</button
              >
            </li>
            {/if}
          </ul>
        </section>
        {/if}
      </nav>
      {#if teaching}
        <Teach {transport} project={project.id} done={taught} cancel={() => (teaching = false)} />
      {:else if making}
        {#key making}
          {#if files}<NewItem {files} kind={making} done={made} cancel={() => (making = null)} />{/if}
        {/key}
      {:else if browsing}
        <Market {transport} project={project.id} installed={installedPlugin} close={() => (browsing = false)} />
      {:else if plugin}
        {#key chosenPlugin}
          <PluginDetail {transport} project={project.id} {plugin} changed={() => void load(project.id)} />
        {/key}
      {:else if item}
        <article class="detail" aria-labelledby="catalog-item-title" data-testid="catalog-detail">
          <p class="kind">{KIND_NAMES[item.kind]} · {item.agents.map((a) => AGENT_NAMES[a]).join(", ")}</p>
          <h3 id="catalog-item-title" class="title">{title(item)}</h3>
          {#if item.kind === "hook" && title(item) !== item.name}<p class="muted"><code>{item.name}</code></p>{/if}
          {#if item.description}<p class="description">{item.description}</p>{/if}
          {#if item.problem}<p class="warn" data-testid="catalog-problem">{item.problem}</p>{/if}
          {#if loads}
            <p class="muted" data-testid="catalog-loads">
              {loads.text}
              {#if loads.trust}<button type="button" class="btn sm" onclick={() => openSettings("trust")}>Trust…</button>{/if}
            </p>
          {/if}
          {#if item.fields.length > 0}
            <dl>
              {#each item.fields as field, i (i)}
                <dt>{fieldLabel(field.name)}</dt>
                <dd><code>{field.value}</code></dd>
              {/each}
            </dl>
          {/if}
          {#if item.server && project}
            {#key item.name}
              <ServerSwitch
                {transport}
                project={project.id}
                {item}
                use={item.server}
                personal={scope === "personal"}
                changed={() => void load(project.id)}
              />
            {/key}
          {/if}
          {#if item.files.length > 0}
            <h4>Files in this skill</h4>
            <ul class="files">
              {#each item.files as file (file)}
                <li>
                  {#if scope === "project"}
                    <button type="button" class="link" onclick={() => open(file)}><code>{file}</code></button>
                  {:else}
                    <code>{file}</code>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          <p class="where">
            <code>{item.path}</code>
            <!-- A server of the person's own account lives in Claude's state file, which Ovra never opens. -->
            {#if editing !== item.path && !(scope === "personal" && item.server)}
              <button class="btn sm" type="button" onclick={() => (editing = item.path)} data-testid="catalog-edit-open"
                >Edit</button
              >
            {/if}
            {#if scope === "project"}
              <button class="btn sm" type="button" onclick={() => open(item.path)} data-testid="catalog-open"
                >Open file</button
              >
            {/if}
          </p>
          {#if editing === item.path}
            {#key item.path}
              <EditText
                files={files ?? projectFiles(transport, project.id)}
                draftKey={`${project.id}:${scope}`}
                path={item.path}
                {drafts}
                warning={item.kind === "hook" ? "Commands in this file run on their own, without asking." : null}
                done={edited}
              />
            {/key}
          {:else if showsText(item) && text?.path === item.path}
            {#if text.error}
              <p class="error note">Could not read the file: {text.error}</p>
            {:else if text.text !== null}
              <div class="text" data-testid="catalog-text">
                <MarkdownView text={text.text} path={item.path} open={(path) => {
                    if (scope === "project") open(path);
                  }}
                  notify={(m) => (notice = m)} />
              </div>
              {#if notice}<p class="muted note" role="status">{notice}</p>{/if}
            {/if}
          {/if}
        </article>
      {/if}
    </div>
  {/if}
</ViewFrame>

<style>
  .catalog {
    display: grid;
    grid-template-columns: minmax(200px, 260px) minmax(0, 1fr);
    flex: 1;
    min-height: 0;
    height: 100%;
  }
  nav {
    padding: var(--sp-2) var(--sp-2) var(--sp-4) var(--sp-3);
    overflow-y: auto;
    border-right: 1px solid var(--separator);
  }
  .group {
    display: flex;
    gap: var(--sp-1);
    align-items: baseline;
    margin: var(--sp-3) 0 0 var(--sp-2);
    font: var(--t-caption);
    font-weight: 600;
    color: var(--text-2);
  }
  .count {
    font-weight: 400;
  }
  .kind-line {
    margin: 0 0 var(--sp-1) var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  nav button {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    height: var(--row);
    padding: 0 var(--sp-2);
    font: var(--t-body);
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: default;
  }
  nav button:hover {
    background: var(--s3);
  }
  nav button[aria-current="true"] {
    font-weight: 500;
    background: var(--sel-focus);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .off {
    flex: none;
    font: var(--t-small);
    color: var(--text-2);
  }
  .dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
  }
  .detail {
    max-width: 720px;
    padding: var(--sp-3) var(--sp-5) var(--sp-6);
    overflow-y: auto;
  }
  .detail > p {
    margin: 0 0 var(--sp-2);
  }
  .kind {
    font: var(--t-caption);
    color: var(--text-2);
  }
  .title {
    margin: 0 0 var(--sp-2);
    font: var(--t-title2);
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
  }
  .muted {
    color: var(--text-2);
  }
  .warn {
    color: var(--warn);
  }
  .error {
    color: var(--danger);
  }
  .note {
    margin: var(--sp-3);
    font: var(--t-small);
  }
  dl {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--sp-1) var(--sp-3);
    margin: var(--sp-3) 0;
  }
  dt {
    color: var(--text-2);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  h4 {
    margin: var(--sp-3) 0 var(--sp-1);
    font: var(--t-caption);
    font-weight: 600;
    color: var(--text-2);
  }
  .files li {
    margin: 0 0 2px;
  }
  .where {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
    align-items: center;
    margin-top: var(--sp-3) !important;
    color: var(--text-2);
  }
  .link {
    padding: 0;
    font: inherit;
    color: var(--accent);
    text-align: left;
    background: none;
    border: 0;
    cursor: default;
  }
  .link:hover {
    text-decoration: underline;
  }
  .text {
    margin-top: var(--sp-3);
    padding-top: var(--sp-3);
    border-top: 1px solid var(--separator);
  }
  .scope {
    display: flex;
    gap: 2px;
  }
  .scope .btn[aria-pressed="false"] {
    color: var(--text-2);
    background: transparent;
  }
  input[type="search"] {
    width: 220px;
    height: var(--ctl);
    padding: 0 var(--sp-2);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  /* The viewer's page margins are the detail's here. */
  .text :global(.markdown) {
    padding: 0;
  }
  @media (forced-colors: active) {
    input[type="search"] {
      border: 1px solid ButtonText;
    }
  }
</style>
