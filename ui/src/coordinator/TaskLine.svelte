<script lang="ts">
// One task hung under the Coordinator's line that names it: a hook, the
// task's title in quiet text and its state as a small glyph at the end. The
// title opens the task; what came of it is read there, not here. `warm`: the
// state waits for the person, so its word shows too (the glyph alone is
// enough for the rest). `before`: words only a screen reader hears ahead of
// the title ("Started"), as the hook says it to the eye.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD, WORD_GLYPH, type Word } from "../kit/status";

let {
  title,
  word,
  label = null,
  before = "",
  expanded,
  hook = true,
  onclick,
}: {
  title: string;
  /** The task's state; null when it is not known (a task closed since). */
  word: Word | null;
  /** The word shown at the end instead of only the glyph, for what waits for the person. */
  label?: string | null;
  before?: string;
  /** The line opens something in place (an approval, a decision): whether it is open. */
  expanded?: boolean;
  /**
   * The bend from the line above. Off where nothing stands above it to hang from (a card's head): there it
   * pointed up at the card's edge (owner, 2026-12-11).
   */
  hook?: boolean;
  onclick: () => void;
} = $props();

const glyph = $derived(word ? WORD_GLYPH[word] : null);
const said = $derived(label ?? (word ? WORD[word] : null));
</script>

<div class="task-line" data-testid="coordinator-task">
  {#if before}<span class="visually-hidden">{before} </span>{/if}<button
    type="button"
    class="line"
    data-copy-text
    title={said ? `${title} · ${said}` : title}
    aria-expanded={expanded}
    {onclick}
  >
    {#if hook}<span class="hook" aria-hidden="true"></span>{/if}
    <span class="t">{title}</span>
    {#if label}<span class="w">{label}</span>
    {:else if glyph}<StatusGlyph kind={glyph.kind} still={glyph.still} />{/if}
  </button>{#if said && !label}<span class="visually-hidden">, {said}</span>{/if}
</div>

<style>
  .task-line {
    --hook: 14px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    max-width: 100%;
    min-height: var(--ctl-sm);
    padding: 0 var(--sp-2) 0 0;
    color: var(--text-2);
    /* A line about the work, as every such line in a conversation (owner picked E, 2026-12-10). */
    font: var(--t-line);
    text-align: start;
    background: none;
    border: 0;
    border-radius: var(--r-xs);
    cursor: pointer;
  }
  .line:hover {
    color: var(--text);
  }
  .line:hover .t {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  /* The hook: a quiet bend from the line above into this one. */
  .hook {
    flex: none;
    align-self: flex-start;
    width: var(--hook);
    height: 13px;
    margin-left: var(--sp-1);
    border-bottom: 1.5px solid var(--text-3);
    border-left: 1.5px solid var(--text-3);
    border-bottom-left-radius: 8px;
    opacity: 0.7;
  }
  /* Lines listed under one line of the Coordinator's are one tree: each but the last runs on down to the next
     one's bend, so every line reads as hung from the words above, not from the line before it. */
  .hook {
    position: relative;
  }
  :global(.lines > li:not(:last-child)) > .task-line .hook::after {
    position: absolute;
    top: 0;
    left: -1.5px;
    height: var(--ctl-sm);
    content: "";
    border-left: 1.5px solid var(--text-3);
  }
  .t {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .w {
    flex: none;
    color: var(--waits);
  }
  .line:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
