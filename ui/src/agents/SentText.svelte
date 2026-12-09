<script lang="ts">
// The person's sent message with the pills it had in the box (`inline.ts`):
// the names of the items its context note lists, each with its picture
// while this window still has it, else its kind's square. A reply to an
// earlier passage (quote.ts) shows that passage first; a press on it shows
// the passage where it was.
import Icon from "../shell/Icon.svelte";
import { anyThumbnail, labelThumbnail } from "./attach";
import { baseOf, freeLabel, guessTokens, notedItems, partsOf, shortLabel, type Token } from "./inline";
import { splitQuote } from "./quote";
import { isGroupLabel, type Quote, quoteLabel, quoteParts } from "./quotes.svelte";

/**
 * `note`: the context note sent with it; without one, the pills are told by their marks alone.
 * `onquote`: finds the quoted passage, from the quote's own button.
 * `onopen`: opens a file of the note (its project path), from its pill.
 */
let {
  text: sent,
  note,
  onquote,
  onopen,
}: {
  text: string;
  note?: string | undefined;
  onquote?: (quote: string, from: HTMLElement) => void;
  onopen?: ((path: string) => void) | undefined;
} = $props();
const split = $derived(splitQuote(sent));
const text = $derived(split.rest);
// The template has no space between its parts: a bubble keeps its white space, so a space would be a blank line.

/** The pills' names as the box gave them, in the note's order, with their items. */
const items = $derived.by(() => {
  const taken: string[] = [];
  return notedItems(note ?? "").map((item) => {
    const name = baseOf(item.path);
    const label = freeLabel(item.path.endsWith("/") ? `${name}/` : shortLabel(name), taken);
    taken.push(label);
    return { ...item, label };
  });
});
/** Words with their file pills, and someone else's words passed on (quotes.svelte.ts) as their own pills. */
const parts = $derived(
  quoteParts(text).flatMap((run, n, runs): ({ text: string } | { token: Token } | { quote: Quote })[] => {
    if ("quote" in run) return [{ quote: { ...run.quote, label: quoteLabel(run.quote, []) } }];
    // A quote goes to the agent on lines of its own; its pill stands in the sentence again.
    let words = run.text;
    if (runs[n + 1] && "quote" in (runs[n + 1] ?? {})) words = words.replace(/\n$/, " ");
    if (runs[n - 1] && "quote" in (runs[n - 1] ?? {})) words = words.replace(/^\n/, " ");
    return note === undefined
      ? partsOf(words, guessTokens(words))
      : partsOf(words, [...items.map((item) => item.label), ...groupsIn(words)]);
  }),
);
/** The "6 files" pills in `words` (quotes.svelte.ts): many files that came in at once. */
function groupsIn(words: string): string[] {
  return [...words.matchAll(/\u2003(\d+[ \u00a0]files?(?:[ \u00a0]\d+)?)/g)].map((m) =>
    (m[1] ?? "").replaceAll("\u00a0", " "),
  );
}
/** The note's files that have no pill of their own: a group pill's files. */
const unnamed = $derived(
  items.filter((item) => !parts.some((part) => "token" in part && part.token.label === item.label)),
);
/** The quotes opened by a press, by their place in the message. */
let opened = $state<number[]>([]);
</script>

{#if split.quote !== null}{@const quote = split.quote}{#if onquote}<button
      type="button"
      class="quote"
      title="Show what this answers"
      data-testid="sent-quote"
      data-find-skip
      onclick={(event) => onquote(quote, event.currentTarget)}>{quote}</button
    >{:else}<span class="quote" data-testid="sent-quote">{quote}</span>{/if}{/if}<p data-copy-pre>
  {#each parts as part, n (n)}
    {#if "quote" in part}<button
        type="button"
        class="pill quoted"
        aria-expanded={opened.includes(n)}
        data-testid="sent-quote-pill"
        onclick={() => (opened = opened.includes(n) ? opened.filter((o) => o !== n) : [...opened, n])}
        ><Icon name="quote" />{part.quote.label}</button
      >{#if opened.includes(n)}<span class="words" data-testid="sent-quote-words">{part.quote.text}</span>{/if}
    {:else if "text" in part}{part.text}{:else if isGroupLabel(part.token.label) && !items.some((i) => i.label === part.token.label)}<button
        type="button"
        class="pill"
        aria-expanded={opened.includes(n)}
        disabled={unnamed.length === 0}
        data-testid="sent-group-pill"
        onclick={() => (opened = opened.includes(n) ? opened.filter((o) => o !== n) : [...opened, n])}
        ><Icon name="file-stack" />{part.token.label}</button
      >{#if opened.includes(n)}<span class="words" data-testid="sent-group-files"
          >{unnamed.map((item) => baseOf(item.path)).join("\n")}</span
        >{/if}
    {:else}
      {@const item = items.find((i) => i.label === part.token.label)}
      {@const thumb = item ? (item.image ? anyThumbnail(item.path) : undefined) : labelThumbnail(part.token.label)}
      {#snippet face()}{#if thumb}<img src={thumb} alt="" />{:else}<Icon
            name={(item?.path ?? part.token.label).endsWith("/") ? "directory" : "file"}
          />{/if}{part.token.label}{/snippet}{#if item && onopen && !item.path.endsWith("/")}<button
          type="button"
          class="pill"
          title="Open {item.path}"
          data-testid="sent-pill"
          onclick={() => onopen(item.path)}>{@render face()}</button
        >{:else}<span class="pill" title={item?.path} data-testid="sent-pill">{@render face()}</span>{/if}
    {/if}
  {/each}
</p>

<style>
  .quote {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    margin: 2px 0 var(--sp-1);
    padding: 0 0 0 var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
    text-align: start;
    background: none;
    border: none;
    border-left: 2px solid var(--text-3);
    border-radius: 0;
  }
  button.quote {
    cursor: pointer;
  }
  button.quote:hover {
    color: var(--text);
  }
  p {
    margin: 2px 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  /* The ground keeps --sp-1 around the icon's ink and --sp-2 after the name (tests/e2e/insets.ts). */
  .pill {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    padding: 0 var(--sp-2) 0 var(--sp-1);
    vertical-align: -0.15em;
    line-height: 1.4;
    white-space: nowrap;
    /* A tint of the text's own colour stands out on every bubble and theme, as in the box. */
    background: color-mix(in srgb, var(--text) 14%, transparent);
    border-radius: 5px;
  }
  /* A picture's edge stands as far from the ground's start as the name from its end. */
  .pill:has(> img) {
    padding-inline-end: calc(var(--sp-1) + 2px);
  }
  /* Someone else's words, or a file: a pill that opens them. */
  button.pill {
    font: inherit;
    color: inherit;
    border: none;
    cursor: pointer;
  }
  button.pill:hover:not(:disabled) {
    background: color-mix(in srgb, var(--text) 22%, transparent);
  }
  button.pill:disabled {
    cursor: default;
  }
  button.quoted :global(svg) {
    color: var(--accent);
  }
  .words {
    display: block;
    margin: var(--sp-1) 0;
    padding-left: var(--sp-2);
    color: var(--text-2);
    border-left: 2px solid var(--text-3);
  }
  img {
    width: 1.1em;
    height: 1.1em;
    margin-inline-start: 2px;
    object-fit: cover;
    border-radius: 3px;
  }
  .pill :global(svg) {
    width: 1.1em;
    height: 1.1em;
    color: var(--text-2);
  }
</style>
