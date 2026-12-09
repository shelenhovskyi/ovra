<script lang="ts">
// The @ menu and the chips of one message box (docs/specs/task-context.md).
// The box's textarea stays the parent's: it calls `keydown` first from its
// own handler and `refresh` on input, and this component keeps the typed
// `@query`, the popup above the field and the chips under it.

import { untrack } from "svelte";
import { flip } from "svelte/animate";
import { duration } from "../kit/motion";
import { scrollEnd } from "../kit/scroll-end";
import { filesOut } from "../lib/files-out.svelte";
import type { ContextWhat, ProjectId } from "../lib/protocol";
import { CoreError, type WindowDrop } from "../lib/transport";
import { onLookChange } from "../look/look.svelte";
import { projectFiles } from "../palette/files";
import { rank } from "../palette/fuzzy";
import { recentFiles } from "../palette/recent-files.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { IconName } from "../shell/icons";
import { ICONS } from "../shell/icons";
import { FADE_MS } from "../shell/scheme-fade";
import {
  attachFiles,
  chipThumbnail,
  copyDrop,
  dropZone,
  insidePaths,
  isImageName,
  itemFor,
  nameThumbnail,
  pastedFiles,
  secretLooking,
} from "./attach";
import {
  atQuery,
  contextDrafts,
  contextSuggestions,
  describeItem,
  menuDetail,
  type Suggestion,
  sendAnswerFiles,
  type Target,
  WARNINGS,
} from "./context.svelte";
import FileGroupList from "./FileGroupList.svelte";
import { type GitHubList, githubKey, githubRows, loadGitHub, offersGitHub } from "./github-context";
import { hints } from "./hints.svelte";
import {
  baseOf,
  freeLabel,
  insertToken,
  MARK,
  partsOf,
  pillText,
  removeToken,
  type Token,
  tokenAt,
  tokensIn,
} from "./inline";
import { MessageHistory } from "./message-history";
import QuoteEdit from "./QuoteEdit.svelte";
import {
  type FileGroup,
  fileGroups,
  GROUP_MIN,
  groupLabel,
  isQuoteSized,
  type Quote,
  quoteAuthor,
  quoteLabel,
  quotes,
} from "./quotes.svelte";
import { agentSessions } from "./sessions.svelte";
import { pillName, taskQuery, taskRows } from "./task-context";

let {
  field,
  value = $bindable(),
  project,
  target,
  extra = [],
  id,
  wide = false,
  sent,
}: {
  field: HTMLTextAreaElement | undefined;
  value: string;
  project: ProjectId;
  target: Target;
  /** Offered besides the sources, such as the session's browser page. */
  extra?: Suggestion[];
  /** Prefix of the menu's element ids. */
  id: string;
  /** Takes files dropped anywhere on the page around it (`data-drop-area`, the conversation), not only on its box. */
  wide?: boolean;
  /** The person's earlier messages of this conversation, oldest first: Up in the empty box brings them back. */
  sent?: readonly string[];
} = $props();

const { transport, workspace } = useOvra();
const drafts = contextDrafts(transport);
const chips = $derived(drafts.of(target));
/** The names of the chips that are pills in the text. */
const waiting = $derived(quotes.of(target));
const groups = $derived(fileGroups.of(target));
const inlineLabels = $derived([
  ...chips.filter((chip) => chip.inline).map((chip) => chip.label),
  ...waiting.map((quote) => quote.label),
  ...groups.map((group) => group.label),
]);
/** The pills in the text now. */
const tokens = $derived(tokensIn(value, inlineLabels));
/** Chips shown under the field: those not in the text, and pills that wait for Send anyway. */
const listed = $derived(chips.filter((chip) => !chip.inline || (chip.warning !== null && !chip.confirmed)));

const MAX_ROWS = 8;

/** The typed `@query`, or `#query` for another task. */
let at = $state<{ start: number; query: string; sigil: "@" | "#" } | null>(null);
/** The `@query` the person closed with Escape: it stays text until they type more of it. */
let dismissed = $state<{ start: number; query: string } | null>(null);
let active = $state(0);
let error = $state<string | null>(null);
let files = $state<string[] | null>(null);
/** The project's file list is on its way. */
let loadingFiles = $state(false);
let place = $state({ left: 0, bottom: 0, width: 280 });

