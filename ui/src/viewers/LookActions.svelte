<script lang="ts">
// The Look's own actions (owner, 2026-12-09: "the preview lacks copy and the
// like"), as Quick Look keeps them: Copy in sight, the rest under More. Copy
// takes what the Look shows (look-copy.ts); More hands the file to another
// app, shows it in Finder, copies it as a file or its path, and switches a
// picture between fitting the window and its actual size. Items that do not
// apply are left out: a task's copy of a file has no place in Finder, a
// picture an agent looked at has no path at all.
// The menu opens inside the Look: the window's context menu lies under a
// modal dialog.
import { absolutePath } from "../editor/context-menu";
import { isApple } from "../keys/shortcut";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import { filesOut } from "../lib/files-out.svelte";
import { type FileHost, openInDefaultApp, openWithApp } from "../menu/file-items";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { revealLabel } from "../tree/ops";
import type { View } from "./kind";
import { copiable, copyView } from "./look-copy";
import type { Peek } from "./peek.svelte";

let {
  peek,
  view,
  actual = $bindable(false),
  onnotice,
}: {
  peek: Peek;
  /** What the Look shows; null while it reads, or for a video. */
  view: View | null;
  /** A picture at its actual size, rather than fitting the window. */
  actual?: boolean;
  /** Says what failed, above the file. */
  onnotice: (message: string) => void;
} = $props();

const { transport, workspace } = useOvra();

let open = $state(false);
let copied = $state(false);
let timer: ReturnType<typeof setTimeout> | undefined;

/** Copy's shortcut on this computer, for the tooltip. */
const copyKeys = isApple() ? "⌘C" : "Ctrl+C";

/** The project's own file this is (not a task's copy), with its project's folder. */
const own = $derived.by(() => {
  const project = workspace.project;
  return peek.project && project?.id === peek.project ? { id: project.id, root: project.root } : null;
});

/** Copies what the Look shows, and says so on the button for a moment. */
export function copy(): void {
  if (!view || !copiable(view)) return;
  copyView(view).then(
    () => {
      onnotice("");
      copied = true;
      announce("Copied");
      clearTimeout(timer);
      timer = setTimeout(() => (copied = false), 1500);
    },
    () => onnotice("Could not copy."),
  );
}

/** Copies the file's full path, where it has one. */
export function copyPath(): void {
  const path = own ? absolutePath(own.root, peek.path) : peek.outside ? peek.path : null;
  if (path !== null) text(path);
}

function text(value: string): void {
  void navigator.clipboard?.writeText(value).then(
    () => announce("Copied"),
    () => onnotice("Could not copy."),
  );
}

type Item = { label: string; keys?: string; run: () => void };

const items = $derived.by((): Item[][] => {
  const outside = peek.outside;
  const host: FileHost | null = own && { transport, project: own.id, fail: onnotice };
  const away: Item[] = [];
  if (host) {
    away.push({ label: "Open in default app", run: () => void openInDefaultApp(host, peek.path) });
    if (transport.filesOut?.pickApp) away.push({ label: "Open with…", run: () => void openWithApp(host, peek.path) });
    away.push({
      label: revealLabel(),
      run: () =>
        void transport
          .call({ method: "open.reveal", params: { project: host.project, path: peek.path } })
          .catch(() => onnotice(`Could not show ${peek.path}.`)),
    });
  } else if (outside) {
    away.push({
      label: revealLabel(),
      run: () => void outside.reveal().catch(() => onnotice("Could not show this file.")),
    });
  }
  const copies: Item[] = [];
  if (own && transport.filesOut)
    copies.push({
      label: "Copy file",
      run: () => void filesOut.copy(transport, own.id, [peek.path]).catch(() => onnotice("Could not copy.")),
    });
  if (own || outside) copies.push({ label: "Copy path", keys: "Alt+Mod+C", run: copyPath });
  // A task's copy, or a file of the project: its place in the project; not what an agent looked at.
  if (!outside && (own || peek.beside)) copies.push({ label: "Copy relative path", run: () => text(peek.path) });
  const size: Item[] =
    view?.kind === "image" ? [{ label: actual ? "Fit to window" : "Actual size", run: () => (actual = !actual) }] : [];
  return [away, copies, size].filter((group) => group.length > 0);
});

function shortcut(keys: string): string {
  return isApple() ? keys.replace("Alt+", "⌥").replace("Mod+", "⌘") : keys.replace("Mod+", "Ctrl+");
}

function close(): void {
  open = false;
}
</script>

{#if view && copiable(view)}
  <button
    type="button"
    class="btn quiet icon"
    aria-label={copied ? "Copied" : "Copy"}
    title="Copy ({copyKeys})"
    data-testid="quick-look-copy"
    onclick={copy}><Icon name={copied ? "check" : "copy"} small /></button
  >
{/if}
{#if items.length > 0}
  <div class="more">
    <button
      type="button"
      class="btn quiet icon"
      aria-label="More"
      title="More"
      aria-haspopup="menu"
      aria-expanded={open}
      data-testid="quick-look-more"
      onclick={() => (open = !open)}><Icon name="more" small /></button
    >
    {#if open}
      <div class="place" {@attach inside}>
        <Popover label="More" onclose={close}>
          <div role="menu" aria-label="More">
            {#each items as group, g (g)}
              {#if g > 0}<div class="separator" role="separator"></div>{/if}
              {#each group as item (item.label)}
                <button
                  type="button"
                  role="menuitem"
                  onclick={() => {
                    close();
                    item.run();
                  }}
                  >{item.label}{#if item.keys}<kbd aria-hidden="true">{shortcut(item.keys)}</kbd>{/if}</button
                >
              {/each}
            {/each}
          </div>
        </Popover>
      </div>
    {/if}
  </div>
{/if}

<style>
  .more {
    position: relative;
  }
  .place {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 2;
    margin-top: var(--sp-1);
  }
  [role="menu"] {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    min-width: calc(var(--sp-16) * 3.5);
  }
  [role="menuitem"] {
    display: flex;
    align-items: center;
    gap: var(--sp-4);
    min-height: var(--row);
    padding: 0 var(--sp-3);
    font: var(--t-small);
    color: var(--text);
    text-align: left;
    white-space: nowrap;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
  }
  [role="menuitem"]:hover,
  [role="menuitem"]:focus-visible {
    background: var(--sel);
  }
  kbd {
    margin-left: auto;
    font: inherit;
    color: var(--text-2);
  }
  .separator {
    height: 1px;
    margin: var(--sp-1) var(--sp-2);
    background: var(--separator);
  }
</style>
