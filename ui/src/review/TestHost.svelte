<script lang="ts">
// Test-only host: a task's Review tab and its decision bar, as the sheet
// mounts them, with the shell's context and key handling.
import Keybindings from "../keys/Keybindings.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import { Workspace } from "../shell/workspace.svelte";
import DecisionBar from "./DecisionBar.svelte";
import type { OpenReview } from "./open-review.svelte";
import ReviewTab from "./ReviewTab.svelte";
import UndoDecision from "./UndoDecision.svelte";

let { transport, review }: { transport: Transport; review: OpenReview } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: new Workspace() });
</script>

<Keybindings />
<UndoDecision {review} />
<ReviewTab {review} />
<DecisionBar {review} />
