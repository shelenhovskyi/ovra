<script lang="ts">
// The person's sent message with the pills it had in the box (`inline.ts`):
// the names of the items its context note lists, each with its picture
// while this window still has it, else its kind's square.
import { anyThumbnail, labelThumbnail } from "./attach";
import { baseOf, freeLabel, guessTokens, notedItems, partsOf, shortLabel } from "./inline";

/** `note`: the context note sent with it; without one, the pills are told by their marks alone. */
let { text, note }: { text: string; note?: string | undefined } = $props();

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

<p>
  {#each parts as part, n (n)}
    {#if "text" in part}{part.text}{:else}
      {@const item = items.find((i) => i.label === part.token.label)}
      {@const thumb = item ? (item.image ? anyThumbnail(item.path) : undefined) : labelThumbnail(part.token.label)}
      <span class="pill" title={item?.path} data-testid="sent-pill"
        >{#if thumb}<img src={thumb} alt="" />{:else}<span class="square" class:folder={(item?.path ?? part.token.label).endsWith("/")}
          ></span>{/if}{part.token.label}</span
      >
    {/if}
  {/each}
</p>

<style>
  p {
    margin: 2px 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    padding: 0 var(--sp-2) 0 var(--sp-1);
    vertical-align: -0.15em;
    line-height: 1.4;
    white-space: nowrap;
    background: var(--s4);
    border-radius: 5px;
  }
  img,
  .square {
    width: 1.1em;
    height: 1.1em;
    border-radius: 3px;
  }
  img {
    object-fit: cover;
  }
  .square {
    background: var(--text-2);
    opacity: 0.35;
  }
  .square.folder {
    border-radius: 1px 4px 3px 3px;
  }
</style>