function base(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

/** Every file and folder as the menu offers them, folders after their files' names. */
const paths = $derived.by((): Suggestion[] => {
  if (!files) return [];
  const folders = new Set<string>();
  for (const file of files) {
    for (let at = file.indexOf("/"); at > 0; at = file.indexOf("/", at + 1)) folders.add(file.slice(0, at));
  }
  return [
    ...files.map((path) => ({ what: { kind: "file", path } as ContextWhat, label: base(path), detail: path })),
    ...[...folders].map((path) => ({
      what: { kind: "folder", path } as ContextWhat,
      label: `${base(path)}/`,
      detail: `${path}/`,
    })),
  ];
});

/** What the box holds already, so the menu leaves it out. */
const added = $derived(new Set(chips.map((chip) => JSON.stringify(chip.what))));

function asFile(path: string): Suggestion {
  return { what: { kind: "file", path }, label: base(path), detail: path };
}

/**
 * A row of the menu: an item to add (`what`), one read when chosen (`load`:
 * a GitHub issue or check's log), or the entry to the GitHub rows (`github`).
 */
type Row = {
  key: string;
  label: string;
  detail: string;
  icon: IconName;
  what?: ContextWhat;
  load?: () => Promise<ContextWhat>;
  github?: true;
};

/** `@#` lists GitHub's rows instead of the project's. */
const inGitHub = $derived(at?.sigil === "@" && at.query.startsWith("#"));
/** `#` lists the project's tasks. */
const inTasks = $derived(at?.sigil === "#");
const sessions = agentSessions(transport);
$effect(() => {
  if (inTasks) sessions.show(project).catch(() => {});
});
/** What `@#` read; null until asked, `error` when gh could not answer. */
let gh = $state<{ list: GitHubList | null; error: string | null } | null>(null);
/** Counts the reads of GitHub's rows, so only the latest one lands. */
let ghReads = 0;

// Read through the person's gh only once they typed `@#`, again for each menu.
$effect(() => {
  if (inGitHub && gh === null) {
    gh = { list: null, error: null };
    // A menu closed and opened again meanwhile reads anew: an older answer is dropped.
    const read = ++ghReads;
    const mine = () => gh !== null && read === ghReads;
    void loadGitHub(transport, project).then(
      (list) => {
        if (mine()) gh = { list, error: null };
      },
      (err: unknown) => {
        if (mine()) gh = { list: null, error: message(err) };
      },
    );
  }
});
$effect(() => {
  if (at === null) gh = null;
});

const GITHUB_ENTRY: Row = {
  key: "github",
  label: "GitHub issue or failed check",
  detail: "@#",
  icon: "issue",
  github: true,
};

const rows = $derived.by((): Row[] => {
  if (!at) return [];
  if (inTasks) {
    return taskRows(sessions.inProject(project), sessions.roles, sessions.closed, target, at.query, MAX_ROWS + 4)
      .map(
        (t): Row => ({
          key: `task ${t.task}`,
          label: t.label,
          detail: t.detail,
          icon: "agent",
          what: { kind: "task", task: t.task },
        }),
      )
      .filter((row) => row.what && !added.has(JSON.stringify(row.what)))
      .slice(0, MAX_ROWS);
  }
  if (inGitHub) {
    const list = gh?.list;
    if (!list) return [];
    const taken = new Set(chips.map((chip) => githubKey(chip.what)));
    return githubRows(transport, project, list, at.query.slice(1), MAX_ROWS + 4)
      .filter((row) => !taken.has(row.key))
      .slice(0, MAX_ROWS);
  }
  const plain: Row[] = options.map((s) => ({
    key: `${s.what.kind} ${s.detail}`,
    label: s.label,
    detail: s.detail,
    icon: describeItem(s.what).icon,
    what: s.what,
  }));
  return offersGitHub(at.query) && !loadingFiles ? [...plain.slice(0, MAX_ROWS - 1), GITHUB_ENTRY] : plain;
});

/** The menu is waiting for files or GitHub: a key waits too. */
const loading = $derived(
  inTasks ? false : inGitHub ? gh !== null && gh.list === null && gh.error === null : loadingFiles,
);

const options = $derived.by((): Suggestion[] => {
  if (!at) return [];
  const query = at.query;
  const fresh = (s: Suggestion) => !added.has(JSON.stringify(s.what));
  const offered = [...contextSuggestions(), ...extra].filter(fresh);
  const near = rank(offered, (s) => `${s.label} ${s.detail}`, query, 5).map((r) => r.item);
  let found: Suggestion[];
  if (query) found = rank(paths.filter(fresh), (s) => s.detail, query, MAX_ROWS).map((r) => r.item);
  else {
    // Recent files first, then the project's top level, so an empty @ always offers something.
    const recent = recentFiles(project).slice(0, 4).map(asFile);
    const top = paths.filter((s) => !s.detail.slice(0, -1).includes("/"));
    found = [...recent, ...top].filter(fresh);
  }
  const seen = new Set<string>();
  return [...near, ...found]
    .filter((s) => {
      const key = `${s.what.kind} ${s.detail}`;
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    })
    .slice(0, MAX_ROWS);
});

/** The menu shows while an `@query` is typed, with a "No matches" row when nothing fits. */
const open = $derived(at !== null);
/** A chip removed or the menu's answer, for screen readers. */
let said = $state("");

$effect(() => {
  if (at && !inTasks && files === null) {
    files = [];
    loadingFiles = true;
    void projectFiles(transport, project).then(
      (list) => {
        files = list;
        loadingFiles = false;
      },
      () => {
        files = null;
        loadingFiles = false;
      },
    );
  }
});

// The field stays a multi-line textbox (a textarea cannot be a combobox):
// while the menu shows it points at the menu and its active option, and the
// line below says what was picked. aria-expanded is not allowed on a textbox.
$effect(() => {
  const box = field;
  if (!box) return;
  box.setAttribute("aria-autocomplete", "list");
  if (open) {
    box.setAttribute("aria-controls", `${id}-menu`);
    if (rows.length > 0) box.setAttribute("aria-activedescendant", `${id}-option-${active}`);
    else box.removeAttribute("aria-activedescendant");
  } else {
    box.removeAttribute("aria-controls");
    box.removeAttribute("aria-activedescendant");
  }
});

// The menu follows the caret (arrow keys, clicks) and closes when the field loses focus.
$effect(() => {
  const box = field;
  if (!box) return;
  const follow = (event: KeyboardEvent) => {
    if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.code)) refresh();
  };
  // Removing the focused field fires blur while Svelte updates the DOM, where
  // state must not change: close the menu just after.
  const leave = () => {
    queueMicrotask(() => {
      if (at !== null) at = null;
    });
  };
  box.addEventListener("keyup", follow);
  box.addEventListener("blur", leave);
  return () => {
    box.removeEventListener("keyup", follow);
    box.removeEventListener("blur", leave);
  };
});

/** The layer under the field that draws the pills (`inline.ts`); the field's own text stays on top. */
let mirror = $state<HTMLDivElement>();

