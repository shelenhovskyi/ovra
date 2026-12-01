<script lang="ts">
// A task's parts, each with the word its card would say. Pressing one opens
// it in the same sheet; "Whole task" goes back to the parent.
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { WORD_GLYPH } from "../kit/status";
import type { PartRow } from "./rail";

let {
  parts,
  current,
  onpart,
}: { parts: PartRow[]; current: string | undefined; onpart: (part: string | undefined) => void } = $props();
</script>

<ul class="parts" data-testid="task-parts">
  {#each parts as part (part.id)}
    {@const glyph = WORD_GLYPH[part.word]}
    <li>
      <button
        type="button"
        class="part"
        aria-current={current === part.id ? "true" : undefined}
        onclick={() => onpart(current === part.id ? undefined : part.id)}
      >
        <StatusGlyph kind={glyph.kind} still={glyph.still} />
        <span class="text"><span class="name">{part.name}</span><span class="line">{part.line}</span></span>
      </button>
    </li>
  {/each}
</ul>

<style>
  .parts {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .part {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-2);
    width: 100%;
    padding: var(--sp-2);
    border: 0;
    border-radius: var(--r-md);
    background: none;
    color: inherit;
    text-align: start;
  }
  .part:hover,
  .part[aria-current="true"] {
    background: var(--s2);
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .name,
  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .line {
    font: var(--t-small);
    color: var(--text-2);
  }
</style>
