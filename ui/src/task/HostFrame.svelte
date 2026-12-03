<script lang="ts">
// A dev server that runs without a sandbox, on the host's loopback (macOS for
// now, `host_url`): its page in a frame, cut off from Ovra (another origin,
// `sandbox`, CSP `frame-src http://localhost:*`), with Reload and Open in
// browser for the person's own browser; in the app, New window shows it in a
// window of its own (`app/src/preview.rs`), as cut off from Ovra.
import type { ServerInfo } from "../lib/protocol/servers";
import { useOvra } from "../shell/context";

let { server, url }: { server: ServerInfo; url: string } = $props();

const { transport } = useOvra();
let frame = $state<HTMLIFrameElement>();
let error = $state<string | null>(null);

function reload(): void {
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
</script>

<div class="host" data-testid="host-frame">
  <div class="bar">
    <span class="url" title={url}>{url}</span>
    <button type="button" class="btn quiet sm" onclick={reload}>Reload</button>
    {#if transport.openPreview}
      <button type="button" class="btn quiet sm" onclick={() => void openWindow()}>New window</button>
    {/if}
    <button type="button" class="btn quiet sm" onclick={() => void openOutside()}>Open in browser</button>
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <iframe
    bind:this={frame}
    src={url}
    title="{server.name} preview"
    sandbox="allow-scripts allow-forms allow-same-origin"
    referrerpolicy="no-referrer"
  ></iframe>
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
