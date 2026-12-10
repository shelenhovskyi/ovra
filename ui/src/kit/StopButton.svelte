<script lang="ts">
// Stop, in one look wherever something runs: the filled stop square on the
// plain button the task header's Stop uses. With `word` it says it beside the
// square (Stop all); without, on a row of something that runs (a task, a
// server, a command), it is the square alone and `label` names what it stops
// for screen readers, with the tooltip `title` (owner, 2026-12-09 and
// 2026-12-10: Stop must look like Stop, not like a checkbox).
import Icon from "../shell/Icon.svelte";

let {
  label,
  word,
  title = word ? undefined : "Stop",
  disabled = false,
  busy = false,
  testid,
  onclick,
}: {
  label?: string;
  word?: string;
  title?: string;
  disabled?: boolean;
  /** Working on it: the button keeps focus and says it is unavailable. */
  busy?: boolean;
  testid?: string;
  onclick: () => void;
} = $props();
</script>

<button
  type="button"
  class="btn sm stop"
  class:icon={!word}
  aria-label={label}
  {title}
  {disabled}
  aria-disabled={busy || undefined}
  data-testid={testid}
  onclick={() => !busy && onclick()}><Icon name="stop" small />{#if word}{word}{/if}</button
>

<style>
  .stop {
    flex: none;
  }
</style>
