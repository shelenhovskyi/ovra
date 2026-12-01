<script lang="ts">
// Draws the open sheet by its kind (docs/specs/redesign-board.md, 2.3). Each
// kind's area renders its own `<Sheet>`: a task (track T), earlier tasks
// (H6), the small views (S5). The project's Code stays mounted in the window
// instead (`BoardShell`). A kind whose area has not landed yet shows an
// empty sheet with its name.
import type { SheetTarget } from "../shell/workspace.svelte";
import Sheet from "./Sheet.svelte";

let { target }: { target: Exclude<SheetTarget, { kind: "code" }> } = $props();

const VIEWS = { audit: "Activity log", catalog: "Skills and tools", servers: "Servers" } as const;

const label = $derived(
  target.kind === "task" ? "Task" : target.kind === "earlier" ? "Earlier tasks" : VIEWS[target.name],
);
</script>

<Sheet {label}>
  {#snippet body()}{/snippet}
</Sheet>
