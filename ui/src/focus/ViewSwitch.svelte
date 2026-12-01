<script lang="ts">
// Tasks | Code in the title bar (docs/specs/tasks-window.md): which view the
// window shows, in both views, through the shell's command so its key and
// where focus goes stay in one place.
import { formatShortcut, isApple } from "../keys/shortcut";
import { VIEW_KEYS } from "./keys";
import { focusMode } from "./mode.svelte";

let { run }: { run: () => void } = $props();

const keys = formatShortcut(VIEW_KEYS, isApple());
</script>

<div class="switch" role="group" aria-label="View" data-testid="view-switch">
  {#each [{ label: "Tasks", tasks: true }, { label: "Code", tasks: false }] as view (view.label)}
    <button
      type="button"
      aria-pressed={focusMode.on === view.tasks}
      aria-keyshortcuts={isApple() ? "Meta+E" : "Control+E"}
      title={`${view.tasks ? "Your tasks and their work" : "Files, search, git and the editor"} (${keys})`}
      onclick={() => {
        if (focusMode.on !== view.tasks) run();
      }}>{view.label}</button
    >
  {/each}
</div>

<style>
  .switch {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    background: var(--s1);
    border-radius: var(--r-pill);
  }
  button {
    height: calc(var(--ctl-sm) - 4px);
    padding: 0 var(--sp-3);
    font: 500 12px var(--font);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-pill);
    cursor: default;
  }
  button:hover {
    color: var(--text);
  }
  /* The pill alone is about 1.1:1 on the track: the bolder label says
     which view is on, and forced colours get a system outline. */
  button[aria-pressed="true"] {
    color: var(--text);
    font-weight: 600;
    background: var(--s2);
    box-shadow: 0 0 0 1px var(--separator);
  }
  @media (forced-colors: active) {
    button[aria-pressed="true"] {
      outline: 1px solid Highlight;
    }
  }
</style>
