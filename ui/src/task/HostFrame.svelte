<script lang="ts">
// A page served on the host's loopback in a frame, cut off from Ovra (another
// origin, `sandbox`, CSP `frame-src http://localhost:*`): a dev server that
// runs without a sandbox (`host_url`), or a task's own page without a server
// (`servers.page`). Reload and Open in browser for the person's own browser;
// in the app, New window shows it in a window of its own (`app/src/preview.rs`),
// as cut off from Ovra. A task's page also offers Point at: the person clicks
// an element of the page and its place goes into the task's reply box. The
// page's own script of Ovra's (`crates/servers/src/pages/live.js`) answers
// only through `postMessage`, to this frame alone, and only what was asked.
// A task's page under a sandbox runs no script (`scripts` false): it stays
// in this frame, in the app alone, whose CSP keeps it on this computer.
import { browserPicks } from "../browser/picks.svelte";
import type { SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { pointedWords } from "./pages";

let {
  name,
  url,
  session = null,
  page = null,
  scripts = true,
}: {
  name: string;
  url: string;
  /** The task whose reply box takes what the person points at; without it, no Point at. */
  session?: SessionId | null;
  /** The page's path in the project, for the words that go to the reply box. */
  page?: string | null;
  /** Whether the page's scripts run; without them, no Point at and nowhere but this frame. */
  scripts?: boolean;
} = $props();

const { transport } = useOvra();
const picks = browserPicks(transport);
let frame = $state<HTMLIFrameElement>();
let error = $state<string | null>(null);
let pointing = $state(false);
const origin = $derived(new URL(url).origin);

function reload(): void {
  pointing = false;
  if (frame) frame.src = url;
}

async function attempt(action: () => Promise<unknown>): Promise<void> {
  error = null;
  try {
    await action();
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  }
}

function openOutside(): Promise<void> {
  return attempt(() => transport.call({ method: "open.url", params: { url } }));
}

function openWindow(): Promise<void> {
  return attempt(async () => transport.openPreview?.(url));
}

function point(on: boolean): void {
  pointing = on;
  frame?.contentWindow?.postMessage({ ovra: "pick", on }, origin);
}

$effect(() => {
  const listen = (event: MessageEvent) => {
    if (!frame || event.source !== frame.contentWindow || event.origin !== origin) return;
    const data: unknown = event.data;
    // Heard only while the person points: a page cannot fill the reply box by itself.
    if (!pointing || typeof data !== "object" || data === null || !("ovra" in data)) return;
    pointing = false;
    if (data.ovra === "picked" && session && "pick" in data && typeof data.pick === "object" && data.pick) {
      picks.ask(session, pointedWords(page ?? url, data.pick));
    }
  };
  window.addEventListener("message", listen);
  return () => window.removeEventListener("message", listen);
});
</script>

<div class="host" data-testid="host-frame">
  <div class="bar">
    <span class="url" title={url}>{url}</span>
    {#if session && scripts}
      <button
        type="button"
        class="btn quiet sm"
        aria-pressed={pointing}
        title="Click a part of the page to tell the agent about it"
        onclick={() => point(!pointing)}>Point at</button
      >
    {/if}
    <button type="button" class="btn quiet sm" onclick={reload}>Reload</button>
    {#if scripts}
      {#if transport.openPreview}
        <button type="button" class="btn quiet sm" onclick={() => void openWindow()}>New window</button>
      {/if}
      <button type="button" class="btn quiet sm" onclick={() => void openOutside()}>Open in browser</button>
    {/if}
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if !scripts && !transport.openPreview}
    <!-- In a browser tab nothing keeps the frame on this computer: under a sandbox the page shows in the app only. -->
    <p class="error">While agents run in a sandbox, their pages show in the Ovra app only.</p>
  {:else}
  <iframe
    bind:this={frame}
    src={url}
    title="{name} preview"
    sandbox={scripts ? "allow-scripts allow-forms allow-same-origin" : ""}
    allow="fullscreen"
    referrerpolicy="no-referrer"
    onload={() => (pointing = false)}
  ></iframe>
  {/if}
</div>

<style>
  .host {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--sp-2);
    min-height: 0;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
  }
  .url {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    font: var(--t-small);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  iframe {
    flex: 1;
    min-height: 240px;
    background: white;
    border: 1px solid var(--separator);
    border-radius: var(--r-xs);
  }
  .error {
    margin: 0;
    color: var(--danger);
    font: var(--t-small);
  }
</style>
