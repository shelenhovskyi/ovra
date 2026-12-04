<script lang="ts">
// The `/` menu of one message box (docs/specs/task-commands.md): typed `/`
// at the start of the box lists the person's templates and, for Claude, its
// own commands and the project's commands and skills; after `/model ` it
// lists the command's words. Like ContextInput, the textarea stays the
// parent's: it calls `keydown` first from its own handler and `refresh` on
// input.
import { untrack } from "svelte";
import { listCommands } from "../keys/commands";
import type { ProjectId } from "../lib/protocol";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { agentPrefs } from "./prefs.svelte";
import {
  applyRow,
  argRows,
  builtIns,
  GROUP_LABELS,
  type SlashCommand,
  type SlashGroup,
  type SlashPlace,
  type SlashRow,
  sessionCommands,
  slashArg,
  slashCommands,
  slashQuery,
  slashRows,
} from "./slash";

let {
  field,
  value = $bindable(),
  project,
  commands: withCommands,
  place,
  known = [],
  aside = false,
  names = $bindable([]),
  onpick,
  id,
}: {
  field: HTMLTextAreaElement | undefined;
  value: string;
  project: ProjectId;
  /** Whether Claude's commands and the project's commands and skills are offered: the box's agent is Claude. */
  commands: boolean;
  /** Where the text goes: Claude's commands about a conversation need a running one. */
  place: SlashPlace;
  /** The commands the session's Claude said it knows (its passport), for a reply. */
  known?: readonly string[];
  /** Whether `/btw` is offered: the agent works and can answer a side question. */
  aside?: boolean;
  /** Out: the commands the menu offers now, by name, which run as Claude's own. */
  names?: string[];
  /** Ovra does what `/command arg` means itself; true takes the words out of the box. */
  onpick?: (command: string, arg: string) => boolean;
  /** Prefix of the menu's element ids. */
  id: string;
} = $props();

const { transport, workspace } = useOvra();

/** The typed `/query`, or the word after a command's name; null while the menu is closed. */
let query = $state<string | null>(null);
/** The built-in command whose words the menu lists; null for names. */
let command = $state<string | null>(null);
/** The menu was closed with Escape: `/` stays text until the box is empty again. */
let dismissed = $state(false);
let active = $state(0);
let spot = $state({ left: 0, bottom: 0, width: 280 });
/** The project's commands, read once the menu opens; null until then. */
let found = $state<SlashCommand[] | null>(null);
let loading = $state(false);

type Row = SlashRow | { key: "settings"; kind: "settings"; group: "templates"; label: string; detail: string };

const SETTINGS_ROW: Row = {
  key: "settings",
  kind: "settings",
  group: "templates",
  label: "Task templates…",
  detail: "Save texts you use often, in Settings",
};

/** Claude's own commands for this box; usage ones only with usage displays on. */
const own = $derived(withCommands ? builtIns(place, agentPrefs.showResources) : []);

/** The project's commands and skills, then the other ones the session knows. */
const offered = $derived.by((): SlashCommand[] => {
  if (!withCommands) return [];
  const project = found ?? [];
  const listed = project.map((c) => c.name);
  return [...project, ...(place === "reply" ? sessionCommands(known, listed, agentPrefs.showResources) : [])];
});

// The names a text can start with to run as Claude's command; the box reads them.
$effect(() => {
  names = [...own.map((b) => b.name), ...offered.map((c) => c.name)];
});

const rows = $derived.by((): Row[] => {
  if (query === null) return [];
  if (command !== null) {
    const builtIn = own.find((b) => b.name === command);
    return builtIn ? argRows(builtIn, query) : [];
  }
  const listed: Row[] = slashRows(query, { templates: agentPrefs.templates, commands: offered, builtIns: own, aside });
  // With no templates yet, the menu says where they come from, in the templates' place.
  if (agentPrefs.templates.length > 0 || query !== "") return listed;
  const at = listed.findIndex((r) => "group" in r && r.group === "project");
  return at < 0 ? [...listed, SETTINGS_ROW] : [...listed.slice(0, at), SETTINGS_ROW, ...listed.slice(at)];
});

