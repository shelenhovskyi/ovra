<script lang="ts">
// The microphone beside Send in a message box (docs/specs/on-device.md):
// press, speak, press again. The words land where the caret was, and change
// as the computer hears better. Typing or sending stops it. Only where the
// computer can take dictation by itself.
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { dictation, placed } from "./dictation.svelte";

let {
  value = $bindable(),
  field,
  key,
}: { value: string; field: HTMLTextAreaElement | undefined; key: string } = $props();

const { transport } = useOvra();
const dictate = dictation(transport);
const on = $derived(dictate.listening === key);

function press(): void {
  const at = field?.selectionStart ?? value.length;
  const before = value.slice(0, at);
  const after = value.slice(field?.selectionEnd ?? at);
  // What this box last wrote: a change of the field since stops listening.
  let written = value;
  void dictate.toggle(key, (heard) => {
    if (value !== written) {
      dictate.stop();
      return;
    }
    written = placed(before, heard, after);
    value = written;
  });
  field?.focus();
}

// A box that goes away while it listens stops it.
$effect(() => () => {
  if (dictate.listening === key) dictate.stop();
});
</script>

{#if dictate.can}
  <button
    type="button"
    class="btn quiet icon msg-plus msg-mic"
    class:on
    aria-label={on ? "Stop dictating" : "Dictate"}
    aria-pressed={on}
    title={on ? "Stop dictating" : "Dictate: speak, the words go in here"}
    data-testid="dictate"
    onclick={press}><Icon name="mic" /></button
  >
{/if}

