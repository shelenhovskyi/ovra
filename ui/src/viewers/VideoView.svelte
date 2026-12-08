<script lang="ts">
// A video an agent made, played in the look (owner, 2026-12-08): read from
// the core in parts (`fs.read_part`), joined into one blob the page plays.
import type { FilePart } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { formatSize } from "./load";

let { path, read }: { path: string; read: (offset: number) => Promise<FilePart> } = $props();

/** Past this the video stays in its own app: holding it here would take too much memory. */
const MOST = 512 * 1024 * 1024;

const name = $derived(path.slice(path.lastIndexOf("/") + 1));
let src = $state<string | null>(null);
let loaded = $state(0);
let size = $state<number | null>(null);
let error = $state("");

$effect(() => {
  const from = read;
  let live = true;
  let url: string | null = null;
  src = null;
  loaded = 0;
  size = null;
  error = "";
  void (async () => {
    const parts: BlobPart[] = [];
    let mime = "video/mp4";
    let total = Number.POSITIVE_INFINITY;
    let at = 0;
    while (at < total) {
      const part = await from(at);
      if (!live) return;
      if (part.size > MOST) {
        error = `Too large to play here (${formatSize(part.size)}).`;
        return;
      }
      total = part.size;
      size = part.size;
      mime = part.mime;
      const bytes = Uint8Array.from(atob(part.base64), (c) => c.charCodeAt(0));
      // The file shrank while it was read: what came is all there is.
      if (bytes.length === 0) break;
      parts.push(bytes);
      at += bytes.length;
      loaded = at;
    }
    url = URL.createObjectURL(new Blob(parts, { type: mime }));
    src = url;
  })().catch((err: unknown) => {
    if (!live) return;
    if (err instanceof CoreError && err.code === "not_found") error = "This video is gone.";
    else if (err instanceof CoreError) error = `Can't play this video: ${err.error.message}.`;
    else error = "Not connected to Ovra's core, so this video cannot be read right now.";
  });
  return () => {
    live = false;
    if (url) URL.revokeObjectURL(url);
  };
});
</script>

<figure class="video" data-testid="video-view" aria-label="Video {name}">
  {#if error}
    <p class="note" data-testid="quick-look-error">{error}</p>
  {:else if src}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video {src} controls autoplay playsinline onerror={() => (error = "This video cannot be played here.")}></video>
  {:else}
    <p class="note">Loading {name}…{#if size}&nbsp;{Math.floor((loaded / size) * 100)}%{/if}</p>
  {/if}
</figure>

<style>
  .video {
    margin: 0;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--sp-3);
    box-sizing: border-box;
    background: var(--s1);
  }
  video {
    max-width: 100%;
    max-height: 100%;
    border-radius: var(--r-control);
    background: black;
  }
  .note {
    margin: 0;
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
</style>