// The layer lies exactly under the field, with its font, padding and
// wrapping, so each pill's name lands under the same words of the field.
$effect(() => {
  const box = field;
  if (!box) return;
  const layer = document.createElement("div");
  layer.className = "ctx-mirror";
  layer.setAttribute("aria-hidden", "true");
  layer.dataset.testid = "context-pills";
  box.before(layer);
  // A field with its own ground would hide the pills under it: the layer takes the ground,
  // read again when the colours change, once the window's fade has settled.
  const ground = () => {
    box.classList.remove("ctx-over");
    layer.style.backgroundColor = getComputedStyle(box).backgroundColor;
    box.classList.add("ctx-over");
  };
  ground();
  let settle: ReturnType<typeof setTimeout> | undefined;
  const turned = () => {
    clearTimeout(settle);
    settle = setTimeout(ground, FADE_MS + 60);
  };
  const offLook = onLookChange(turned);
  const place = () => {
    const style = getComputedStyle(box);
    for (const key of COPIED) layer.style.setProperty(key, style.getPropertyValue(key));
    const sides = Number.parseFloat(style.borderLeftWidth) + Number.parseFloat(style.borderRightWidth);
    const bar = Math.max(0, box.offsetWidth - box.clientWidth - sides);
    layer.style.paddingRight = `${Number.parseFloat(style.paddingRight) + bar}px`;
    // Where the field is, measured: the layer's containing block may not be the field's offset parent.
    layer.style.left = "0px";
    layer.style.top = "0px";
    const [from, to] = [layer.getBoundingClientRect(), box.getBoundingClientRect()];
    layer.style.left = `${to.left - from.left}px`;
    layer.style.top = `${to.top - from.top}px`;
    layer.style.width = `${box.offsetWidth}px`;
    layer.style.height = `${box.offsetHeight}px`;
    layer.scrollTop = box.scrollTop;
  };
  const scroll = () => {
    layer.scrollTop = box.scrollTop;
  };
  place();
  // Tests' DOM has no ResizeObserver.
  const sizes = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(place);
  sizes?.observe(box);
  // Lines added around the field (a note, a chip, a question's text above it) move it inside
  // the layer's containing block: every box between the two grows when that happens.
  const block = layer.offsetParent;
  for (let at = box.parentElement; at && at !== block; at = at.parentElement) sizes?.observe(at);
  if (block) sizes?.observe(block);
  box.addEventListener("scroll", scroll);
  placeLayer = place;
  mirror = layer;
  return () => {
    sizes?.disconnect();
    offLook();
    clearTimeout(settle);
    box.removeEventListener("scroll", scroll);
    box.classList.remove("ctx-over");
    layer.remove();
    placeLayer = () => {};
    mirror = undefined;
  };
});

/** Lines the layer up with the field again. */
let placeLayer = () => {};

/** What the layer copies from the field, so their text lines up. */
const COPIED = [
  "font-family",
  "font-size",
  "font-weight",
  "font-style",
  "line-height",
  "letter-spacing",
  "word-spacing",
  "tab-size",
  "text-indent",
  "text-transform",
  "padding-top",
  "padding-bottom",
  "padding-left",
  "border-top-width",
  "border-bottom-width",
  "border-left-width",
  "border-right-width",
  "border-top-left-radius",
  "border-top-right-radius",
  "border-bottom-left-radius",
  "border-bottom-right-radius",
  "box-sizing",
];

/** The icon of a pill's kind, as `Icon.svelte` draws it; its ink is what the pill's insets measure. */
function glyph(name: "file" | "directory" | "quote" | "file-stack" | "agent"): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.innerHTML = ICONS[name];
  return svg;
}

// Draws the text again, transparent, with each pill's name on a tinted
// ground and its picture or icon on the em space before it.
$effect(() => {
  const layer = mirror;
  if (!layer) return;
  const parts = partsOf(value, inlineLabels);
  const nodes: Node[] = [];
  for (const part of parts) {
    if ("text" in part) {
      nodes.push(document.createTextNode(part.text));
      continue;
    }
    const chip = chips.find((c) => c.inline && c.label === part.token.label);
    const pill = document.createElement("span");
    pill.className = "pill";
    pill.dataset.label = part.token.label;
    const slot = document.createElement("span");
    slot.className = "slot";
    slot.textContent = MARK;
    const thumb = chip ? chipThumbnail(project, chip.what) : undefined;
    if (thumb) {
      const img = document.createElement("img");
      img.src = thumb;
      img.alt = "";
      slot.append(img);
    } else {
      const quoted = !chip && waiting.some((q) => q.label === part.token.label);
      const grouped = !chip && groups.some((g) => g.label === part.token.label);
      slot.append(
        glyph(
          quoted
            ? "quote"
            : grouped
              ? "file-stack"
              : chip?.what.kind === "folder"
                ? "directory"
                : chip?.what.kind === "task"
                  ? "agent"
                  : "file",
        ),
      );
      if (quoted) pill.classList.add("quote");
      if (grouped) pill.classList.add("group");
    }
    // The run as the field has it (joiner, no-break spaces), so both wrap alike.
    pill.append(slot, value.slice(part.token.start + MARK.length, part.token.end));
    nodes.push(pill);
  }
  // A last line break shows as a line only with something after it, as in the field.
  nodes.push(document.createTextNode("\u200b"));
  layer.replaceChildren(...nodes);
  // After the DOM's update: the chips and notes around the field may have moved it.
  void listed.length;
  void error;
  void copiedNote;
  queueMicrotask(placeLayer);
  // A pill that moved or went is no longer under the pointer.
  peek = null;
});

/** The pill under the pointer, shown large above the field. */
/** The words in the peek, and whether they run past its height. */
let peekWords = $state<HTMLSpanElement>();
let peekCut = $state(false);
$effect(() => {
  const words = peekWords;
  void peek?.words;
  peekCut = words !== undefined && words.scrollHeight > words.clientHeight + 1;
});
let peek = $state<{
  label: string;
  title: string;
  thumb: string | undefined;
  words?: string;
  left: number;
  bottom: number;
} | null>(null);

