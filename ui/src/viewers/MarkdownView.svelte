<script lang="ts">
import { useOvra } from "../shell/context";
import { addCopyButtons } from "./code-copy";
import { resolveLink } from "./links";
import { exists, loadView } from "./load";
import { renderMarkdown } from "./markdown";
import { drawDiagrams } from "./mermaid";
import { paintCodeBlocks } from "./paint-code";

let {
  text,
  path,
  open,
  notify,
}: { text: string; path: string; open: (path: string) => void; notify: (message: string) => void } = $props();

const { transport, workspace } = useOvra();

const html = $derived(renderMarkdown(text));
let root = $state<HTMLElement | null>(null);

// Project images referenced by the document are read through the core. Each
// image is requested once; a result for an image no longer shown is dropped.
$effect(() => {
  void html;
  const project = workspace.project?.id;
  // Pictures of a document outside the project are not read (no project to read them from).
  if (!root || !project || path.startsWith("/")) return;
  for (const img of root.querySelectorAll<HTMLImageElement>("img[data-src]")) {
    const link = resolveLink(path, img.dataset.src ?? "");
    img.removeAttribute("data-src");
    if (link.kind !== "file") continue;
    void loadView(transport, project, link.path).then((result) => {
      if (root?.contains(img) && "view" in result && result.view.kind === "image") img.src = result.view.src;
    });
  }
});

// Code blocks with a known language get the editor's colours.
$effect(() => {
  void html;
  if (!root) return;
  paintCodeBlocks(root);
  addCopyButtons(root);
  drawDiagrams(root);
});

function onclick(event: MouseEvent) {
  const anchor = (event.target as Element).closest("a");
  if (!anchor) return;
  // The viewer never navigates the window away from the IDE.
  event.preventDefault();
  const link = resolveLink(path, anchor.getAttribute("href") ?? "");
  if (link.kind === "file") void openFile(link.path);
  else if (link.kind === "web") void openWeb(link.url);
  else if (link.kind === "anchor") root?.querySelector(`[id="${CSS.escape(link.id)}"]`)?.scrollIntoView();
  else notify("This link cannot be opened from Ovra.");
}

async function openFile(target: string) {
  // A document outside the project (an absolute path, or one from `~/`): `open` reads the target and says if it is gone.
  if (/^~?\//.test(path)) {
    open(target);
    return;
  }
  const project = workspace.project?.id;
  if (!project) return;
  if (await exists(transport, project, target)) open(target);
  else notify(`The link points to ${target}, which was not found.`);
}

async function openWeb(url: string) {
  notify(`Opening ${url} in your browser…`);
  try {
    await transport.call({ method: "open.url", params: { url } });
  } catch {
    notify(`Could not open ${url} in a browser.`);
  }
}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<article class="markdown" data-testid="markdown-view" aria-label="Preview of {path.slice(path.lastIndexOf('/') + 1)}" bind:this={root} {onclick}>
  <!-- Safe: renderMarkdown escapes raw HTML and drops unsafe URLs. -->
  {@html html}
</article>

<style>
  .markdown {
    max-width: 820px;
    padding: var(--sp-5) var(--sp-8);
    line-height: 1.6;
    font-size: 14px;
    /* A long code span, link or table cell wraps: nothing pushes the preview
       wider than its pane. A code block scrolls inside itself instead. */
    overflow-wrap: anywhere;
  }
  .markdown :global(a) {
    color: var(--accent);
  }
  .markdown :global(code) {
    font-family: var(--mono);
    font-size: var(--fs-ui);
    /* The text's colour as a tint: it shows on any surface, a table cell too. */
    background: color-mix(in srgb, var(--text) 11%, transparent);
    padding: 1px var(--sp-1);
    border-radius: var(--radius-xs);
  }
  /* --s1, not --s3: comments in code keep 4.5:1 on it. */
  .markdown :global(pre) {
    background: var(--s1);
    padding: var(--sp-3) var(--sp-4);
    border-radius: var(--radius);
    overflow: auto;
    overflow-wrap: normal;
  }
  .markdown :global(pre.diagram) {
    /* The diagram's labels in the text's font, not the code's. */
    font-family: var(--font);
    white-space: normal;
    text-align: center;
  }
  .markdown :global(.diagram-svg svg) {
    max-width: 100%;
    height: auto;
  }
  .markdown :global(.diagram-note) {
    display: block;
    margin-bottom: var(--sp-2);
    font-family: var(--font);
    color: var(--text-2);
  }
  .markdown :global(pre code) {
    background: none;
    padding: 0;
  }
  .markdown :global(table) {
    border-collapse: collapse;
  }
  .markdown :global(th),
  .markdown :global(td) {
    border: 1px solid var(--s4);
    padding: var(--sp-1) var(--sp-3);
  }
  .markdown :global(blockquote) {
    margin: 0;
    padding-left: var(--sp-3);
    border-left: 3px solid var(--s3);
    color: var(--text-2);
  }
  .markdown :global(img) {
    max-width: 100%;
  }
  /* A document's headings stay under the window's own titles: a file never outranks its page. */
  .markdown :global(h1),
  .markdown :global(h2) {
    font-weight: 600;
  }
  .markdown :global(h1) {
    font: var(--t-title2);
  }
  .markdown :global(h2) {
    font: var(--t-title3);
  }
</style>
