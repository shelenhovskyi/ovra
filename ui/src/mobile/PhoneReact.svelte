<script lang="ts">
// A phone message's reactions (docs/specs/reactions.md): its chips, and a
// long press on the message (`pressable`) opens the six quick ones under it.
import Reactions from "../agents/Reactions.svelte";
import { QUICK } from "../agents/reactions";
import type { Reaction } from "../lib/protocol";

let {
  reactions,
  picking = false,
  mine = false,
  agent,
  onreact,
  onclose,
}: {
  reactions: readonly Reaction[];
  /** The quick row is open. */
  picking?: boolean;
  mine?: boolean;
  agent?: string;
  /** Left out, the reactions only show. */
  onreact?: (emoji: string, on: boolean) => void;
  onclose?: () => void;
} = $props();
</script>

{#if picking && onreact}
  <div class="pick" role="group" aria-label="React" data-testid="phone-react">
    {#each QUICK as [emoji, name] (emoji)}
      <button
        type="button"
        aria-label={name}
        onclick={() => {
          onreact(emoji, true);
          onclose?.();
        }}>{emoji}</button
      >
    {/each}
  </div>
{/if}
<Reactions {reactions} {agent} {mine} {onreact} />

<style>
  .pick {
    display: flex;
    gap: var(--sp-1);
    margin-top: var(--sp-2);
  }
  .pick button {
    min-width: 44px;
    min-height: 44px;
    border: 0;
    border-radius: var(--r-pill);
    background: var(--s2);
    box-shadow: 0 0 0 1px var(--separator);
    font-size: 20px;
  }
</style>
