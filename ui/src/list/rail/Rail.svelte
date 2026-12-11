<script lang="ts">
// The project rail (owner's left-panel design, 2026-12-11;
// docs/specs/project-rail.md): Home on top, then each group as a frame with
// its word over its projects' avatars, the projects where something goes on,
// the quiet ones in one "+N" tile, and "+" at the foot to open a folder or
// make a group. A number only for what waits for the person; a dot without
// one for a result ready to look at; work going on says nothing here.
// The panel beside it shows what is picked: Home, a group or one project.
import type { Group, Project, ProjectId } from "../../lib/protocol";
import type { MenuAnchor } from "../../menu/context-menu.svelte";
import Icon from "../../shell/Icon.svelte";
import ProjectMark from "../../shell/ProjectMark.svelte";
import { markWords, type RailItem, type RailMark } from "./marks";
import QuietList from "./QuietList.svelte";

let {
  items,
  tucked,
  others,
  scope,
  current,
  mark,
  groupMark,
  onhome,
  onproject,
  ongroup,
  onprojectmenu,
  ongroupmenu,
  onadd,
  onpick,
  ondrag,
  over = null,
  dragging = false,
  onleave,
}: {
  items: RailItem[];
  /** Open projects with nothing going on, by name: the "+N" tile. */
  tucked: Project[];
  /** Projects the core knows that are not open: the "+N" list finds them too. */
  others: Project[];
  /** What the panel shows. */
  scope: "home" | { group: string } | "project";
  /** The window's project. */
  current: ProjectId | null;
  mark: (id: ProjectId) => RailMark;
  groupMark: (group: Group) => RailMark;
  onhome: () => void;
  onproject: (id: ProjectId) => void;
  ongroup: (id: string) => void;
  onprojectmenu: (at: MenuAnchor, project: Project) => void;
  ongroupmenu: (at: MenuAnchor, id: string) => void;
  /** "+": Open a folder… and New group…. */
  onadd: (at: MenuAnchor) => void;
  /** A project picked in the "+N" list: opened, and on the rail while it is the window's. */
  onpick: (project: Project) => void;
  /** An avatar or a group's word is pressed: it may become a drag (`kit/press-drag.ts`). */
  ondrag: (event: PointerEvent, what: { kind: "project" | "group"; id: string }) => void;
  /** Where a dragged project would land. */
  over?: { kind: "project" | "group" | "end"; id: string } | null;
  /** A grouped project is being dragged: the strip that takes it out of its group shows. */
  dragging?: boolean;
  /** Right from the rail: the focus goes back into the panel. */
  onleave: () => void;
} = $props();

let quietOpen = $state(false);
let tile: HTMLButtonElement | undefined = $state();

const isProject = (id: ProjectId) => scope === "project" && current === id;
const isGroup = (id: string) => typeof scope === "object" && scope.group === id;

/** Up and Down walk the rail's buttons, Home and End jump, Right goes back into the panel. */
function onkeydown(event: KeyboardEvent): void {
  const rail = event.currentTarget as HTMLElement;
  if (event.code === "ArrowRight") {
    event.preventDefault();
    onleave();
    return;
  }
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.code)) return;
  const stops = [...rail.querySelectorAll<HTMLElement>("[data-rail]")];
  const at = stops.indexOf(document.activeElement as HTMLElement);
  const to =
    event.code === "Home"
      ? 0
      : event.code === "End"
        ? stops.length - 1
        : Math.max(0, Math.min(stops.length - 1, at + (event.code === "ArrowDown" ? 1 : -1)));
  event.preventDefault();
  stops[to]?.focus();
}

/** The one stop Tab lands on: what the panel shows. */
function stopOf(kind: "home" | "group" | "project", id = ""): 0 | -1 {
  if (kind === "home") return scope === "home" ? 0 : -1;
  if (kind === "group") return isGroup(id) ? 0 : -1;
  return isProject(id) ? 0 : -1;
}
</script>

