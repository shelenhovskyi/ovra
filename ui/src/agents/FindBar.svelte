<script lang="ts">
// The find bar over a conversation (Mod+F): at the top right of the reading
// column, like the terminal's. Typing counts the matches and goes to the
// first; Enter goes to the next, Shift+Enter to the previous, Escape closes
// it and gives the focus back to where it was.
import { tick } from "svelte";
import FindField from "../kit/FindField.svelte";
import type { ConversationFind } from "./find.svelte";

let { find, label = "Find in conversation" }: { find: ConversationFind; label?: string } = $props();

let field = $state<FindField>();
/** Where the focus was when the bar opened: Escape takes it back there. */
let before: HTMLElement | null = null;

$effect(() => {
  void find.focusAsk;
  if (!find.open) return;
  const at = document.activeElement;
  if (at instanceof HTMLElement && !at.closest("[role=search][data-find-skip]") && at !== document.body) before = at;
  void tick().then(() => field?.focus());
});

function close(): void {
  find.close();
  const back = before;
  before = null;
  if (back?.isConnected) back.focus({ preventScroll: true });
}
</script>

{#if find.open}
  <FindField
    bind:this={field}
    {label}
    value={find.query}
    count={find.label}
    canStep={find.count > 0}
    onquery={(value) => find.setQuery(value)}
    onstep={(by) => find.step(by)}
    onclose={close}
    testid="conversation-find"
    countTestid="conversation-find-count"
  />
{/if}
