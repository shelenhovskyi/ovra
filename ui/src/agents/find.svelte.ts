// Find in a conversation (Mod+F): the matches of the words typed in a find
// bar, over the text of one element (a task's transcript, the Coordinator
// page). Matches are marked with the CSS Custom Highlight API, so the page's
// own DOM is never changed; where a browser lacks it, the current match is
// still scrolled into view. Steps and sections that are folded open when
// the current match is inside them.

import { matchesShortcut, parseShortcut } from "../keys/shortcut";
import { readHere } from "../kit/follow-end";

/** Elements whose text is not part of the conversation: controls, words for screen readers only. */
const SKIP = "[data-find-skip], .visually-hidden, script, style, input, textarea";
/** The highlight names, styled in theme.css. */
const ALL = "ovra-find";
const CURRENT = "ovra-find-current";
/** While the agent writes, matches are counted again at most this often (ms). */
const AGAIN_MS = 150;

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** Every case-insensitive match of `query` in the text under `root`, in reading order. */
export function findRanges(root: HTMLElement, query: string): Range[] {
  if (!query) return [];
  const pattern = new RegExp(escapeRegExp(query), "giu");
  const out: Range[] = [];
  const walker = root.ownerDocument.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) => {
      const skipped = node.parentElement?.closest(SKIP);
      return skipped && root.contains(skipped) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT;
    },
  });
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.nodeValue ?? "";
    for (const match of text.matchAll(pattern)) {
      if (!match[0]) continue;
      const range = root.ownerDocument.createRange();
      range.setStart(node, match.index);
      range.setEnd(node, match.index + match[0].length);
      out.push(range);
    }
  }
  return out;
}

/**
 * Opens what folds `node` away inside `root`: a `<details>` whose body holds
 * it, and an element marked `data-find-reveal` (its owner opens it on the
 * `findreveal` event, as a folded section or a long message does).
 */
export function reveal(root: HTMLElement, node: Node): void {
  for (let at = node.parentElement; at && at !== root && root.contains(at); at = at.parentElement) {
    if (at instanceof HTMLDetailsElement && !at.open) {
      const summary = at.querySelector(":scope > summary");
      if (!summary?.contains(node)) at.open = true;
    }
    if (at.hasAttribute("data-find-reveal")) at.dispatchEvent(new CustomEvent("findreveal"));
  }
}

type Highlights = { set(name: string, value: unknown): void; delete(name: string): void };

function highlights(): { registry: Highlights; make: (ranges: Range[]) => unknown } | null {
  const css = globalThis.CSS as { highlights?: Highlights } | undefined;
  const Make = (globalThis as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight;
  return css?.highlights && Make ? { registry: css.highlights, make: (ranges) => new Make(...ranges) } : null;
}

/** The find bar's state over one conversation. */
export class ConversationFind {
  open = $state(false);
  query = $state("");
  /** How many matches there are now. */
  count = $state(0);
  /** The current match, from 0; -1 for none. */
  index = $state(-1);
  /** Asks the bar to put the focus in its field (bumped by each Mod+F). */
  focusAsk = $state(0);
  #ranges: Range[] = [];
  #observer: MutationObserver | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  readonly #root: () => HTMLElement | null;
  readonly #prepare: () => void | Promise<void>;

  /**
   * `root`: the element whose text is searched. `prepare`: draws what the
   * conversation keeps undrawn (older messages), before the first search.
   */
  constructor(root: () => HTMLElement | null, prepare: () => void | Promise<void> = () => {}) {
    this.#root = root;
    this.#prepare = prepare;
  }

  /** Mod+F: opens the bar, or puts the focus back in it. */
  async show(): Promise<void> {
    const first = !this.open;
    this.open = true;
    this.focusAsk += 1;
    if (!first) return;
    await this.#prepare();
    this.#watch();
    if (this.query) this.search();
  }

  close(): void {
    this.open = false;
    this.#observer?.disconnect();
    this.#observer = null;
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    this.#ranges = [];
    this.count = 0;
    this.index = -1;
    const api = highlights();
    api?.registry.delete(ALL);
    api?.registry.delete(CURRENT);
  }

  /** The words changed: counts the matches again and goes to the first one. */
  setQuery(query: string): void {
    this.query = query;
    this.index = -1;
    this.search();
  }

  /** Enter (1) and Shift+Enter (-1): the next or the previous match, round the end. */
  step(by: 1 | -1): void {
    if (this.count === 0) return;
    this.index = (this.index + by + this.count) % this.count;
    this.#mark(true);
  }

  /** Counts the matches; keeps the current one's place, or goes to the first. */
  search(): void {
    const root = this.#root();
    this.#ranges = root && this.open ? findRanges(root, this.query) : [];
    this.count = this.#ranges.length;
    const fresh = this.index < 0;
    this.index = this.count === 0 ? -1 : Math.min(Math.max(this.index, 0), this.count - 1);
    this.#mark(fresh);
  }

  /** "3 of 12", "No results"; empty before anything is typed. */
  get label(): string {
    if (!this.query) return "";
    if (this.count === 0) return "No results";
    return `${this.index + 1} of ${this.count}`;
  }

  #mark(move: boolean): void {
    const api = highlights();
    const current = this.#ranges[this.index];
    if (api) {
      api.registry.set(ALL, api.make(this.#ranges));
      api.registry.set(CURRENT, api.make(current ? [current] : []));
    }
    const root = this.#root();
    if (!move || !current || !root) return;
    reveal(root, current.startContainer);
    const at = current.startContainer.parentElement;
    if (!at) return;
    readHere(at);
    at.scrollIntoView?.({ block: "center" });
  }

  /** New lines and drawn steps change the text: the matches are counted again. */
  #watch(): void {
    const root = this.#root();
    if (!root || typeof MutationObserver === "undefined") return;
    this.#observer?.disconnect();
    this.#observer = new MutationObserver(() => {
      if (this.#timer || !this.query) return;
      this.#timer = setTimeout(() => {
        this.#timer = null;
        if (this.open) this.search();
      }, AGAIN_MS);
    });
    this.#observer.observe(root, { childList: true, subtree: true, characterData: true });
  }
}

/** The find shown on screen now: the task's More menu offers it. */
export const findHere: { current: ConversationFind | null } = $state({ current: null });

const FIND_KEYS = "Mod+F";

/**
 * Mod+F opens `find` while the focus is in `scope` (the page: its header,
 * conversation and reply box) or nowhere. Caught before the window's
 * shortcuts, so "Find in file" does not take it; the editor and terminal in
 * the side keep their own Mod+F. Returns a function that stops listening.
 */
export function listenForFind(
  scope: () => HTMLElement | null,
  find: ConversationFind,
  apple: boolean,
  target: Window = window,
): () => void {
  const shortcut = parseShortcut(FIND_KEYS, apple);
  const onKeydown = (event: KeyboardEvent): void => {
    if (!shortcut || !matchesShortcut(event, shortcut)) return;
    const at = target.document.activeElement;
    const page = scope();
    const here = !at || at === target.document.body || (page?.contains(at) ?? false);
    if (!here || target.document.querySelector("[aria-modal='true']")) return;
    event.preventDefault();
    void find.show();
  };
  target.addEventListener("keydown", onKeydown, { capture: true });
  return () => target.removeEventListener("keydown", onKeydown, { capture: true });
}