// The field lies over the pills, so the pointer's place says which one it is on.
$effect(() => {
  const box = field;
  const layer = mirror;
  if (!box || !layer) return;
  const move = (event: PointerEvent) => {
    const hit = [...layer.querySelectorAll<HTMLElement>(".pill")].find((pill) =>
      [...pill.getClientRects()].some(
        (r) =>
          event.clientX >= r.left && event.clientX <= r.right && event.clientY >= r.top && event.clientY <= r.bottom,
      ),
    );
    const chip = hit ? chips.find((c) => c.inline && c.label === hit.dataset.label) : undefined;
    const quote = hit && !chip ? waiting.find((q) => q.label === hit.dataset.label) : undefined;
    const group = hit && !chip ? groups.find((g) => g.label === hit.dataset.label) : undefined;
    if (hit && group) {
      if (peek?.label === group.label) return;
      const rect = hit.getBoundingClientRect();
      peek = {
        label: group.label,
        title: group.label,
        thumb: undefined,
        words: membersOf(group)
          .map((c) => baseOf(c.title))
          .join("\n"),
        left: rect.left,
        bottom: window.innerHeight - rect.top + 6,
      };
      return;
    }
    if (hit && quote) {
      if (peek?.label === quote.label) return;
      const rect = hit.getBoundingClientRect();
      peek = {
        label: quote.label,
        title: quote.from ?? "Pasted text",
        thumb: undefined,
        words: quote.text.trim(),
        left: rect.left,
        bottom: window.innerHeight - rect.top + 6,
      };
      return;
    }
    if (!hit || !chip) {
      if (peek) peek = null;
      return;
    }
    if (peek?.label === chip.label) return;
    const rect = hit.getBoundingClientRect();
    peek = {
      label: chip.label,
      // A copy in the attachments folder by its own name; a project file by its path.
      title: chip.title.startsWith(".ovra-attachments/") ? baseOf(chip.title) : chip.title,
      thumb: chipThumbnail(project, chip.what),
      left: rect.left,
      bottom: window.innerHeight - rect.top + 6,
    };
  };
  const leave = () => {
    peek = null;
  };
  // A press on a quote's pill opens its words.
  const press = (event: MouseEvent) => {
    const hit = [...layer.querySelectorAll<HTMLElement>(".pill.quote, .pill.group")].find((pill) =>
      [...pill.getClientRects()].some(
        (r) =>
          event.clientX >= r.left && event.clientX <= r.right && event.clientY >= r.top && event.clientY <= r.bottom,
      ),
    );
    if (!hit) return;
    const rect = hit.getBoundingClientRect();
    const quote = waiting.find((q) => q.label === hit.dataset.label);
    const group = groups.find((g) => g.label === hit.dataset.label);
    peek = null;
    if (quote) editing = { quote, left: rect.left, bottom: window.innerHeight - rect.top + 6 };
    else if (group) listing = { label: group.label, left: rect.left, bottom: window.innerHeight - rect.top + 6 };
  };
  box.addEventListener("pointermove", move);
  box.addEventListener("pointerleave", leave);
  box.addEventListener("click", press);
  return () => {
    box.removeEventListener("pointermove", move);
    box.removeEventListener("pointerleave", leave);
    box.removeEventListener("click", press);
  };
});

/** Files are dragged over the box. */
let fileOver = $state(false);

// Files dropped on the box or pasted into the field become chips (src/agents/attach.ts).
$effect(() => {
  const input = field;
  const form = input?.closest("form") ?? input;
  const box = (wide ? input?.closest<HTMLElement>("[data-drop-area]") : null) ?? form;
  if (!input || !box || !form) return;
  const off = dropZone(box, transport, {
    over: (on) => {
      fileOver = on;
      box.toggleAttribute("data-file-over", on);
      form.toggleAttribute("data-file-over", on);
    },
    window: (drop) => void addDrop(drop),
    rows: (paths) =>
      void addPaths(async () => {
        rootOf();
        return paths;
      }),
    files: (files) => void addFiles(files),
  });
  const paste = (event: ClipboardEvent) => {
    // Files Copy put on the clipboard in Ovra: the project's own files, as dropped rows are.
    const own = filesOut.pastable(project);
    if (own) {
      event.preventDefault();
      void addPaths(async () => {
        rootOf();
        return own;
      });
      return;
    }
    const files = pastedFiles(event.clipboardData);
    if (files.length > 0) {
      event.preventDefault();
      void addFiles(files);
      return;
    }
    const words = event.clipboardData?.getData("text/plain") ?? "";
    if (!isQuoteSized(words)) return;
    event.preventDefault();
    addQuote(words);
  };
  input.addEventListener("paste", paste);
  return () => {
    off();
    box.removeAttribute("data-file-over");
    form.removeAttribute("data-file-over");
    input.removeEventListener("paste", paste);
  };
});

function rootOf(): string {
  const open = workspace.project;
  if (open?.id !== project) throw new Error("Open the task's project to add files to it.");
  return open.root;
}

function message(err: unknown): string {
  return err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err);
}

/**
 * Files from outside the project whose names look like secrets, waiting for
 * Copy anyway. `others` counts the files of the same drop that wait with
 * them: a drop is copied as one.
 */
let pendingCopy = $state<{ names: string[]; others: number; copy: () => Promise<string[]> } | null>(null);
/** A file was just copied into the attachments folder for the first time: say why it is there. */
let copiedNote = $state(false);

function addDrop(drop: WindowDrop): Promise<void> {
  let inside: string[] | null;
  try {
    inside = insidePaths(rootOf(), drop);
  } catch (err) {
    error = message(err);
    return Promise.resolve();
  }
  if (inside) {
    const paths = inside;
    return addPaths(async () => paths);
  }
  return copyChecked(drop.paths, () => copyDrop(transport, project, drop));
}

/** Pasted files are copied one by one: the safe ones go in at once, only the rest wait. */
async function addFiles(files: File[]): Promise<void> {
  const name = (file: File) => file.name || "pasted";
  const risky = await riskyNames(files.map(name));
  if (risky === null) return;
  const safe = files.filter((file) => !risky.includes(name(file)));
  const held = files.filter((file) => risky.includes(name(file)));
  if (safe.length > 0) await addCopies(() => attachFiles(transport, project, safe));
  if (held.length > 0)
    pendingCopy = { names: held.map(name), others: 0, copy: () => attachFiles(transport, project, held) };
}

/** Copies a drop into the project, after Copy anyway when a name looks like a secret: a copy is there for every agent. */
async function copyChecked(names: string[], copy: () => Promise<string[]>): Promise<void> {
  const risky = await riskyNames(names);
  if (risky === null) return;
  if (risky.length > 0) {
    pendingCopy = { names: risky, others: names.length - risky.length, copy };
    return;
  }
  await addCopies(copy);
}

/** The names that look like secrets; null when the check failed (and says so). */
async function riskyNames(names: string[]): Promise<string[] | null> {
  error = null;
  pendingCopy = null;
  try {
    return await secretLooking(transport, project, names);
  } catch (err) {
    error = message(err);
    return null;
  }
}

/** Adds copies as chips; the first time, says why the attachments folder is in the project. */
async function addCopies(copy: () => Promise<string[]>): Promise<void> {
  await addPaths(async () => {
    const paths = await copy();
    if (paths.length > 0 && !hints.has("attached")) {
      copiedNote = true;
      hints.mark("attached");
    }
    return paths;
  });
}

function copyAnyway(): void {
  const waiting = pendingCopy;
  pendingCopy = null;
  if (waiting) void addCopies(waiting.copy);
}

/** "Copy .env anyway" for one name; "Copy them anyway" for several or a whole drop. */
function askNames(ask: { names: string[]; others: number }): string {
  return ask.names.length === 1 && ask.others === 0 ? (ask.names[0] ?? "") : "them";
}

