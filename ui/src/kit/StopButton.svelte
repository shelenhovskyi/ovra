<script lang="ts">
// Stop on a row of something that runs (a task, a server, a command): a round
// button with the stop square, like the Coordinator's Stop, so it reads as a
// stop control and not as one more word (owner, 2026-12-09). `label` names
// what it stops for screen readers; the tooltip says Stop, or `title`.
import Icon from "../shell/Icon.svelte";

let {
  label,
  title = "Stop",
  disabled = false,
  onclick,
}: { label: string; title?: string; disabled?: boolean; onclick: () => void } = $props();
</script>

<button type="button" class="btn icon sm stop" aria-label={label} {title} {disabled} {onclick}><Icon name="stop" small /></button>

<style>
  .stop {
    flex: none;
  }
</style>
