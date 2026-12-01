<script lang="ts">
// A file's diff in a narrow place (the task's decision): added and removed
// lines only, with the hunks apart. Reviews shows the full diff with its tools.
let { patch }: { patch: string } = $props();

/** Lines after this many say how many more, and Reviews has them all. */
const MAX_LINES = 400;

type Line = { kind: "add" | "del" | "ctx" | "gap"; text: string };

const lines = $derived.by((): Line[] => {
  const out: Line[] = [];
  let inHunk = false;
  for (const line of patch.split("\n")) {
    if (line.startsWith("@@")) {
      if (out.length > 0) out.push({ kind: "gap", text: "⋯" });
      inHunk = true;
    } else if (!inHunk || line.startsWith("\\")) {
      // File headers and "No newline at end of file".
    } else if (line.startsWith("+")) out.push({ kind: "add", text: line.slice(1) });
    else if (line.startsWith("-")) out.push({ kind: "del", text: line.slice(1) });
    else if (line.startsWith("diff ")) inHunk = false;
    else out.push({ kind: "ctx", text: line.slice(1) });
  }
  while (out.at(-1)?.kind === "ctx" && out.at(-1)?.text === "") out.pop();
  return out;
});
</script>

<pre class="mini-diff" data-testid="mini-diff">{#each lines.slice(0, MAX_LINES) as line, n (n)}<span class={line.kind}
      ><span class="sign" aria-hidden="true">{line.kind === "add" ? "+" : line.kind === "del" ? "−" : " "}</span
      >{#if line.kind === "add"}<span class="visually-hidden">Added: </span>{:else if line.kind === "del"}<span
          class="visually-hidden">Removed: </span
        >{/if}{line.text}</span
    >{"\n"}{/each}{#if lines.length > MAX_LINES}<span class="gap">{lines.length - MAX_LINES} more lines in Reviews</span
    >{/if}</pre>

<style>
  .mini-diff {
    margin: 0;
    padding: var(--sp-2) 0;
    font: 12px / 1.5 var(--mono);
    white-space: pre;
    overflow-x: auto;
  }
  .mini-diff > span {
    display: inline-block;
    min-width: 100%;
    padding-right: var(--sp-2);
  }
  .sign {
    display: inline-block;
    width: 2ch;
    text-align: center;
    color: var(--text-3);
  }
  .add {
    background: var(--ok-soft);
  }
  .del {
    background: var(--danger-soft);
  }
  .gap {
    color: var(--text-3);
    padding-left: 2ch;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
