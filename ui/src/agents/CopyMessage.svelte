<script lang="ts">
// A message's Copy button, beside its Reply: Copy (formatted) or Copy as
// Markdown, from a small menu under it (copy-menu.ts). The message around
// it carries `data-copy-message`.
import Icon from "../shell/Icon.svelte";
import { openCopyMenu, type SourceOf } from "./copy-menu";

/** How long the button says it copied (ms). */
const COPIED_MS = 1500;

let { sourceOf }: { sourceOf: SourceOf } = $props();
let copied = $state(false);
let timer: ReturnType<typeof setTimeout> | undefined;

function open(event: MouseEvent): void {
  const button = event.currentTarget as HTMLElement;
  const box = button.getBoundingClientRect();
  openCopyMenu({ x: box.left, y: box.bottom + 4, returnFocus: button }, button, sourceOf, () => {
    copied = true;
    clearTimeout(timer);
    timer = setTimeout(() => (copied = false), COPIED_MS);
  });
}
</script>

<button
  type="button"
  class="btn quiet sm icon"
  data-find-skip
  data-testid="copy-message"
  title={copied ? "Copied" : "Copy this message (C)"}
  aria-label={copied ? "Copied" : "Copy this message"}
  aria-haspopup="menu"
  onclick={open}><Icon name={copied ? "check" : "copy"} small /></button
>
