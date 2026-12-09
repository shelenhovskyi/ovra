<script lang="ts">
// One numbered line of a read-only file view (Viewer, Quick Look): the number
// in the editor's gutter place, then the code. Where `Lines` wraps, a long
// line goes on under its own indentation plus two columns, as in the editor
// (editor/wrap-indent.ts).
import Code from "../editor/highlight/Code.svelte";
import type { Segment } from "../editor/highlight/static";
import { editorPrefs } from "../editor/prefs.svelte";
import { hangOf, leadOf } from "../editor/wrap-indent";
import { splitSegments } from "./lines";

let {
  line,
  number,
  segments,
  linked = false,
}: { line: string; number: number; segments: readonly Segment[] | null | undefined; linked?: boolean } = $props();
// The indentation and the first character stay on the first row (leadOf).
const keep = $derived(leadOf(line));
const parts = $derived(segments ? splitSegments(segments, keep) : null);
</script>

<div class="text-line" class:linked data-line={number}>
  <span class="text" style:--hang={hangOf(line, editorPrefs.tabSize)} style:tab-size={editorPrefs.tabSize}>{#if keep}<span class="lead"><Code text={line.slice(0, keep)} segments={parts?.[0]} /></span
    >{/if}<Code text={line.slice(keep)} segments={parts?.[1]} /></span>
</div>

<style>
  .text-line {
    display: flex;
    padding-right: var(--sp-4);
  }
  .linked {
    background: var(--accent-soft);
  }
  /* The editor's gutters: line numbers (16 px before, 12 after), git markers (8 px), then 6 px. */
  .text-line::before {
    content: attr(data-line) / "";
    flex: none;
    box-sizing: content-box;
    min-width: calc(var(--digits) * 1ch);
    padding: 0 var(--sp-6) 0 var(--sp-4);
    text-align: right;
    color: var(--text-2);
    user-select: none;
  }
  .lead {
    white-space: pre;
  }
  .text {
    min-width: 0;
    padding-left: var(--hang);
    text-indent: calc(-1 * var(--hang));
  }
</style>
