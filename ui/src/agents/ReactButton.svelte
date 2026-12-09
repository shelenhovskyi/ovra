<script lang="ts">
// A message's React button, beside its Copy and Reply: six quick reactions
// under it, and More for the rest (docs/specs/reactions.md).
import Popover from "../kit/Popover.svelte";
import Icon from "../shell/Icon.svelte";
import { MORE, QUICK } from "./reactions";

let { onpick }: { onpick: (emoji: string) => void } = $props();
let open = $state(false);
let more = $state(false);

function pick(emoji: string): void {
  open = false;
  more = false;
  onpick(emoji);
}
</script>

<span class="anchor">
  <button
    type="button"
    class="btn quiet sm icon"
    data-find-skip
    data-testid="react-message"
    title="React (+)"
    aria-label="React"
    aria-haspopup="dialog"
    aria-expanded={open}
    onclick={() => (open = !open)}><Icon name="react" small /></button
  >
  {#if open}
    <div class="down">
      <Popover label="React" onclose={() => ((open = false), (more = false))}>
        <div class="row" data-testid="react-picker">
          {#each QUICK as [emoji, name] (emoji)}
            <button type="button" class="emoji" aria-label={name} title={name} onclick={() => pick(emoji)}>{emoji}</button>
          {/each}
          <button
            type="button"
            class="emoji more"
            aria-label="More"
            title="More"
            aria-expanded={more}
            onclick={() => (more = !more)}><Icon name="plus" small /></button
          >
        </div>
        {#if more}
          <div class="grid">
            {#each MORE as [emoji, name] (emoji)}
              <button type="button" class="emoji" aria-label={name} title={name} onclick={() => pick(emoji)}>{emoji}</button>
            {/each}
          </div>
        {/if}
      </Popover>
    </div>
  {/if}
</span>

<style>
  .anchor {
    position: relative;
    display: inline-flex;
  }
  .down {
    position: absolute;
    top: calc(100% + var(--sp-1));
    right: 0;
    z-index: 20;
  }
  .row,
  .grid {
    display: flex;
    gap: 2px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(8, 32px);
    margin-top: var(--sp-1);
  }
  .emoji {
    width: 32px;
    height: 32px;
    border: 0;
    border-radius: var(--r-sm);
    background: none;
    font-size: 18px;
    line-height: 1;
    cursor: pointer;
    color: var(--text-2);
    display: inline-grid;
    place-items: center;
  }
  .emoji:hover,
  .emoji:focus-visible {
    background: var(--sel-focus);
  }
</style>