{#snippet avatar(project: Project)}
  {@const m = mark(project.id)}
  {@const words = markWords(m)}
  <span class="spot" class:over={over?.kind === "project" && over.id === project.id} data-project={project.id}>
    <button
      type="button"
      class="avatar"
      data-rail="project:{project.id}"
      tabindex={stopOf("project", project.id)}
      aria-label={words ? `${project.name}, ${words}` : project.name}
      aria-current={isProject(project.id) ? "true" : undefined}
      title={words ? `${project.name} · ${words}` : project.name}
      onclick={() => onproject(project.id)}
      oncontextmenu={(event) => onprojectmenu(event, project)}
      onpointerdown={(event) => ondrag(event, { kind: "project", id: project.id })}
      ><ProjectMark {project} large /></button
    >
    {#if m.waits > 0}<span class="count" aria-hidden="true">{m.waits}</span>{:else if m.ready}<span
        class="ready"
        aria-hidden="true"
      ></span>{/if}
  </span>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<nav class="rail" aria-label="Projects" {onkeydown}>
  <button
    type="button"
    class="home"
    data-rail="home"
    tabindex={stopOf("home")}
    aria-current={scope === "home" ? "true" : undefined}
    title="Home: what needs you in every project"
    onclick={onhome}><Icon name="home" /><span class="caption">Home</span></button
  >
  <span class="rule" aria-hidden="true"></span>
  {#each items as item (item.kind === "group" ? `g:${item.group.id}` : item.project.id)}
    {#if item.kind === "group"}
      {@const g = item.group}
      {@const gm = groupMark(g)}
      {@const words = markWords(gm)}
      <div
        class="frame"
        class:open={isGroup(g.id)}
        class:over={over?.kind === "group" && over.id === g.id}
        role="group"
        aria-label="Group {g.name}"
        data-group={g.id}
      >
        <!-- A group is a word, never a square (owner's design, R2): a project is a mark. -->
        <button
          type="button"
          class="word"
          data-rail="group:{g.id}"
          tabindex={stopOf("group", g.id)}
          aria-label="Open group {g.name}{words ? `, ${words}` : ''}"
          aria-current={isGroup(g.id) ? "true" : undefined}
          title="{g.name}: the group's Coordinator and its projects"
          onclick={() => ongroup(g.id)}
          oncontextmenu={(event) => ongroupmenu(event, g.id)}
          onpointerdown={(event) => ondrag(event, { kind: "group", id: g.id })}>{g.name}</button
        >
        {#each item.projects as project (project.id)}{@render avatar(project)}{/each}
      </div>
    {:else}
      {@render avatar(item.project)}
    {/if}
  {/each}
  {#if dragging}
    <div class="drop-end" class:over={over?.kind === "end"} data-drop-end title="Take it out of the group">
      <Icon name="close" small />
    </div>
  {/if}
  {#if tucked.length > 0 || others.length > 0}
    <span class="rule" aria-hidden="true"></span>
    <button
      type="button"
      class="tile"
      bind:this={tile}
      data-rail="quiet"
      tabindex="-1"
      aria-haspopup="dialog"
      aria-expanded={quietOpen}
      aria-label={tucked.length > 0
        ? `${tucked.length} quiet ${tucked.length === 1 ? "project" : "projects"}`
        : "Other projects"}
      title={tucked.length > 0 ? "Projects with nothing going on" : "Other projects"}
      onclick={() => (quietOpen = !quietOpen)}
      >{#if tucked.length > 0}+{tucked.length}{:else}<Icon name="more" small />{/if}</button
    >
  {/if}
  <span class="grow"></span>
  <button
    type="button"
    class="add"
    data-rail="add"
    tabindex="-1"
    aria-label="Open a folder or make a group"
    title="Open a folder… or New group…"
    onclick={(event) => onadd(event)}><Icon name="plus" small /></button
  >
</nav>
{#if quietOpen && tile}
  <QuietList
    anchor={tile}
    {tucked}
    {others}
    onpick={(project) => {
      quietOpen = false;
      onpick(project);
    }}
    onclose={() => {
      quietOpen = false;
      tile?.focus();
    }}
  />
{/if}

<style>
  .rail {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: var(--sp-2);
    width: var(--rail-w);
    min-height: 0;
    padding: var(--sp-2) 0 var(--sp-3);
    overflow: hidden auto;
    scrollbar-width: none;
    border-right: 1px solid var(--separator);
  }
  button {
    display: grid;
    place-items: center;
    padding: 0;
    color: var(--text-2);
    font: inherit;
    background: transparent;
    border: 0;
    cursor: pointer;
  }
  .home {
    gap: 1px;
    width: 44px;
    height: 38px;
    border-radius: var(--r-sm);
  }
  .home:hover,
  .tile:hover,
  .add:hover,
  .word:hover {
    color: var(--text);
    background: var(--hover);
  }
  .home[aria-current="true"] {
    color: var(--text);
    background: var(--sel);
  }
  .caption {
    font-size: 9px;
    font-weight: 600;
    line-height: 1;
    letter-spacing: 0.02em;
  }
  .rule {
    flex: none;
    width: 24px;
    height: 1px;
    background: var(--separator);
  }
  /* A group: a grey plate holding its projects, its name a word on top. */
  .frame {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    gap: var(--sp-2);
    width: 46px;
    padding: var(--sp-1) 0 var(--sp-2);
    background: var(--s3);
    border-radius: var(--r-md);
  }
  .frame.open {
    box-shadow: inset 0 0 0 1.5px var(--text-2);
  }
  .frame.over,
  .spot.over,
  .drop-end.over {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .word {
    display: block;
    width: 44px;
    height: 18px;
    overflow: hidden;
    color: var(--text-2);
    font-size: 9.5px;
    font-weight: 600;
    line-height: 18px;
    letter-spacing: 0.03em;
    white-space: nowrap;
    text-overflow: ellipsis;
    border-radius: var(--r-xs);
  }
  .word[aria-current="true"] {
    color: var(--text);
  }
  .spot {
    position: relative;
    display: block;
    flex: none;
    border-radius: var(--r-sm);
  }
  .avatar {
    border-radius: var(--r-sm);
  }
  .avatar:hover {
    filter: var(--hover-lift);
  }
  .avatar[aria-current="true"] {
    outline: 2px solid var(--text);
    outline-offset: 1px;
  }
  /* What waits for the person: the one number on the rail. */
  .count {
    position: absolute;
    top: -6px;
    right: -6px;
    min-width: 15px;
    height: 15px;
    padding: 0 var(--sp-1);
    color: var(--s0);
    font-size: 10px;
    font-weight: 700;
    line-height: 15px;
    text-align: center;
    background: var(--waits-fill);
    border-radius: var(--r-pill);
    box-shadow: 0 0 0 2px var(--s1);
    box-sizing: border-box;
    pointer-events: none;
  }
  /* A result to look at: a dot, no number. */
  .ready {
    position: absolute;
    top: -3px;
    right: -3px;
    width: 9px;
    height: 9px;
    background: var(--accent);
    border-radius: 50%;
    box-shadow: 0 0 0 2px var(--s1);
    pointer-events: none;
  }
  .tile,
  .add {
    width: 32px;
    height: 32px;
    font-size: 11px;
    font-weight: 600;
    border-radius: var(--r-sm);
  }
  .tile {
    background: var(--s3);
  }
  .add {
    border: 1px dashed var(--text-3);
  }
  .drop-end {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    color: var(--text-3);
    border: 1px dashed var(--text-3);
    border-radius: var(--r-sm);
  }
  .grow {
    flex: 1;
  }
  @media (forced-colors: active) {
    .count,
    .ready {
      forced-color-adjust: none;
      color: Canvas;
      background: CanvasText;
    }
    .avatar[aria-current="true"],
    .frame.open {
      outline: 2px solid Highlight;
    }
  }
</style>
