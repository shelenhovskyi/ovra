<script lang="ts">
// Test-only host: a task's Review tab and its decision bar, as the sheet
// mounts them (or the bar alone, as the dock does), with the shell's context
// and key handling.
import type { AgentSessions } from "../agents/sessions.svelte";
import Keybindings from "../keys/Keybindings.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import { Workspace } from "../shell/workspace.svelte";
import DecisionBar from "./DecisionBar.svelte";
import type { OpenReview } from "./open-review.svelte";
import ReviewTab from "./ReviewTab.svelte";
import UndoDecision from "./UndoDecision.svelte";

let {
  transport,
  review,
  tab = true,
  onshow,
  workspace = new Workspace(),
  sessions,
}: {
  transport: Transport;
  review: OpenReview;
  tab?: boolean;
  onshow?: () => void;
  workspace?: Workspace;
  sessions?: AgentSessions;
} = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<Keybindings />
<UndoDecision {review} />
{#if tab}<ReviewTab {review} />{/if}
<DecisionBar {review} {onshow} {sessions} />
