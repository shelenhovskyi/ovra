<script lang="ts">
// What a reversible step did, with Undo beside it ("Archived “Notes”." Undo):
// one look for every such line. The words are a ResultLine, so they take
// the focus when they appear and the keyboard is never left on a button
// that went away. While it shows, Cmd+Z outside a text field does what its
// Undo does (`app-undo.ts`).
import { offerUndo } from "./app-undo";
import ResultLine from "./ResultLine.svelte";

let {
  text,
  onundo,
  busy = false,
  testid,
}: {
  text: string;
  onundo: () => void;
  /** Undo shows but does nothing while the step or its undo runs. */
  busy?: boolean;
  /** For the Undo button. */
  testid?: string;
} = $props();

let box = $state<HTMLElement>();
$effect(() => offerUndo({ run: () => onundo(), busy: () => busy, where: () => box }));
</script>

<div class="undo-line" bind:this={box}>
  <ResultLine {text} />
  <button type="button" class="btn sm" aria-disabled={busy} data-testid={testid} onclick={() => !busy && onundo()}>Undo</button>
</div>

<style>
  .undo-line {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
  }
</style>