/** Where a new pill goes: the caret while the field has focus, else the end of the text. */
function insertionPoint(): number {
  const box = field;
  return box && document.activeElement === box ? (box.selectionStart ?? value.length) : value.length;
}

/** Puts `label`'s pill into the text at `caret`; where the caret is after it. */
function putToken(caret: number, label: string): number {
  const next = insertToken(value, Math.min(caret, value.length), label, tokens);
  value = next.text;
  queueMicrotask(() => field?.setSelectionRange(next.caret, next.caret));
  return next.caret;
}

/** Adds the project paths `get` resolves to as chips, each a pill at the caret; says what failed. */
async function addPaths(get: () => Promise<string[]>): Promise<void> {
  error = null;
  let caret = insertionPoint();
  try {
    const paths = await get();
    const added = [];
    for (const path of paths) {
      const chip = await drafts.add(project, target, await itemFor(transport, project, path), true);
      if (chip) {
        added.push(chip);
        if (chip.what.kind === "image" || chip.what.kind === "file") nameThumbnail(project, chip.what.path, chip.label);
      }
    }
    if (added.length >= GROUP_MIN) {
      // Many at once stand in the sentence as one pill (quotes.svelte.ts).
      const label = groupLabel(added.length, inlineLabels);
      fileGroups.set(target, [...groups, { label, keys: added.map((c) => c.key) }]);
      caret = putToken(caret, label);
    } else {
      for (const chip of added) caret = putToken(caret, chip.label);
    }
    if (paths.length > 0) said = `Added ${paths.map((p) => p.slice(p.lastIndexOf("/") + 1)).join(", ")}`;
  } catch (err) {
    error = message(err);
  }
  field?.focus();
}

/**
 * For a box whose words go where files cannot (an answer on the task's
 * board): sends its files to `session` as a message of their own, queued
 * behind a running turn, and empties the box's chips.
 */
/** Whether the box holds files to send with its words. */
export function hasFiles(): boolean {
  return drafts.items(target).length > 0;
}

/** Sends `text` with the box's files to `session` as a message, when it holds files (`sendAnswerFiles`). */
export function sendWithFiles(session: string, text: string): Promise<boolean> {
  return sendAnswerFiles(transport, target, session, text);
}

/** Reads the `@query` at the caret; the parent calls it on input and caret moves. */
export function refresh(): void {
  // A pill whose name was typed over or cut out takes its chip with it.
  const kept = groups.filter((g) => tokens.some((token) => token.label === g.label));
  if (kept.length !== groups.length) fileGroups.set(target, kept);
  const held = new Set(kept.flatMap((g) => g.keys));
  for (const chip of chips) {
    if (chip.inline && !held.has(chip.key) && !tokens.some((token) => token.label === chip.label))
      drafts.remove(target, chip.key);
  }
  const box = field;
  const caret = box?.selectionStart ?? value.length;
  const typedAt = box ? atQuery(value, caret) : null;
  const typedHash = box && !typedAt ? taskQuery(value, caret) : null;
  const found = typedAt
    ? { ...typedAt, sigil: "@" as const }
    : typedHash
      ? { ...typedHash, sigil: "#" as const }
      : null;
  if (found && found.start === dismissed?.start && found.query === dismissed.query) {
    at = null;
    return;
  }
  // Moving away from the closed `@query`, or typing more of it, opens the menu again.
  if (dismissed !== null) dismissed = null;
  if (found?.start !== at?.start || found?.query !== at?.query || found?.sigil !== at?.sigil) active = 0;
  at = found;
  if (found && box) {
    const rect = box.getBoundingClientRect();
    place = { left: rect.left, bottom: window.innerHeight - rect.top + 4, width: Math.max(rect.width, 240) };
  }
}

/** A part of the screen the person picks becomes an image chip, as a pasted screenshot does (the camera button). */
export async function capture(): Promise<void> {
  error = null;
  try {
    const shot = await transport.captureScreen?.();
    if (shot) await addFiles([shot]);
  } catch (err) {
    error = message(err);
  }
}

/** Opens the menu as if the person typed `@` at the caret (the @ button). */
export function start(): void {
  const box = field;
  if (!box) return;
  const caret = box.selectionStart ?? value.length;
  const gap = caret > 0 && !/\s/.test(value[caret - 1] ?? "") ? " " : "";
  value = `${value.slice(0, caret)}${gap}@${value.slice(caret)}`;
  box.focus();
  const next = caret + gap.length + 1;
  queueMicrotask(() => {
    box.setSelectionRange(next, next);
    refresh();
  });
}

const history = new MessageHistory();

/** Handles the menu's keys, the history's Up and Down and Backspace in an empty box; true when it took the key. */
export function keydown(event: KeyboardEvent): boolean {
  if (event.isComposing) return false;
  if (open && at && !event.ctrlKey && !event.metaKey && !event.altKey) {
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
        // While files load, a key waits for them; with no match, Enter sends
        // the message as typed and Tab moves on.
        if (!chosen) return loading ? take() : false;
        choose(chosen);
        return take();
      }
      case "Escape":
        dismissed = { start: at.start, query: at.query };
        at = null;
        event.stopPropagation();
        return take();
    }
  }
  if (sent && field && listed.length === 0) {
    const back = history.key(event, value, field.selectionStart, field.selectionEnd, sent);
    if (back !== null) {
      event.preventDefault();
      value = back;
      queueMicrotask(() => field?.setSelectionRange(back.length, back.length));
      return true;
    }
  }
  if (
    (event.code === "Backspace" || event.code === "Delete") &&
    field &&
    !event.altKey &&
    !event.metaKey &&
    !event.ctrlKey
  ) {
    // A pill goes out whole, with its chip.
    const [from, to] = [field.selectionStart, field.selectionEnd];
    const token = from === to ? tokenAt(tokens, from, event.code === "Delete") : undefined;
    if (token) {
      event.preventDefault();
      dropToken(token);
      return true;
    }
  }
  if (event.code === "Backspace" && value === "" && listed.length > 0) {
    // A held Backspace stops at the chips: one press takes one out.
    event.preventDefault();
    if (event.repeat) return true;
    const last = listed.at(-1);
    if (last) removeChip(last.key, last.label);
    return true;
  }
  return false;
}

