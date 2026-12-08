<script lang="ts">
// The shown file's quiet facts in the status bar (status.svelte.ts): the
// cursor, which opens "Go to line…", then language, indentation, line endings
// and "No wrap" while long lines do not wrap, which one press turns back on.
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import { editorPrefs } from "./prefs.svelte";
import { cursorLabel, fileStatus } from "./status.svelte";

const facts = $derived(fileStatus.facts);
const wrapKeys = formatShortcut(liveKeys("Alt+Z", inBrowserTab()), isApple());

function goToLine(): void {
  void listCommands()
    .find((command) => command.id === "editor.go_to_line")
    ?.run();
}
</script>

{#if facts}
  <span class="facts" data-testid="file-status">
    {#if facts.cursor}
      <button type="button" title="Go to line…" onclick={goToLine}>{cursorLabel(facts.cursor)}</button>
    {/if}
    <span>{facts.language}</span>
    <span>{facts.indent}</span>
    <span>{facts.lineEnding}</span>
    <!-- Wrapping is the default: only its absence is said, and one press brings it back. -->
    {#if !editorPrefs.wordWrap}
      <button
        type="button"
        title={`Wrap long lines (${wrapKeys})`}
        data-testid="wrap-toggle"
        onclick={() => (editorPrefs.wordWrap = true)}>No wrap</button
      >
    {/if}
  </span>
{/if}

<style>
  .facts {
    display: flex;
    align-items: center;
    gap: var(--sp-4);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  button {
    padding: 0 var(--sp-2);
    margin: 0 calc(-1 * var(--sp-2));
    font: inherit;
    color: inherit;
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: default;
  }
  button:hover {
    color: var(--text);
    background: var(--s3);
  }
</style>
