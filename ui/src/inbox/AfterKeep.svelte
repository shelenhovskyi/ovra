<script lang="ts">
// What comes after Keep, on a kept item: one line that says where the
// changes are, with Undo keep while the keep can still be taken back, then
// one "What next?" row with the follow-ups (a new task, an agent that writes
// tests for what was kept, a pull request of a worker's kept changes). Each
// is a person's press; nothing here starts on its own.

import { reveal } from "../agents/reveal.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { ReviewItem } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { mainView } from "../shell/main-view.svelte";
import { testsPrompt } from "./after-keep";
import { canOpenKeptPr } from "./pull-request";
import { message as errorText, type ReviewInbox } from "./reviews.svelte";

let {
  inbox,
  item,
  task,
  onundo,
  onpr,
  onnew,
}: {
  inbox: ReviewInbox;
  item: ReviewItem;
  task: string;
  onundo: () => void;
  onpr: () => void;
  /** Inside a task: the "Kept." line and New task, which opens an empty task box. */
  onnew?: () => void;
} = $props();

const { transport } = useOvra();
const sessions = agentSessions(transport);
const busy = $derived(inbox.busy.includes(item.id));
let starting = $state(false);
let error = $state<string | null>(null);
// A task in this folder lists files others changed too: those are not its to test.
const files = $derived(item.files.filter((f) => f.kind !== "deleted" && f.by !== "outside").map((f) => f.path));
const said = $derived(
  item.mode !== "isolated" && item.files.every((f) => f.by === "outside")
    ? item.files.length > 0
      ? "The agent's tools changed none of these files."
      : "No changes by the agent's tools."
    : "The changes are in your folder.",
);

const undoHint = $derived(
  item.mode === "isolated"
    ? "Puts your files back as they were before the keep, and the review waits again."
    : "The review waits again, so you can still discard the agent's changes. Your files stay as they are.",
);

async function writeTests(): Promise<void> {
  if (starting || files.length === 0) return;
  starting = true;
  error = null;
  try {
    const started = await sessions.start(item.project, testsPrompt(task, files));
    reveal.session = started.id;
    mainView.close(false);
  } catch (err) {
    error = `Could not start an agent: ${errorText(err)}`;
  } finally {
    starting = false;
  }
}
</script>

<div class="after" role="group" aria-label="After the keep" data-testid="after-keep">
  <div class="row">
    <!-- Reviews says "Kept" beside the title already. -->
    <p data-testid="after-keep-said">{onnew ? "Kept. " : ""}{said}</p>
    {#if item.can_undo_keep}
      <button
        class="btn quiet sm"
        type="button"
        data-testid="inbox-undo-keep"
        title={undoHint}
        aria-disabled={busy}
        onclick={() => {
          if (!busy) onundo();
        }}>Undo keep</button
      >
    {/if}
  </div>
  {#if onnew || files.length > 0 || canOpenKeptPr(item)}
    <div class="row">
      <span class="next">What next?</span>
      {#if onnew}
        <button type="button" class="btn sm" data-testid="after-keep-new" onclick={onnew}>New task</button>
      {/if}
      {#if files.length > 0}
        <button
          type="button"
          class="btn quiet sm"
          data-testid="inbox-write-tests"
          title="Starts an agent in the project that writes and runs tests for the kept files."
          aria-disabled={starting}
          onclick={() => void writeTests()}>Write tests</button
        >
      {/if}
      {#if canOpenKeptPr(item)}
        <button
          type="button"
          class="btn quiet sm"
          data-open-pr
          title="Pushes the kept changes to a new branch and opens a pull request with your gh."
          aria-disabled={busy}
          onclick={() => {
            if (!busy) onpr();
          }}>Open pull request…</button
        >
      {/if}
    </div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .after {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  p {
    margin: 0;
    font-size: var(--fs-ui);
  }
  .error {
    color: var(--danger);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
  }
  .next {
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
</style>