/** Takes `token` out of the text and its chip out of the box. */
function dropToken(token: Token): void {
  const next = removeToken(value, token);
  value = next.text;
  queueMicrotask(() => field?.setSelectionRange(next.caret, next.caret));
  const chip = chips.find((c) => c.inline && c.label === token.label);
  const group = groups.find((g) => g.label === token.label);
  if (chip) removeChip(chip.key, chip.label);
  else if (group) {
    for (const key of group.keys) drafts.remove(target, key);
    fileGroups.set(
      target,
      groups.filter((g) => g.label !== group.label),
    );
    said = `Removed ${group.label}`;
  } else if (waiting.some((q) => q.label === token.label)) {
    quotes.set(
      target,
      waiting.filter((q) => q.label !== token.label),
    );
    said = `Removed ${token.label}`;
  }
}

/** Long words pasted from another app go in at the caret as one quote pill, over any selection. */
function addQuote(words: string): void {
  const box = field;
  let caret = insertionPoint();
  if (box && document.activeElement === box && box.selectionEnd > box.selectionStart) {
    value = value.slice(0, box.selectionStart) + value.slice(box.selectionEnd);
    caret = box.selectionStart;
  }
  const from = quoteAuthor(words);
  const text = words.replace(/\r\n?/g, "\n").trim();
  const label = quoteLabel({ from, text }, inlineLabels);
  quotes.set(target, [...waiting, { label, from, text }]);
  putToken(caret, label);
  said = `Added ${label}`;
}

/** The chips of `group` still in the box. */
function membersOf(group: FileGroup): typeof chips {
  return chips.filter((c) => group.keys.includes(c.key));
}

/** The group pill whose files are listed, under it. */
let listing = $state<{ label: string; left: number; bottom: number } | null>(null);
const groupOpen = $derived(listing ? groups.find((g) => g.label === listing?.label) : undefined);

/** Takes one file out of `group`; its pill says the new count. */
function dropFromGroup(group: FileGroup, key: string): void {
  drafts.remove(target, key);
  const keys = group.keys.filter((k) => k !== key);
  const token = tokens.find((t) => t.label === group.label);
  if (keys.length === 0) {
    if (token) value = removeToken(value, token).text;
    fileGroups.set(
      target,
      groups.filter((g) => g.label !== group.label),
    );
    listing = null;
    return;
  }
  const label = groupLabel(
    keys.length,
    inlineLabels.filter((l) => l !== group.label),
  );
  if (token && label !== group.label) value = value.slice(0, token.start) + pillText(label) + value.slice(token.end);
  fileGroups.set(
    target,
    groups.map((g) => (g.label === group.label ? { label, keys } : g)),
  );
  if (listing) listing = { ...listing, label };
}

/** The quote whose words are open for a change, under its pill. */
let editing = $state<{ quote: Quote; left: number; bottom: number } | null>(null);

/** Keeps `next` for `old`: a new name or line count renames its pill in the text. */
function changeQuote(old: Quote, next: { from: string | null; text: string }): void {
  const others = inlineLabels.filter((l) => l !== old.label);
  const label = quoteLabel(next, others);
  const token = tokens.find((t) => t.label === old.label);
  if (token && label !== old.label) {
    value = value.slice(0, token.start) + pillText(label) + value.slice(token.end);
  }
  quotes.set(
    target,
    waiting.map((q) => (q.label === old.label ? { label, ...next } : q)),
  );
  editing = null;
  field?.focus();
}

/** Puts `text` (the quote's words as last edited) back into the text as plain words, in place of its pill. */
function unquote(old: Quote, text: string): void {
  const token = tokens.find((t) => t.label === old.label);
  if (token) value = value.slice(0, token.start) + text + value.slice(token.end);
  quotes.set(
    target,
    waiting.filter((q) => q.label !== old.label),
  );
  editing = null;
  field?.focus();
}

// A sent (emptied) box lets its quotes and file groups go.
$effect(() => {
  if (value !== "") return;
  if (untrack(() => waiting.length) > 0) quotes.set(target, []);
  if (untrack(() => groups.length) > 0) fileGroups.set(target, []);
});

function removeChip(key: string, label: string): void {
  const chip = chips.find((c) => c.key === key);
  const token = chip?.inline ? tokens.find((t) => t.label === chip.label) : undefined;
  if (token) {
    const next = removeToken(value, token);
    value = next.text;
  }
  drafts.remove(target, key);
  said = `Removed ${label}`;
  field?.focus();
}

function sendAnyway(key: string): void {
  drafts.confirm(target, key);
  field?.focus();
}

/** Adds the chosen item as a chip; its name takes the typed `@query`'s place, so the sentence still reads. */
function choose(option: Row): void {
  const typed = at;
  if (!typed) return;
  const rest = value.slice(typed.start + 1 + typed.query.length);
  if (option.github) {
    // The entry types `@#` for the person: the menu stays open on GitHub's rows.
    value = `${value.slice(0, typed.start)}@#${rest}`;
    const caret = typed.start + 2;
    queueMicrotask(() => {
      field?.setSelectionRange(caret, caret);
      refresh();
    });
    return;
  }
  const picked = option.what;
  const load = option.load;
  // An item goes in as a pill; an issue or log read when chosen stays words.
  // A task's chip is named by its title, which only the menu knows.
  const shown =
    picked?.kind === "task" ? { label: pillName(option.label), title: option.label, icon: option.icon } : undefined;
  const label = picked
    ? freeLabel(
        (shown ?? describeItem(picked)).label,
        chips.map((chip) => chip.label),
      )
    : option.label;
  const name = picked ? `${pillText(label)} ` : /^\s/.test(rest) ? option.label : `${option.label} `;
  value = value.slice(0, typed.start) + name + (picked && rest.startsWith(" ") ? rest.slice(1) : rest);
  at = null;
  error = null;
  const box = field;
  const caret = typed.start + name.length;
  queueMicrotask(() => box?.setSelectionRange(caret, caret));
  if (load) said = `Reading ${option.label}…`;
  // A picked image goes as one when it is small enough, like a dropped one.
  const what =
    picked?.kind === "file" && isImageName(picked.path)
      ? itemFor(transport, project, picked.path)
      : picked && Promise.resolve(picked);
  const added = what
    ? what.then((item) => drafts.add(project, target, item, true, shown))
    : load
      ? load().then((read) => drafts.add(project, target, read))
      : null;
  added?.then(
    () => (said = `Added ${option.label}`),
    (err: unknown) => {
      error = message(err);
      // An issue or log that could not be read leaves no chip: the typed
      // `@#query` comes back, so "Fix #12" is not sent without the issue.
      if (load && value.slice(typed.start, caret) === name) {
        value = `${value.slice(0, typed.start)}@${typed.query}${value.slice(caret)}`;
      }
    },
  );
}
</script>

