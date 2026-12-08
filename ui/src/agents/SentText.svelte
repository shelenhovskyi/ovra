<script lang="ts">
// The person's sent message with the pills it had in the box (`inline.ts`):
// the names of the items its context note lists, each with its picture
// while this window still has it, else its kind's square. A reply to an
// earlier passage (quote.ts) shows that passage first; a press on it shows
// the passage where it was.
import Icon from "../shell/Icon.svelte";
import { anyThumbnail, labelThumbnail } from "./attach";
import { baseOf, freeLabel, guessTokens, notedItems, partsOf, shortLabel } from "./inline";
import { splitQuote } from "./quote";

/**
 * `note`: the context note sent with it; without one, the pills are told by their marks alone.
 * `onquote`: finds the quoted passage, from the quote's own button.
 */
let {
  text: sent,
  note,
  onquote,
}: { text: string; note?: string | undefined; onquote?: (quote: string, from: HTMLElement) => void } = $props();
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
const parts = $derived(
  note === undefined
    ? partsOf(text, guessTokens(text))
    : partsOf(
        text,
        items.map((item) => item.label),
      ),
);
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
    {#if "text" in part}{part.text}{:else}
      {@const item = items.find((i) => i.label === part.token.label)}
      {@const thumb = item ? (item.image ? anyThumbnail(item.path) : undefined) : labelThumbnail(part.token.label)}
      <span class="pill" title={item?.path} data-testid="sent-pill"
        >{#if thumb}<img src={thumb} alt="" />{:else}<Icon
            name={(item?.path ?? part.token.label).endsWith("/") ? "directory" : "file"}
          />{/if}{part.token.label}</span
      >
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
