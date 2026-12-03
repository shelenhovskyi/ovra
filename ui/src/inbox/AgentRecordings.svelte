<script lang="ts">
// The recordings the item's agent made of its pages with `browser_record`:
// a short walk through the change, to watch instead of running it. One
// quiet line, absent when there are none; frames load only when opened.
import type { RecordedFrame, RecordingInfo, ReviewItem } from "../lib/protocol";
import type { ReviewInbox } from "./reviews.svelte";
import { recordingCaption, recordingsLabel, seconds } from "./shots";

let { inbox, item }: { inbox: ReviewInbox; item: ReviewItem } = $props();
/** A refresh hands a new item of the same session: only another session resets the player. */
const session = $derived(item.session);

let listed = $state<{ session: string; recordings: RecordingInfo[] } | null>(null);
let open = $state(false);
let chosen = $state<number | null>(null);
/** The chosen recording's frames; `null` while loading, `"failed"` when gone. */
let frames = $state<RecordedFrame[] | null | "failed">(null);
let at = $state(0);
let playing = $state(false);

$effect(() => {
  const asked = session;
  void inbox.changes;
  let live = true;
  inbox
    .recordings(asked)
    .then((recordings) => {
      if (live) listed = { session: asked, recordings };
    })
    .catch(() => {
      // No browser here, or an older core: nothing to show.
      if (live) listed = null;
    });
  return () => {
    live = false;
  };
});

$effect(() => {
  // Another item starts closed.
  void session;
  open = false;
  chosen = null;
});

const recordings = $derived(listed !== null && listed.session === session ? listed.recordings : []);
const shown = $derived(recordings.find((r) => r.id === chosen) ?? recordings.at(-1) ?? null);
/** A refresh of the list must not restart what plays: frames follow the id only. */
const shownId = $derived(shown?.id ?? null);

$effect(() => {
  const id = shownId;
  if (!open || id === null) return;
  const asked = session;
  let live = true;
  frames = null;
  at = 0;
  playing = false;
  inbox
    .recording(asked, id)
    .then((got) => {
      if (!live) return;
      frames = got;
      playing = got.length > 1;
    })
    .catch(() => {
      if (live) frames = "failed";
    });
  return () => {
    live = false;
  };
});

$effect(() => {
  // Each frame stays as long as it did in the page.
  if (!playing || !Array.isArray(frames)) return;
  const now = frames[at];
  const next = frames[at + 1];
  if (!now || !next) {
    playing = false;
    return;
  }
  const timer = setTimeout(() => (at += 1), next.ms - now.ms);
  return () => clearTimeout(timer);
});

function toggle(): void {
  if (!Array.isArray(frames)) return;
  if (!playing && at >= frames.length - 1) at = 0;
  playing = !playing;
}
</script>

{#if recordings.length > 0}
  <section class="recordings" data-testid="inbox-recordings">
    <button
      type="button"
      class="btn quiet sm"
      aria-expanded={open}
      aria-controls="inbox-recording"
      onclick={() => (open = !open)}>{recordingsLabel(recordings)}</button
    >
    {#if open && shown}
      <div id="inbox-recording">
        {#if recordings.length > 1}
          <div class="which">
            {#each recordings as r (r.id)}
              <button
                type="button"
                class="btn quiet sm"
                aria-pressed={r.id === shown.id}
                onclick={() => (chosen = r.id)}>{recordingCaption(r)}</button
              >
            {/each}
          </div>
        {/if}
        {#if frames === "failed"}
          <p>No longer kept</p>
        {:else if frames === null}
          <p>Loading…</p>
        {:else if frames.length === 0}
          <p>The page did not change while it recorded</p>
        {:else}
          {@const frame = frames[at]}
          <figure>
            {#if frame}
              <img
                src={`data:image/jpeg;base64,${frame.jpeg}`}
                alt={`What the agent recorded on ${recordingCaption(shown)}`}
                data-testid="inbox-recording-frame"
              />
            {/if}
            <figcaption>
              {#if frames.length > 1}
                <button type="button" class="btn quiet sm" onclick={toggle}>{playing ? "Pause" : "Play"}</button>
              {/if}
              <span>{seconds(frame?.ms ?? 0)} of {seconds(shown.ms)}</span>
            </figcaption>
          </figure>
        {/if}
      </div>
    {/if}
  </section>
{/if}

<style>
  .recordings {
    margin: var(--sp-2) 0 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .recordings > .btn {
    margin-left: calc(-1 * var(--sp-2));
  }
  .which {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
  .which .btn[aria-pressed="true"] {
    color: var(--text);
  }
  p {
    margin: var(--sp-1) 0 0;
  }
  figure {
    margin: var(--sp-2) 0 0;
  }
  img {
    display: block;
    max-width: 100%;
    max-height: 45vh;
    border: 1px solid var(--separator);
    border-radius: var(--radius-sm);
  }
  figcaption {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    margin-top: 2px;
    font-size: 12px;
  }
</style>
