<script lang="ts">
// One line of text that is cut when it does not fit, with all of it in the
// tooltip. The cut is at the end; `middle` keeps the end in sight instead
// (a path's file name, a branch's last part).
let { text, middle = false }: { text: string; middle?: boolean } = $props();

/** How many characters of the end a middle cut keeps. */
const TAIL = 12;

const line = $derived(text.replace(/\s+/g, " "));
const head = $derived(middle && line.length > TAIL * 2 ? line.slice(0, -TAIL) : line);
const tail = $derived(line.slice(head.length));
</script>

<span class="cut" title={text}
  ><span class="head">{head}</span>{#if tail}<span class="tail">{tail}</span>{/if}</span
>

<style>
  .cut {
    display: inline-flex;
    min-width: 0;
    max-width: 100%;
    /* Not nowrap: a space at the cut must stay. */
    white-space: pre;
  }
  .head {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tail {
    flex: none;
  }
</style>
