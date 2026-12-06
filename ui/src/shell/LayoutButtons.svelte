<script lang="ts">
// The window's three parts in the top bar (owner, 2026-12-06, variant A):
// the task list, the conversation and the side, each shown while its button
// is pressed. The one part left stays: its button cannot be released.
// Keys in each tooltip: Mod+B, Mod+Shift+C, Mod+Alt+B (keys/board-commands.ts).
import { listCommands } from "../keys/commands";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";
import { lastShown, type Part, shown, togglePart } from "./layout.svelte";

const { workspace } = useOvra();

const PARTS: { part: Part; name: string; icon: "panel-left" | "conversation" | "panel-right"; command: string }[] = [
  { part: "list", name: "task list", icon: "panel-left", command: "layout.list" },
  { part: "centre", name: "conversation", icon: "conversation", command: "layout.centre" },
  { part: "side", name: "side", icon: "panel-right", command: "side.toggle" },
];

const now = $derived(shown(workspace));

/** A part's tooltip: what a press does, and its live key. */
function tip(part: Part, name: string, command: string): string {
  if (lastShown(workspace, part)) return `The ${name} stays while nothing else shows`;
  const keys = listCommands().find((c) => c.id === command)?.keys;
  const key = keys ? ` (${formatShortcut(liveKeys(keys, inBrowserTab()), isApple())})` : "";
  return `${now[part] ? "Hide" : "Show"} the ${name}${key}`;
}
</script>

<div class="seg parts" role="group" aria-label="Show parts of the window" data-testid="layout-buttons">
  {#each PARTS as { part, name, icon, command } (part)}
    <button
      type="button"
      aria-label="Show the {name}"
      aria-pressed={now[part]}
      disabled={lastShown(workspace, part)}
      title={tip(part, name, command)}
      data-testid="layout-{part}"
      onclick={() => togglePart(workspace, part)}><Icon name={icon} small /></button
    >
  {/each}
</div>

<style>
  .parts > button {
    padding: 0 var(--sp-2);
  }
  /* The one part left reads as chosen, not as switched off. */
  .parts > button:disabled[aria-pressed="true"] {
    color: var(--text-2);
  }
</style>
