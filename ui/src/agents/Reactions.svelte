<script lang="ts">
// The reactions under a message (docs/specs/reactions.md, owner picked A:
// small chips). The person's own are tinted and take it back on a press; the
// agent's only show. Nothing is drawn without any.
import type { Reaction } from "../lib/protocol/agents";
import { emojiName } from "./reactions";

let {
  reactions,
  agent = "Agent",
  mine = false,
  onreact,
}: {
  reactions: readonly Reaction[];
  /** Who the agent is, for its reactions' tooltip. */
  agent?: string;
  /** Under the person's own bubble: on the right. */
  mine?: boolean;
  /** Takes the person's reaction back; left out, theirs only show too. */
  onreact?: (emoji: string, on: boolean) => void;
} = $props();
</script>

{#if reactions.length > 0}
  <div class="reactions" class:mine data-copy-skip data-find-skip data-testid="reactions">
    {#each reactions as reaction (`${reaction.by}${reaction.emoji}`)}
      {#if reaction.by === "person" && onreact}
        <button
          type="button"
          class="chip yours"
          aria-pressed="true"
          aria-label="Your reaction: {emojiName(reaction.emoji)}. Press to take it back"
          title="Your reaction. Press to take it back"
          onclick={() => onreact(reaction.emoji, false)}>{reaction.emoji}</button
        >
      {:else}
        <span
          class="chip"
          class:yours={reaction.by === "person"}
          role="img"
          aria-label="{reaction.by === 'person' ? 'You' : agent} reacted {emojiName(reaction.emoji)}"
          title="{reaction.by === 'person' ? 'You' : agent} reacted">{reaction.emoji}</span
        >
      {/if}
    {/each}
  </div>
{/if}

<style>
  .reactions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-1);
    margin-top: var(--sp-1);
  }
  .reactions.mine {
    justify-content: flex-end;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 30px;
    height: 24px;
    padding: 0 var(--sp-2);
    border: 0;
    border-radius: var(--r-pill);
    background: var(--s2);
    box-shadow: 0 0 0 1px var(--separator);
    font: inherit;
    font-size: 14px;
    line-height: 1;
    color: inherit;
  }
  .chip.yours {
    background: var(--accent-soft);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 35%, transparent);
  }
  button.chip {
    cursor: pointer;
  }
  button.chip:hover {
    background: color-mix(in srgb, var(--accent) 20%, transparent);
  }
</style>
