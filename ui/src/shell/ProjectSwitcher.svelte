<script lang="ts">
// The header's project name, a menu button: the other recent projects,
// "Open a folder…", "This week" and "Close project". Keys as in the other menus: arrows,
// Home, End and a first letter move; Escape closes and gives focus back.
// "Open a folder…" runs Mod+O's command: the system's folder dialog, or Ovra's
// folder browser; the current project stays open until the new folder opens.
// Each other project's row has a glyph for what goes on there
// (./project-state.ts), read when the menu opens; its word shows in a tooltip
// on hover or keyboard focus.
import { tick } from "svelte";
import { waits } from "../agents/sessions.svelte";
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { Project, ProjectId } from "../lib/protocol";
import { FolderOpener } from "../tree/folder-opener.svelte";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";
import { menuTarget } from "./menu";
import { folderDialogCommand, openAnotherFolder } from "./open-folder";
import { closeBlock, projectTitle } from "./open-projects.svelte";
import ProjectName from "./ProjectName.svelte";
import { type ProjectState, projectState } from "./project-state";

/** Recent projects shown at most. */
const RECENT = 8;

let { project }: { project: Project } = $props();

const { transport, workspace } = useOvra();
const opener = new FolderOpener(transport, (opened) => {
  workspace.openPath = null;
  workspace.mode = "view";
  workspace.project = opened;
});

let open = $state(false);
let recent = $state<Project[]>([]);
let folderKeys = $state<string | undefined>();
let button = $state<HTMLButtonElement>();
let menu = $state<HTMLElement>();
let place = $state("");

/** Each listed project's state, read when the menu opens. */
let states = $state<Record<ProjectId, ProjectState>>({});

/** Reads what goes on in `list`'s projects; a project that cannot be read shows nothing. */
function readStates(list: Project[]): void {
  states = {};
  for (const p of list)
    void Promise.all([
      transport.call({ method: "agents.list", params: { project: p.id } }),
      transport.call({ method: "review.list", params: { project: p.id } }).catch(() => ({ data: [] })),
    ])
      .then(([agents, reviews]) => {
        const state = projectState(agents.data, reviews.data, waits);
        if (open && state) states = { ...states, [p.id]: state };
      })
      .catch(() => {});
}

function items(): HTMLElement[] {
  return [...(menu?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? [])];
}

async function show(focus: "first" | "last"): Promise<void> {
  const at = button?.getBoundingClientRect();
  place = at ? `top: ${at.bottom + 4}px; left: ${at.left}px;` : "";
  opener.error = null;
  const keys = folderDialogCommand()?.keys;
  folderKeys = keys ? liveKeys(keys, inBrowserTab()) : undefined;
  try {
    const all = (await transport.call({ method: "projects.list" })).data;
    recent = all.filter((p) => p.id !== project.id).slice(0, RECENT);
  } catch {
    // The menu still opens a folder or closes the project without the list.
    recent = [];
  }
  open = true;
  readStates(recent);
  await tick();
  const all = items();
  (focus === "first" ? all[0] : all[all.length - 1])?.focus();
}

function close(refocus: boolean): void {
  open = false;
  if (refocus) button?.focus();
}

async function switchTo(other: Project): Promise<void> {
  await opener.openKnown(other);
  // A failure stays in the menu, next to the project that did not open.
  if (!opener.error) close(true);
}

function openFolder(): void {
  close(true);
  void openAnotherFolder();
}

function openMachines(): void {
  close(false);
  void listCommands()
    .find((c) => c.id === "machines.connect")
    ?.run();
}

function openWeek(): void {
  close(false);
  workspace.openSheet({ kind: "view", name: "week" });
}

function closeProject(): void {
  close(false);
  const leave = () =>
    void listCommands()
      .find((c) => c.id === "palette.close_project")
      ?.run();
  if (workspace.project) void closeBlock(transport, workspace, workspace.project.id, leave);
  else leave();
}

function onButtonKeydown(event: KeyboardEvent): void {
  if (event.code === "ArrowDown" || event.code === "ArrowUp") {
    event.preventDefault();
    void show(event.code === "ArrowDown" ? "first" : "last");
  }
}

function onMenuKeydown(event: KeyboardEvent): void {
  if (event.code === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    close(true);
    return;
  }
  if (event.code === "Tab") {
    close(false);
    return;
  }
  const next = menuTarget(event, items());
  if (!next) return;
  event.preventDefault();
  next.focus();
}

$effect(() => {
  if (!open) return;
  const onPointerDown = (event: PointerEvent) => {
    const target = event.target as Node | null;
    if (!menu?.contains(target) && !button?.contains(target)) close(false);
  };
  document.addEventListener("pointerdown", onPointerDown, true);
  return () => document.removeEventListener("pointerdown", onPointerDown, true);
});
</script>

