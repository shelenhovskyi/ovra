// What the person adds to a task or reply with `@` (docs/specs/task-context.md).
// Other areas offer what applies now (`registerContextSource`: the editor's
// selection and problems, the terminal's output) and hand one item over with
// `askAgent`; the Agents panel keeps the chips per box, has the core check
// each one as it is added and sends them with the message.

import { SvelteMap } from "svelte/reactivity";
import type { ContextItem, ContextWarning, ContextWhat, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { IconName } from "../shell/icons";
import { freeLabel, shortLabel } from "./inline";

/** Something the @ menu offers. */
export type Suggestion = { what: ContextWhat; label: string; detail: string };

/** An added item as its chip shows it. */
export type Chip = {
  key: string;
  what: ContextWhat;
  label: string;
  /** The full name, for the tooltip. */
  title: string;
  icon: IconName;
  /** Why it waits for Send anyway; null when it goes as it is. */
  warning: ContextWarning | null;
  confirmed: boolean;
  /** Its name is a pill in the message's text (`inline.ts`): taking the pill out takes the chip out. */
  inline: boolean;
};

/** The box a chip belongs to: a project's new-task box (`new:<project>`), or a session's reply box. */
export type Target = string;

const sources = new Map<string, () => Suggestion[]>();

/** Offers what `source` returns in the @ menu (in registration order) until the returned function runs. */
export function registerContextSource(id: string, source: () => Suggestion[]): () => void {
  sources.set(id, source);
  return () => {
    if (sources.get(id) === source) sources.delete(id);
  };
}

/** What every source offers now. */
export function contextSuggestions(): Suggestion[] {
  return [...sources.values()].flatMap((source) => source());
}

class Asks {
  /** Items handed over with Ask agent, not yet taken by the Agents panel. */
  waiting = $state<ContextWhat[]>([]);
}

export const agentAsks = new Asks();

/** Adds `what` to the Agents panel's open box, shows the panel and focuses the field. */
export function askAgent(what: ContextWhat): void {
  agentAsks.waiting = [...agentAsks.waiting, what];
}

function base(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  return trimmed.slice(trimmed.lastIndexOf("/") + 1) || trimmed;
}

/** The first lines of `text`, for a tooltip that shows what goes. */
function preview(text: string): string {
  const lines = text.split("\n");
  const shown = lines.slice(0, 6).map((line) => (line.length > 80 ? `${line.slice(0, 80)}…` : line));
  return lines.length > 6 ? [...shown, "…"].join("\n") : shown.join("\n");
}

/** A chip's short name, full name (with the text it sends) and icon. */
export function describeItem(what: ContextWhat): Pick<Chip, "label" | "title" | "icon"> {
  switch (what.kind) {
    case "file":
      return { label: shortLabel(base(what.path)), title: what.path, icon: "file" };
    case "folder":
      return { label: `${base(what.path)}/`, title: `${what.path.replace(/\/+$/, "")}/`, icon: "files" };
    case "selection": {
      const lines = what.from_line === what.to_line ? `${what.from_line}` : `${what.from_line}-${what.to_line}`;
      return {
        label: `${base(what.path)}:${lines}`,
        title: `${what.path}, lines ${lines}\n${preview(what.text)}`,
        icon: "selection",
      };
    }
    case "problem":
      return {
        label: `${base(what.path)}:${what.line}`,
        title: `${what.path}:${what.line} ${what.message}`,
        icon: "problem",
      };
    case "terminal":
      return {
        label: what.title || "Terminal",
        title: `Output of ${what.title}\n${preview(what.text)}`,
        icon: "terminal",
      };
    case "page":
      return { label: "Screenshot", title: "What the page shows when you send", icon: "image" };
    case "issue":
      return {
        label: `#${what.number}`,
        title: `Issue #${what.number}: ${what.title}\n${what.url}\n${preview(what.text)}`,
        icon: "issue",
      };
    case "check":
      return {
        label: what.name,
        title: `Failed check ${what.name} of pull request #${what.pr}\n${preview(what.text.split("\n").slice(-6).join("\n"))}`,
        icon: "error",
      };
    case "image":
      return { label: shortLabel(base(what.path)), title: what.path, icon: "image" };
    case "task":
      return { label: "Task", title: "Task", icon: "agent" };
    case "view":
      return {
        label: what.path ? base(what.path) : (what.tab ?? "Open"),
        title: what.path ?? what.tab ?? "",
        icon: "eye",
      };
  }
}

/** Two items name the same thing: adding it again does nothing. */
function same(a: ContextWhat, b: ContextWhat): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** The warning on a chip, in words. */
export const WARNINGS: Record<ContextWarning, string> = {
  protected: "Agent settings file",
  secret_file: "May hold secrets",
  secret_text: "May hold a secret",
};

let made = 0;

export class ContextDrafts {
  readonly chips = new SvelteMap<Target, Chip[]>();

  constructor(readonly transport: Transport) {}

  of(target: Target): Chip[] {
    return this.chips.get(target) ?? [];
  }

  /**
   * Adds `what` once the core checked it; rejects with the core's reason (a
   * path outside the project). `inline`: its name goes into the text as a
   * pill, under a name no other chip of the box has. `shown`: its name and
   * icon when `what` alone does not say them (a task's title). The chip, or
   * undefined when the box has it already.
   */
  async add(
    project: ProjectId,
    target: Target,
    what: ContextWhat,
    inline = false,
    shown?: Pick<Chip, "label" | "title" | "icon">,
  ): Promise<Chip | undefined> {
    if (this.of(target).some((chip) => same(chip.what, what))) return undefined;
    // A session's reply box is keyed by the session; other boxes (`new:<project>`, `answer:<session>`) by a name.
    const session = target.includes(":") ? undefined : target;
    const answer = await this.transport.call({
      method: "context.check",
      params: { project, items: [what], ...(session ? { session } : {}) },
    });
    if (this.of(target).some((chip) => same(chip.what, what))) return undefined;
    made += 1;
    const described = shown ?? describeItem(what);
    const taken = this.of(target).map((chip) => chip.label);
    const chip: Chip = {
      key: `c${made}`,
      what,
      ...described,
      label: inline ? freeLabel(described.label, taken) : described.label,
      warning: answer.data.notes[0] ?? null,
      confirmed: false,
      inline,
    };
    this.chips.set(target, [...this.of(target), chip]);
    return chip;
  }

  /** The person chose Send anyway on its warning. */
  confirm(target: Target, key: string): void {
    this.set(
      target,
      this.of(target).map((chip) => (chip.key === key ? { ...chip, confirmed: true } : chip)),
    );
  }

  remove(target: Target, key: string): void {
    this.set(
      target,
      this.of(target).filter((chip) => chip.key !== key),
    );
  }

  /** Chips that wait for Send anyway. */
  unconfirmed(target: Target): Chip[] {
    return this.of(target).filter((chip) => chip.warning !== null && !chip.confirmed);
  }

  /** What goes with the message: every chip, the confirmed ones marked. */
  items(target: Target): ContextItem[] {
    return this.of(target).map((chip) => ({ ...chip.what, confirmed: chip.confirmed }));
  }

  clear(target: Target): void {
    this.chips.delete(target);
  }

  private set(target: Target, chips: Chip[]): void {
    if (chips.length > 0) this.chips.set(target, chips);
    else this.chips.delete(target);
  }
}

const instances = new WeakMap<Transport, ContextDrafts>();

export function contextDrafts(transport: Transport): ContextDrafts {
  let drafts = instances.get(transport);
  if (!drafts) {
    drafts = new ContextDrafts(transport);
    instances.set(transport, drafts);
  }
  return drafts;
}

/** The `@query` (or full-width `＠query`) the caret is in: where it starts and what follows `@`; null outside one. */
/**
 * What an @ menu row shows after its name: a file's or folder's own folder,
 * never the name again (a top-level `README.md` shows none).
 */
export function menuDetail(row: { label: string; detail: string; what?: ContextWhat }): string {
  if (row.detail === row.label) return "";
  if (row.what?.kind !== "file" && row.what?.kind !== "folder") return row.detail;
  if (!row.detail.endsWith(row.label)) return row.detail;
  return row.detail.slice(0, -row.label.length).replace(/\/$/, "");
}

export function atQuery(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const found = /(^|\s)[@\uFF20]([^\s@\uFF20]*)$/.exec(before);
  if (!found) return null;
  const query = found[2] ?? "";
  return { start: caret - query.length - 1, query };
}

/** The board's answer when the answer went as a message, with its files. */
export const ANSWER_IN_MESSAGE = "My answer, with the files it names, is in my message.";

/**
 * For a box whose words go where files cannot (an answer on a task's
 * board): when `target` holds files, sends `text` with them to `session`
 * as the person's message (now to an idle session, else after its turn),
 * empties the box's chips and returns true; the board then gets
 * `ANSWER_IN_MESSAGE`. Without files, sends nothing and returns false.
 */
export async function sendAnswerFiles(
  transport: Transport,
  target: Target,
  session: string,
  text: string,
): Promise<boolean> {
  const drafts = contextDrafts(transport);
  const context = drafts.items(target);
  if (context.length === 0) return false;
  await transport.call({ method: "agents.queue", params: { session, text, context } });
  drafts.clear(target);
  return true;
}