{#if open}
  <ul
    class="at-menu"
    {@attach scrollEnd}
    id="{id}-menu"
    role="listbox"
    aria-label="Add context"
    data-testid="context-menu"
    style:left="{place.left}px"
    style:bottom="{place.bottom}px"
    style:width="{place.width}px"
  >
    {#if rows.length === 0}
      <li class="none" role="option" aria-selected="false" aria-disabled="true" data-testid="context-menu-empty">
        {#if inGitHub}
          {loading ? "Reading GitHub…" : (gh?.error ?? "No open issues or failed checks")}
        {:else}
          {loading ? "Looking…" : "No matches"}
        {/if}
      </li>
    {/if}
    {#each rows as option, i (option.key)}
      {@const detail = menuDetail(option)}
      <li
        id="{id}-option-{i}"
        role="option"
        aria-selected={i === active}
        onpointerdown={(event) => {
          event.preventDefault();
          choose(option);
        }}
        onpointermove={() => (active = i)}
        title={option.detail.includes(option.label) ? option.detail : `${option.label} (${option.detail})`}
      >
        <Icon name={option.icon} small />
        <span class="name">{option.label}</span>
        {#if detail}<span class="detail"><bdi>{detail}</bdi></span>{/if}
      </li>
    {/each}
  </ul>
{/if}
{#if peek}
  <div
    class="ctx-peek"
    class:image={peek.thumb !== undefined}
    data-testid="context-peek"
    class:long={peek.words !== undefined}
    style:left="{peek.left}px"
    style:bottom="{peek.bottom}px"
    style:--peek-left="{peek.left}px"
    style:--peek-bottom="{peek.bottom}px"
  >
    {#if peek.thumb}<img src={peek.thumb} alt="" />{/if}
    <span>{peek.title}</span>
    {#if peek.words}<span class="words" class:cut={peekCut} bind:this={peekWords}>{peek.words}</span>{/if}
  </div>
{/if}
{#if listing && groupOpen}
  {@const group = groupOpen}
  <FileGroupList
    label={group.label}
    files={membersOf(group).map((c) => ({ key: c.key, name: baseOf(c.title) }))}
    left={listing.left}
    bottom={listing.bottom}
    onremove={(key) => dropFromGroup(group, key)}
    onclose={() => {
      listing = null;
      field?.focus();
    }}
  />
{/if}
{#if editing}
  {@const shown = editing}
  <QuoteEdit
    quote={shown.quote}
    left={shown.left}
    bottom={shown.bottom}
    onsave={(next) => changeQuote(shown.quote, next)}
    onunquote={(text) => unquote(shown.quote, text)}
    onclose={() => {
      editing = null;
      field?.focus();
    }}
  />
{/if}
{#if fileOver}
  <p class="ctx-drop" data-testid="context-drop">Drop to add to the message</p>
{/if}
{#if pendingCopy}
  {@const them = askNames(pendingCopy)}
  <p class="ctx-ask" role="alert" data-testid="context-copy-ask">
    <span
      >{pendingCopy.names.join(", ")} may hold secrets. A copy in the project can be read by every agent.{#if pendingCopy.others > 0}
        The drop goes in as one, so skipping leaves out its {pendingCopy.others} other {pendingCopy.others === 1
          ? "file"
          : "files"} too.{/if}</span
    >
    <button type="button" class="include" onclick={copyAnyway}>Copy {them} anyway</button>
    <button type="button" onclick={() => (pendingCopy = null)}>Skip {them}</button>
  </p>
{/if}
{#if listed.length > 0}
  <ul class="ctx-chips" aria-label="Context sent with the message">
    {#each listed as chip (chip.key)}
      {@const waits = chip.warning !== null && !chip.confirmed}
      {@const included = chip.warning !== null && chip.confirmed}
      {@const thumb = chipThumbnail(project, chip.what)}
      <li
        animate:flip={{ duration: duration("--dur-2") }}
        class="ctx-chip"
        class:waits
        class:included
        class:image={thumb !== undefined}
        data-testid="context-chip"
        title={included ? `${chip.title}\nSent anyway` : chip.title}
      >
        {#if thumb}
          <img class="thumb" src={thumb} alt="" data-testid="context-thumb" />
        {:else}
          <Icon name={chip.icon} small />
        {/if}
        <span class="label">{chip.label}</span>
        {#if waits && chip.warning}
          <span class="why">{WARNINGS[chip.warning]}</span>
          <button
            type="button"
            class="include"
            aria-label="Send {chip.label} anyway"
            onclick={() => sendAnyway(chip.key)}>Send anyway</button
          >
        {/if}
        <button type="button" class="remove" aria-label="Remove {chip.label}" onclick={() => removeChip(chip.key, chip.label)}
          ><Icon name="close" small /></button
        >
      </li>
    {/each}
  </ul>
{/if}
{#if copiedNote && chips.some((chip) => chip.title.startsWith(".ovra-attachments/"))}
  <p class="ctx-note" data-testid="context-copied-note">
    Copied into the project's .ovra-attachments folder so the agent can read it. Git ignores the folder.
  </p>
{/if}
{#if error}
  <p class="ctx-error" role="alert">{error}</p>
{/if}
<span class="ctx-said" aria-live="polite">{said}</span>

<style>
  .at-menu {
    position: fixed;
    z-index: 20;
    max-width: 420px;
    max-height: 320px;
    overflow-y: auto;
    margin: 0;
    padding: var(--sp-2) var(--sp-2) calc(var(--sp-2) + var(--end-room, 0px));
    list-style: none;
    background: var(--s4);
    border-radius: var(--radius-lg);
    box-shadow: var(--card-shadow);
  }
  .at-menu li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-1) var(--sp-2);
    border-radius: var(--radius);
    cursor: pointer;
  }
  .at-menu li[aria-selected="true"] {
    background: var(--sel-focus);
  }
  .at-menu li.none {
    opacity: 0.7;
  }
  .at-menu .name {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    font-weight: 500;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .at-menu .detail {
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-ui-sm);
    white-space: nowrap;
    text-overflow: ellipsis;
    direction: rtl;
    text-align: left;
    opacity: 0.7;
  }
  /* The pills' layer under the field (made in the script, so global). */
  :global(.ctx-mirror) {
    position: absolute;
    z-index: 0;
    overflow: hidden;
    margin: 0;
    color: transparent;
    white-space: pre-wrap;
    overflow-wrap: break-word;
    border-style: solid;
    border-color: transparent;
    pointer-events: none;
  }
  /* The class twice outweighs a field's own scoped ground (`.field` in a component). */
  :global(textarea.ctx-over.ctx-over) {
    position: relative;
    z-index: 1;
    background: transparent;
  }
  /* A tint of the text's own colour reads as a pill on every field and theme. The ground
     reaches past the name by padding that a negative margin gives back, so the text stays
     where the field draws it; the em space before the name holds the icon (inline.ts).
     In em, as the icon: the spaces around the pill are the field's font's too. */
  :global(.ctx-mirror .pill) {
    padding: 0.13em 0.2em 0.13em 0.14em;
    margin: 0 -0.2em 0 -0.14em;
    background: color-mix(in srgb, var(--text) 11%, transparent);
    border-radius: 5px;
    -webkit-box-decoration-break: clone;
    box-decoration-break: clone;
  }
  :global(.ctx-mirror .slot) {
    position: relative;
  }
  /* The icon's ink starts a quarter of the em space in, so it sits as far from the
     ground's start as from the name (tests/e2e/insets.ts, crampedPills). */
  :global(.ctx-mirror .slot img),
  :global(.ctx-mirror .slot svg) {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
  }
  /* Someone else's words: the accent tells a quote from a file at a glance. */
  :global(.ctx-mirror .pill.quote .slot svg) {
    stroke: var(--accent);
  }
  :global(.ctx-mirror .slot img) {
    left: 0.15em;
    width: 0.6em;
    height: 0.6em;
    object-fit: cover;
    border-radius: 2px;
  }
  :global(.ctx-mirror .slot svg) {
    left: 0.02em;
    width: 0.8em;
    height: 0.8em;
    fill: none;
    stroke: var(--text-2);
    stroke-width: 2.25;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .ctx-peek {
    position: fixed;
    z-index: 21;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    max-width: 320px;
    padding: var(--sp-1) var(--sp-2);
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
    background: var(--s4);
    border-radius: var(--radius-lg);
    box-shadow: var(--card-shadow);
    pointer-events: none;
    overflow-wrap: anywhere;
  }
  /* A quote's words, as many lines as fit a glance. */
  /* Words get the reading width and the height above the pill; what still
     does not fit fades out, and a press on the pill opens them all. */
  .ctx-peek.long {
    max-width: min(560px, calc(100vw - var(--peek-left) - var(--sp-2)));
    max-height: calc(100vh - var(--peek-bottom) - var(--sp-3));
  }
  .ctx-peek .words {
    flex: 0 1 auto;
    min-height: 0;
    overflow: hidden;
    color: var(--text);
    white-space: pre-wrap;
  }
  .ctx-peek .words.cut {
    mask-image: linear-gradient(to bottom, #000 calc(100% - 3em), transparent);
  }
  .ctx-peek.image {
    width: 260px;
    padding: var(--sp-1);
  }
  .ctx-peek img {
    width: 100%;
    max-height: 200px;
    object-fit: contain;
    border-radius: var(--radius);
    background: var(--s3);
  }
  .ctx-chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  /* A new chip grows in from 90 %; when one goes, the others close the gap (flip). */
  @keyframes chip-in {
    from {
      opacity: 0;
      transform: scale(0.9);
    }
  }
  .ctx-chip {
    animation: chip-in var(--dur-2) var(--ease-out);
    transform-origin: left center;
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    max-width: 100%;
    height: var(--ctl-sm);
    padding: 0 2px 0 var(--sp-2);
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
    background: var(--s3);
    border-radius: var(--r-control);
  }
  .ctx-chip.image {
    height: 40px;
    padding-left: var(--sp-1);
  }
  .ctx-chip .thumb {
    width: 34px;
    height: 34px;
    object-fit: cover;
    border-radius: calc(var(--radius) - 1px);
    background: var(--s4);
  }
  .ctx-chip .label {
    min-width: 0;
    max-width: 24ch;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    color: var(--text);
  }
  .ctx-chip.waits {
    box-shadow: inset 0 0 0 1px var(--warn);
  }
  .ctx-chip.included {
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .ctx-chip .why {
    color: var(--warn);
    white-space: nowrap;
  }
  .ctx-chip button {
    color: inherit;
    background: transparent;
    border: 0;
    border-radius: var(--radius);
    height: 20px;
    padding: 0 var(--sp-1);
    font-size: var(--fs-ui-sm);
  }
  .ctx-chip button:hover {
    background: var(--s4);
  }
  .ctx-chip .include {
    font-weight: 500;
    color: var(--warn);
  }
  .ctx-chip .remove {
    display: inline-flex;
    align-items: center;
    opacity: 0.7;
  }
  .ctx-chip .remove:hover {
    opacity: 1;
  }
  .ctx-said {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .ctx-ask {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    margin: 0;
    font-size: var(--fs-ui-sm);
    color: var(--warn);
  }
  .ctx-ask button {
    height: 22px;
    padding: 0 var(--sp-2);
    font-size: var(--fs-ui-sm);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--radius);
  }
  .ctx-ask .include {
    color: var(--warn);
  }
  .ctx-drop {
    margin: 0;
    font-size: var(--fs-ui-sm);
    color: var(--accent);
  }
  :global(form[data-file-over]) {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  /* Files over the conversation: the whole page says it takes them; they land in the box. */
  :global([data-drop-area][data-file-over])::after {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 5;
    pointer-events: none;
    border-radius: inherit;
    background: color-mix(in srgb, var(--accent) 8%, transparent);
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .ctx-note {
    margin: 0;
    font-size: var(--fs-ui-sm);
    color: var(--text-2);
  }
  .ctx-error {
    margin: 0;
    font-size: var(--fs-ui-sm);
    color: var(--warn);
  }
</style>
