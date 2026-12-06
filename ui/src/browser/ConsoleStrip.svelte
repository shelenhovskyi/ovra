<script lang="ts">
// The errors and warnings the page logged, under it: nothing while there are
// none, else one quiet line that opens them, with "Ask the agent to fix"
// (a line in the reply box, sent by the person) and Clear. Read every few
// seconds while the page can be seen. A line whose stack reaches a file of
// the project by a source map opens it at that line.
import type { ConsoleLine, PageInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { browserPicks } from "./picks.svelte";

/** How often the lines are read while the page shows. */
const EVERY_MS = 3000;

let { page, visible }: { page: PageInfo; visible: boolean } = $props();

const { transport, workspace } = useOvra();
const picks = browserPicks(transport);
let lines = $state<ConsoleLine[]>([]);
/** Lines up to this one were cleared. */
let since = $state(0);
let open = $state(false);

const errors = $derived(lines.filter((l) => l.level === "error").length);
const label = $derived(
  [
    errors > 0 && `${errors} ${errors === 1 ? "error" : "errors"}`,
    lines.length > errors && `${lines.length - errors} ${lines.length - errors === 1 ? "warning" : "warnings"}`,
  ]
    .filter(Boolean)
    .join(", "),
);

$effect(() => {
  if (!visible) return;
  const id = page.id;
  const from = since;
  let live = true;
  const read = () =>
    transport
      .call({ method: "browser.console", params: { page: id, since: from } })
      .then(({ data }) => {
        if (live) lines = data.lines;
      })
      .catch(() => {
        // The page closed, or an older core: nothing to show.
      });
  void read();
  const timer = setInterval(read, EVERY_MS);
  return () => {
    live = false;
    clearInterval(timer);
  };
});

/** The innermost call in a file of the project: a path the core takes (as `RelPath`), not a dependency's. */
function place(line: ConsoleLine) {
  return line.stack?.map((frame) => frame.source).find((s) => s && inProject(s.path));
}

function inProject(path: string): boolean {
  const parts = path.split("/").filter((p) => p !== "" && p !== ".");
  return (
    parts.length > 0 &&
    !path.startsWith("/") &&
    !path.includes("\\") &&
    !path.includes("\0") &&
    !parts[0]?.includes(":") &&
    !parts.some((p) => p === ".." || p === "node_modules")
  );
}

function clear(): void {
  since = lines.at(-1)?.n ?? since;
  lines = [];
  open = false;
}

function ask(): void {
  picks.ask(page.session, `Fix the errors the page ${page.id} logged in its console (browser_console).`);
  clear();
}
</script>

{#if lines.length > 0}
  <section class="console" data-testid="browser-console">
    <button
      type="button"
      class="btn quiet sm disclose"
      class:error={errors > 0}
      aria-expanded={open}
      onclick={() => (open = !open)}>{label}</button
    >
    {#if open}
      <ol aria-label="Errors and warnings the page logged">
        {#each lines as line (line.n)}
          {@const at = place(line)}
          <li class={line.level}>
            {line.text}
            {#if at}
              <button
                type="button"
                class="place"
                title="Open in the editor"
                onclick={() => workspace.openFile(at.path, "edit", { line: at.line, from: at.column - 1, to: at.column - 1 })}
                >{at.path}:{at.line}</button
              >
            {/if}
          </li>
        {/each}
      </ol>
      <div class="actions">
        <button type="button" class="btn sm" onclick={ask}>Ask the agent to fix</button>
        <button type="button" class="btn quiet sm" onclick={clear}>Clear</button>
      </div>
    {/if}
  </section>
{/if}

<style>
  .console {
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .console > .btn {
    margin-left: calc(-1 * var(--sp-2));
  }
  .btn.error {
    color: var(--danger);
  }
  ol {
    margin: var(--sp-1) 0 0;
    padding: 0;
    list-style: none;
    max-height: 30vh;
    overflow: auto;
    font-family: var(--mono);
    font-size: 12px;
  }
  li {
    padding: 2px 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    border-bottom: 1px solid var(--separator);
  }
  li.error {
    color: var(--danger);
  }
  .place {
    display: block;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--accent);
    text-decoration: underline;
    cursor: pointer;
  }
  .actions {
    display: flex;
    gap: var(--btn-gap);
    margin-top: var(--sp-1);
  }
</style>