<div class="switcher">
  <button
    type="button"
    id="project-button"
    class="project tip"
    data-testid="project-name"
    data-tip={project.root}
    aria-haspopup="menu"
    aria-expanded={open}
    aria-controls={open ? "project-menu" : undefined}
    aria-label={`Project ${projectTitle(project)}, switch project`}
    bind:this={button}
    onclick={() => (open ? close(false) : void show("first"))}
    onkeydown={onButtonKeydown}
  >
    <span class="label"><ProjectName {project} /></span>
    <Icon name="chevron" small />
  </button>
  {#if open}
    <div id="project-menu" class="menu" role="menu" aria-labelledby="project-button" tabindex="-1" style={place} bind:this={menu} onkeydown={onMenuKeydown}>
      {#if recent.length > 0}
        <div role="group" aria-labelledby="project-menu-recent">
          <p class="heading" id="project-menu-recent" aria-hidden="true">Recent projects</p>
          {#each recent as other (other.id)}
            {@const state = states[other.id]}
            <button
              type="button"
              role="menuitem"
              tabindex="-1"
              aria-label={state ? `${projectTitle(other)}, ${state.word}` : projectTitle(other)}
              aria-describedby={`project-menu-root-${other.id}`}
              disabled={opener.busy}
              onclick={() => void switchTo(other)}
            >
              <span class="name"
                ><ProjectName project={other} />{#if state}<span class="state" data-testid="project-state" data-tip={state.word}
                    ><StatusGlyph kind={state.kind} /></span
                  >{/if}</span
              >
              <span class="path" id={`project-menu-root-${other.id}`}>{other.root}</span>
            </button>
          {/each}
        </div>
        <div role="separator"></div>
      {/if}
      <button type="button" role="menuitem" tabindex="-1" aria-keyshortcuts={folderKeys} onclick={() => void openFolder()}>
        <span class="name">
          Open a folder…
          {#if folderKeys}<kbd aria-hidden="true">{formatShortcut(folderKeys, isApple())}</kbd>{/if}
        </span>
      </button>
      <!-- Another machine's window says where it is in the top bar; the laptop's offers the way there. -->
      {#if !transport.remote && listCommands().some((c) => c.id === "machines.connect")}
        <button type="button" role="menuitem" tabindex="-1" onclick={openMachines}>
          <span class="name">Open on a remote machine…</span>
        </button>
      {/if}
      <button type="button" role="menuitem" tabindex="-1" data-testid="project-week" onclick={openWeek}>
        <span class="name">This week</span>
      </button>
      <button type="button" role="menuitem" tabindex="-1" onclick={closeProject}>
        <span class="name">Close project</span>
      </button>
      {#if opener.error}<p class="error" role="alert">{opener.error}</p>{/if}
    </div>
  {/if}
</div>

<style>
  .switcher {
    min-width: 0;
  }
  button {
    font: inherit;
    color: var(--text);
    cursor: pointer;
  }
  .project {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    max-width: 100%;
    height: var(--ctl);
    padding: 0 var(--sp-2);
    font-weight: 600;
    background: transparent;
    border: 0;
    border-radius: var(--r-control);
  }
  .project .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .project :global(svg) {
    color: var(--text-3);
  }
  .project:hover,
  .project[aria-expanded="true"] {
    background: var(--hover);
  }
  .menu {
    position: fixed;
    z-index: 100;
    min-width: 300px;
    max-width: min(480px, calc(100vw - 16px));
    padding: var(--sp-2);
    background: var(--s4);
    border-radius: var(--radius);
    box-shadow: var(--card-shadow);
  }
  .menu [role="menuitem"] {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    text-align: left;
    background: transparent;
    border: none;
    border-radius: var(--radius-sm);
  }
  /* One row lit at a time: under the pointer, or keyboard-focused. A row
     focused only because the menu opened stays plain, so two rows never
     light up side by side. */
  .menu [role="menuitem"]:hover,
  .menu [role="menuitem"]:focus-visible {
    background: var(--s3);
  }
  .menu [role="menuitem"]:disabled {
    cursor: progress;
  }
  .name {
    display: flex;
    align-items: center;
    width: 100%;
  }
  .state {
    position: relative;
    display: flex;
    margin-left: auto;
    padding-left: var(--sp-4);
  }
  /* The word, over the row's right end: on the glyph's hover, or the row's keyboard focus. */
  .state::after {
    content: attr(data-tip);
    position: absolute;
    right: 0;
    bottom: calc(100% + var(--sp-1));
    padding: var(--sp-1) var(--sp-2);
    font-size: 12px;
    font-weight: 400;
    color: var(--text);
    white-space: nowrap;
    background: var(--s1);
    border-radius: var(--radius-sm);
    box-shadow: var(--card-shadow);
    pointer-events: none;
    opacity: 0;
  }
  .state:hover::after,
  [role="menuitem"]:focus-visible .state::after {
    opacity: 1;
  }
  kbd {
    margin-left: auto;
    padding-left: var(--sp-4);
    font: 500 12px var(--font);
    color: var(--text-2);
  }
  .heading {
    margin: var(--sp-2) var(--sp-3) var(--sp-1);
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .path {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 13px var(--mono);
    color: var(--text-2);
  }
  [role="separator"] {
    height: var(--sp-2);
  }
  .error {
    margin: var(--sp-1) var(--sp-3);
    color: var(--danger);
  }
  @media (forced-colors: active) {
    .menu {
      border: 1px solid CanvasText;
    }
  }
</style>
