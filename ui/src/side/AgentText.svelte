<script lang="ts">
// One file of an agent's folder, read only: its text (highlighted), a picture, or what it is.
import { highlightLines, type Segment } from "../editor/highlight/static";
import { languageFor } from "../editor/languages";
import { editorPrefs } from "../editor/prefs.svelte";
import type { FileContent } from "../lib/protocol";
import ImageView from "../viewers/ImageView.svelte";
import { viewFor } from "../viewers/kind";
import Lines from "../viewers/Lines.svelte";
import { formatSize } from "../viewers/load";
import PatchView from "../viewers/PatchView.svelte";
import TextLine from "../viewers/TextLine.svelte";

let { file }: { file: FileContent } = $props();

const view = $derived(viewFor(file.path, file.body));
const lines = $derived(view.kind === "text" || view.kind === "markdown" ? view.text.split(/\r?\n/) : []);
const fontSize = $derived(editorPrefs.fontSize);
let painted = $state.raw<{ lines: string[]; segments: Segment[][] } | null>(null);
$effect(() => {
  const shown = lines;
  let live = true;
  void highlightLines(languageFor(file.path), shown).then((segments) => {
    if (live) painted = segments && { lines: shown, segments };
  });
  return () => {
    live = false;
  };
});
</script>

{#if view.kind === "text" || view.kind === "markdown"}
  <div class="code" style:--digits={String(lines.length).length} style:--editor-font-size="{fontSize}px">
    <Lines items={lines} label="File text" testid="agent-file-text" rowHeight={fontSize * 1.65} wrap={editorPrefs.wordWrap}>
      {#snippet row(line, i)}
        <TextLine {line} number={i + 1} segments={painted?.lines === lines ? painted.segments[i] : null} />
      {/snippet}
    </Lines>
  </div>
{:else if view.kind === "patch"}
  <PatchView text={view.text} />
{:else if view.kind === "image"}
  <ImageView src={view.src} path={file.path} />
{:else if view.kind === "too_large"}
  <p class="note">Too large to show here ({formatSize(file.size)}).</p>
{:else}
  <p class="note">Not shown: {view.kind === "pdf" ? "a PDF" : `${view.mime}, ${formatSize(file.size)}`}.</p>
{/if}

<style>
  .code {
    height: 100%;
  }
  .code :global(.viewport) {
    padding-top: var(--sp-1);
    font-size: var(--editor-font-size, 13.5px);
  }
  .note {
    margin: 0;
    padding: var(--pad-panel);
    color: var(--text-2);
  }
</style>