/** The rows in runs of one group, each under its name; a command's words have none. */
const groups = $derived.by(() => {
  const out: { key: string; group: SlashGroup | null; rows: { row: Row; i: number }[] }[] = [];
  rows.forEach((row, i) => {
    const group = "group" in row ? row.group : null;
    const last = out.at(-1);
    if (last && last.group === group) last.rows.push({ row, i });
    else out.push({ key: `${group ?? "words"} ${out.length}`, group, rows: [{ row, i }] });
  });
  return out;
});

/** The project's own commands are listed but do not load yet: the group says so once. */
const untrusted = $derived(
  workspace.project?.id === project &&
    !workspace.project.trusted &&
    rows.some((r) => r.kind === "command" && r.command.whenTrusted),
);

function trust(): void {
  query = null;
  void listCommands()
    .find((c) => c.id === "projects.review_trust")
    ?.run();
}

/** Open for a name, or for a built-in command's words while it has some to offer. */
const open = $derived(query !== null && (command === null || rows.length > 0));

/** Counts the reads, so only the latest one, for the open menu, lands. */
let reads = 0;

// Read the project's commands at once, so a pasted `/name` is known, and
// again each time the menu opens, so a new one shows.
$effect(() => {
  if (!withCommands || (!open && untrack(() => found) !== null)) return;
  const read = ++reads;
  const asked = project;
  // The list read before stays until this read lands, so a typed name stays known.
  loading = true;
  const mine = () => read === reads && asked === project;
  void transport.call({ method: "catalog.list", params: { project: asked } }).then(
    ({ data }) => {
      if (!mine()) return;
      found = slashCommands(data.items);
      loading = false;
    },
    () => {
      if (!mine()) return;
      found = [];
      loading = false;
    },
  );
  return () => {
    // Moved to another project, or opened again: the read on its way is dropped.
    reads++;
    loading = false;
  };
});

// As in the @ menu: the field points at the menu and its active option.
$effect(() => {
  const box = field;
  if (!box || !open) return;
  box.setAttribute("aria-controls", `${id}-menu`);
  if (rows.length > 0) box.setAttribute("aria-activedescendant", `${id}-option-${active}`);
  else box.removeAttribute("aria-activedescendant");
  return () => {
    box.removeAttribute("aria-controls");
    box.removeAttribute("aria-activedescendant");
  };
});

// The highlighted row stays in view as the arrows move past the menu's edge.
$effect(() => {
  if (!open) return;
  document.getElementById(`${id}-option-${active}`)?.scrollIntoView?.({ block: "nearest" });
});

$effect(() => {
  const box = field;
  if (!box) return;
  const leave = () => {
    queueMicrotask(() => {
      if (query !== null) query = null;
    });
  };
  box.addEventListener("blur", leave);
  return () => box.removeEventListener("blur", leave);
});

/** Reads the `/query` at the caret; the parent calls it on input and clicks. */
export function refresh(): void {
  const box = field;
  if (value === "") dismissed = false;
  const caret = box?.selectionStart ?? value.length;
  const typed = box && !dismissed ? slashQuery(value, caret) : null;
  const arg = box && !dismissed && typed === null ? slashArg(value, caret) : null;
  const words = arg && own.some((b) => b.name === arg.command && b.args) ? arg : null;
  const next = typed ?? words?.query ?? null;
  const nextCommand = words?.command ?? null;
  if (next !== query || nextCommand !== command) active = 0;
  query = next;
  command = nextCommand;
  if (next !== null && box) {
    const rect = box.getBoundingClientRect();
    spot = { left: rect.left, bottom: window.innerHeight - rect.top + 4, width: Math.max(rect.width, 240) };
  }
}

/** Handles the menu's keys; true when it took the key. */
export function keydown(event: KeyboardEvent): boolean {
  if (event.isComposing || query === null || event.ctrlKey || event.metaKey || event.altKey) return false;
  const take = () => {
    event.preventDefault();
    return true;
  };
  switch (event.code) {
    case "ArrowDown":
      if (rows.length > 0) active = (active + 1) % rows.length;
      return take();
    case "ArrowUp":
      if (rows.length > 0) active = (active - 1 + rows.length) % rows.length;
      return take();
    case "Enter":
    case "NumpadEnter":
    case "Tab": {
      if (event.shiftKey) return false;
      const chosen = rows[active];
      // With no match, Enter sends the text as typed (Claude may know the command).
      if (!chosen) return loading ? take() : false;
      choose(chosen);
      return take();
    }
    case "Escape":
      dismissed = true;
      query = null;
      command = null;
      event.stopPropagation();
      return take();
  }
  return false;
}

