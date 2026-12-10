<script lang="ts">
// Test-only host: the Look window with the shell's context; the reviews follow
// the window's project, as in `ListShell`.
import { untrack } from "svelte";
import { reviewInbox } from "../inbox/reviews.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import LookModal from "./LookModal.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
// svelte-ignore state_referenced_locally
const reviews = reviewInbox(transport);
$effect(() => {
  const project = workspace.project?.id ?? null;
  if (project) untrack(() => void reviews.show(project).catch(() => {}));
});
</script>

<LookModal />
