<script lang="ts">
// The screenshots the item's agent took or showed, as what it saw
// when it checked its work. Tucked away behind one quiet line, absent when
// there are none; images load only when the person opens them.
import type { ReviewItem, ShotInfo } from "../lib/protocol";
import type { ReviewInbox } from "./reviews.svelte";
import { shotCaption, shotsLabel } from "./shots";

let { inbox, item }: { inbox: ReviewInbox; item: ReviewItem } = $props();
/** A refresh hands a new item of the same session: only another session closes them. */
const session = $derived(item.session);

let listed = $state<{ session: string; shots: ShotInfo[] } | null>(null);
let open = $state(false);
/** Loaded images by shot id; `null` while loading, a string with `failed` when gone. */
let images = $state<Record<number, string | null>>({});
let large = $state<number | null>(null);

$effect(() => {
  // Read again whenever the core says an item changed.
  const session = item.session;
  void inbox.changes;
  let live = true;
  inbox
    .shots(session)
    .then((shots) => {
      if (live) listed = { session, shots };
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
  large = null;
  images = {};
});

const shots = $derived(listed !== null && listed.session === item.session ? listed.shots : []);
const shown = $derived(shots.find((s) => s.id === large) ?? null);

$effect(() => {
  if (!open) return;
  const session = item.session;
  for (const shot of shots) {
    if (shot.id in images) continue;
    images[shot.id] = null;
    inbox
      .shot(session, shot.id)
      .then((url) => {
        if (session === item.session) images[shot.id] = url;
      })
      .catch(() => {
        if (session === item.session) images[shot.id] = "failed";
      });
  }
});
</script>

{#if shots.length > 0}
  <section class="shots" data-testid="inbox-shots">
    <button
      type="button"
      class="btn quiet sm"
      aria-expanded={open}
      aria-controls="inbox-shots-list"
      onclick={() => {
        open = !open;
        large = null;
      }}>{shotsLabel(shots.length)}</button
    >
    {#if open}
      <ul id="inbox-shots-list">
        {#each shots as shot (shot.id)}
          {@const src = images[shot.id]}
          <li>
            <button
              type="button"
              class="thumb"
              aria-pressed={large === shot.id}
              title={shot.url}
              onclick={() => (large = large === shot.id ? null : shot.id)}
            >
              {#if src && src !== "failed"}
                <img {src} alt="" />
              {:else}
                <span class="placeholder">{src === "failed" ? "No longer kept" : "Loading…"}</span>
              {/if}
              <span class="caption">{shotCaption(shot)}</span>
            </button>
          </li>
        {/each}
      </ul>
      {#if shown}
        {@const src = images[shown.id]}
        {#if src && src !== "failed"}
          <figure data-testid="inbox-shot-large">
            <img {src} alt={shown.url ? `What the agent saw on ${shotCaption(shown)}` : shotCaption(shown)} />
            {#if shown.url}<figcaption>{shown.url}</figcaption>{/if}
          </figure>
        {/if}
      {/if}
    {/if}
  </section>
{/if}

<style>
  .shots {
    margin: var(--sp-2) 0 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .shots > .btn {
    margin-left: calc(-1 * var(--sp-2));
  }
  ul {
    margin: var(--sp-1) 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
  }
  .thumb {
    display: grid;
    gap: var(--sp-1);
    width: 132px;
    padding: var(--sp-1);
    border: 1px solid var(--separator);
    border-radius: var(--radius-sm);
    background: var(--s1);
    color: var(--text-2);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .thumb[aria-pressed="true"] {
    border-color: var(--accent);
  }
  .thumb img,
  .placeholder {
    width: 100%;
    height: 80px;
    border-radius: calc(var(--radius-sm) - 2px);
    background: var(--s2);
  }
  .thumb img {
    object-fit: cover;
    object-position: top;
  }
  .placeholder {
    display: grid;
    place-items: center;
    font-size: 12px;
  }
  .caption {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
  }
  figure {
    margin: var(--sp-2) 0 0;
  }
  figure img {
    display: block;
    max-width: 100%;
    max-height: 45vh;
    border: 1px solid var(--separator);
    border-radius: var(--radius-sm);
  }
  figcaption {
    margin-top: 2px;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
</style>
