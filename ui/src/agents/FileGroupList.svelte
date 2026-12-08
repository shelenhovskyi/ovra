<script lang="ts">
// The files of a "6 files" pill (quotes.svelte.ts), opened by a press on it:
// each can go out on its own; the pill counts what stays.
import Popover from "../kit/Popover.svelte";
import Icon from "../shell/Icon.svelte";

let {
  label,
  files,
  left,
  bottom,
  onremove,
  onclose,
}: {
  label: string;
  files: { key: string; name: string }[];
  left: number;
  bottom: number;
  onremove: (key: string) => void;
  onclose: () => void;
} = $props();
</script>

<div class="file-group" style:left="{Math.max(8, Math.min(left, window.innerWidth - 368))}px" style:bottom="{bottom}px">
  <Popover label={label} {onclose}>
    <ul data-testid="file-group-list">
      {#each files as file (file.key)}
        <li>
          <Icon name="file" small /><span class="name" title={file.name}>{file.name}</span>
          <button type="button" class="btn quiet icon sm" aria-label="Remove {file.name}" onclick={() => onremove(file.key)}
            ><Icon name="close" small /></button
          >
        </li>
      {/each}
    </ul>
  </Popover>
</div>

<style>
  .file-group {
    position: fixed;
    z-index: 22;
    width: min(360px, calc(100vw - 16px));
  }
  ul {
    display: flex;
    flex-direction: column;
    max-height: 50vh;
    margin: 0;
    padding: var(--sp-1);
    overflow-y: auto;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl-sm);
    padding-inline-start: var(--sp-1);
    font: var(--t-small);
    color: var(--text-2);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
