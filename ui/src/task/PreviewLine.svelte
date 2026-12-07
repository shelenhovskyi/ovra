<script lang="ts">
// The task's dev server, quietly (docs/specs/servers-and-browser.md, "Quiet by default"):
// while one of its own servers is ready and the side does not show its
// Preview, one line above the dock offers to open it. An agent that wants the
// person to look now asks with `open_in_ui` instead (preview-wish.svelte.ts).
// Without a ready server, the task's own web pages (pages.ts) offer the same.
import type { SessionInfo } from "../lib/protocol";
import type { ServerInfo } from "../lib/protocol/servers";
import { useOvra } from "../shell/context";
import type { TaskPage } from "./pages";
import { openInPreview, wantPreview } from "./preview-wish.svelte";
import { ownServers } from "./tabs";

let {
  session,
  servers,
  pages = [],
}: { session: SessionInfo; servers: ServerInfo[] | null; pages?: TaskPage[] } = $props();

const { workspace } = useOvra();

const ready = $derived(ownServers(session.id, servers).filter((s) => s.status.state === "ready"));
const shown = $derived(workspace.side.open && workspace.side.tab === "preview" && workspace.side.scope === "task");
const first = $derived(ready[0] ?? null);

const firstPage = $derived(first ? null : (pages[0] ?? null));

function open(): void {
  if (firstPage) {
    openInPreview(workspace, session.id, firstPage.path, firstPage.work_dir);
    return;
  }
  if (!first) return;
  wantPreview(session.id, first.id);
  workspace.setSide({ open: true, tab: "preview", scope: "task" });
}
</script>

{#if firstPage && !shown}
  <div class="line" data-testid="preview-line">
    <span class="text">{pages.length === 1 ? firstPage.path : `${pages.length} pages`}</span>
    <button type="button" class="btn quiet sm" onclick={open}>Open preview</button>
  </div>
{:else if first && !shown}
  <div class="line" data-testid="preview-line">
    <span class="text"
      >{ready.length === 1 ? `${first.name} is running` : `${ready.length} servers are running`}</span
    >
    <button type="button" class="btn quiet sm" title="localhost:{first.port}" onclick={open}>Open preview</button>
  </div>
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
</style>