function choose(row: Row): void {
  const typed = query;
  if (typed === null) return;
  query = null;
  command = null;
  if (row.kind === "settings") {
    value = value.slice(1 + typed.length);
    openSettings("agents");
    return;
  }
  const next = applyRow(row, value, typed);
  // Ovra does it here (`/model opus` in a new task): the words leave the box.
  const done = row.kind === "arg" && onpick?.(row.command, row.arg) === true;
  const words = row.kind === "arg" ? `/${row.command} ${row.arg}` : "";
  value = done ? next.value.slice(words.length).trimStart() : next.value;
  const caret = done ? 0 : next.caret;
  const box = field;
  queueMicrotask(() => {
    box?.focus();
    box?.setSelectionRange(caret, caret);
    // A command with words to pick goes on to list them.
    if (row.kind === "builtin" && row.builtIn.args) refresh();
  });
}
</script>

{#if open}
  <div
    class="slash-menu"
    id="{id}-menu"
    role="listbox"
    aria-label={command === null ? "Templates and commands" : `Choices for /${command}`}
    data-testid="slash-menu"
    style:left="{spot.left}px"
    style:bottom="{spot.bottom}px"
    style:width="{spot.width}px"
  >
    {#if rows.length === 0}
      <div class="none" role="option" aria-selected="false" aria-disabled="true" data-testid="slash-menu-empty">
        {loading ? "Looking…" : "No matching template or command"}
      </div>
    {/if}
    {#each groups as part (part.key)}
      <div role="group" aria-labelledby={part.group ? `${id}-group-${part.group}` : undefined}>
        {#if part.group}
          <div class="group" id="{id}-group-{part.group}" data-testid="slash-group">
            <span>{GROUP_LABELS[part.group]}</span>
            {#if part.group === "project" && untrusted}
              <span class="note" title="Its commands and skills load once you trust the project">
                <Icon name="shield" small />Loads once you trust it
                <button type="button" class="link" onpointerdown={(event) => event.preventDefault()} onclick={trust}
                  >Trust…</button
                >
              </span>
            {/if}
          </div>
        {/if}
        {#each part.rows as { row, i } (row.key)}
          <div
            id="{id}-option-{i}"
            class="row"
            role="option"
            aria-selected={i === active}
            data-kind={row.kind}
            onpointerdown={(event) => {
              event.preventDefault();
              choose(row);
            }}
            onpointermove={() => (active = i)}
          >
            <Icon
              name={row.kind === "template"
                ? "file"
                : row.kind === "settings"
                  ? "settings"
                  : row.kind === "aside"
                    ? "text"
                    : row.kind === "arg"
                      ? "chevron-right"
                      : "terminal"}
              small
            />
            <span class="text">
              <span class="name">{row.label}</span>
              <span class="detail">{row.detail}</span>
            </span>
          </div>
        {/each}
      </div>
    {/each}
  </div>
{/if}

<style>
  .slash-menu {
    position: fixed;
    z-index: 20;
    max-width: 480px;
    max-height: 360px;
    overflow-y: auto;
    padding: var(--sp-2);
    background: var(--s4);
    border-radius: var(--radius-lg);
    box-shadow: var(--card-shadow);
  }
  .group {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--sp-2) var(--sp-2) var(--sp-1);
    font-size: var(--fs-ui-sm);
    opacity: 0.7;
  }
  [role="group"]:first-child .group {
    padding-top: var(--sp-1);
  }
  .group .note {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
    margin-left: auto;
    white-space: nowrap;
  }
  .group .link {
    padding: 0;
    color: var(--accent);
    background: none;
    border: 0;
    font: inherit;
    cursor: pointer;
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-1) var(--sp-2);
    border-radius: var(--radius);
    cursor: default;
  }
  .row > :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .row[aria-selected="true"] {
    background: var(--sel-focus);
  }
  .none {
    padding: var(--sp-1) var(--sp-2);
    opacity: 0.7;
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    font-weight: 500;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .detail {
    overflow: hidden;
    font-size: var(--fs-ui-sm);
    white-space: nowrap;
    text-overflow: ellipsis;
    opacity: 0.7;
  }
  /* The highlighted row tells its whole story, up to three lines. */
  .row[aria-selected="true"] .detail {
    display: -webkit-box;
    white-space: normal;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
  }
</style>
