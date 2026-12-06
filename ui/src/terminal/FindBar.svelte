<script lang="ts" module>
import type { ISearchOptions, ISearchResultChangeEvent } from "@xterm/addon-search";

/** The part of xterm's search addon the bar uses. */
export type TerminalSearch = {
  findNext(term: string, options?: ISearchOptions): boolean;
  findPrevious(term: string, options?: ISearchOptions): boolean;
  clearDecorations(): void;
  onDidChangeResults(listener: (event: ISearchResultChangeEvent) => void): { dispose(): void };
};
</script>

<script lang="ts">
// Find in one terminal's output and scrollback: the find bar the
// conversations use (kit/FindField), over the terminal's top right corner.
import { onDestroy } from "svelte";
import FindField from "../kit/FindField.svelte";

let {
  search,
  decorations,
  onclose,
}: {
  search: TerminalSearch;
  /** How matches are highlighted; also what makes the addon count them. */
  decorations: ISearchOptions["decorations"];
  /** Escape or the close button: the view hides the bar and focuses the terminal. */
  onclose: () => void;
} = $props();

let field = $state<FindField>();
let query = $state("");
let results = $state<ISearchResultChangeEvent | null>(null);

$effect(() => {
  const sub = search.onDidChangeResults((event) => (results = event));
  return () => sub.dispose();
});
onDestroy(() => search.clearDecorations());

/** Focuses the search text with it selected. */
export function focus(): void {
  field?.focus();
}

function find(backwards: boolean, incremental = false): void {
  if (!query) return;
  const options = { decorations, incremental };
  if (backwards) search.findPrevious(query, options);
  else search.findNext(query, options);
}

function changed(value: string): void {
  query = value;
  if (query) return find(false, true);
  search.clearDecorations();
  results = null;
}

const count = $derived.by(() => {
  if (!query || !results) return "";
  if (results.resultCount === 0) return "No results";
  // -1: more matches than the addon highlights.
  if (results.resultIndex < 0) return `${results.resultCount}+ results`;
  return `${results.resultIndex + 1} of ${results.resultCount}`;
});
</script>

<div class="spot">
  <FindField
    bind:this={field}
    label="Find in terminal"
    value={query}
    {count}
    canStep={!!query && (results?.resultCount ?? 1) > 0}
    onquery={changed}
    onstep={(by) => find(by < 0)}
    {onclose}
  />
</div>

<style>
  .spot {
    position: absolute;
    top: 6px;
    right: 14px;
    z-index: 10;
  }
</style>
