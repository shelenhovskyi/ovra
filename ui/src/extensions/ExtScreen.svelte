<script lang="ts">
// The place of an extension's screen (docs/specs/extensions.md, level 4).
// The app lays the screen's own webview over this element and keeps it on
// it; while something of this page is drawn over the place (a menu, the
// palette, a sheet), the screen hides. A link the screen asks to open
// waits here, with its host, for the person's press.
import { untrack } from "svelte";
import type { ProjectId } from "../lib/protocol";
import type { ScreenPlace } from "../lib/transport";
import { useOvra } from "../shell/context";
import { windowZoom } from "../shell/zoom.svelte";
import { opened, opening } from "./screen-choice";

let {
  project,
  path,
  ext,
  unsaved,
  onchanged,
  onclosed,
}: {
  project: ProjectId;
  path: string;
  ext: string;
  /** The editor's unsaved text of the file, read once as the screen opens. */
  unsaved: () => string | null;
  /** The screen changed the file: its whole new text. */
  onchanged: (text: string) => void;
  /** The app closed the screen (its extension went off). */
  onclosed: () => void;
} = $props();

const { transport } = useOvra();

/** Ovra's colour and type tokens a screen gets, so it can look like Ovra. */
const TOKENS = [
  "--page",
  "--s0",
  "--s1",
  "--s2",
  "--s3",
  "--text",
  "--text-2",
  "--text-3",
  "--accent",
  "--accent-ink",
  "--danger",
  "--warn",
  "--ok",
  "--separator",
  "--font",
  "--mono",
  "--fs-ui",
  "--r-control",
];

let place = $state<HTMLElement | null>(null);
let link = $state<{ url: string; host: string } | null>(null);
let failed = $state("");

function theme(): Record<string, string> {
  const style = getComputedStyle(document.documentElement);
  const tokens: Record<string, string> = {};
  for (const name of TOKENS) {
    const value = style.getPropertyValue(name).trim();
    if (value && value.length <= 200) tokens[name] = value;
  }
  return tokens;
}

/** Whether something of the page lies over a point of `el`. */
function covered(el: HTMLElement, rect: DOMRect): boolean {
  const inset = 2;
  const points: [number, number][] = [
    [rect.left + rect.width / 2, rect.top + rect.height / 2],
    [rect.left + inset, rect.top + inset],
    [rect.right - inset, rect.top + inset],
    [rect.left + inset, rect.bottom - inset],
    [rect.right - inset, rect.bottom - inset],
  ];
  return points.some(([x, y]) => {
    const hit = document.elementFromPoint?.(x, y) ?? null;
    return hit !== null && hit !== el && !el.contains(hit);
  });
}

/** The place in the window's pixels, or null while hidden or covered. */
function where(el: HTMLElement): ScreenPlace | null {
  const rect = el.getBoundingClientRect();
  if (rect.width < 1 || rect.height < 1 || covered(el, rect)) return null;
  const zoom = windowZoom.level;
  return { x: rect.left * zoom, y: rect.top * zoom, width: rect.width * zoom, height: rect.height * zoom };
}

$effect(() => {
  const screens = transport.screens;
  const el = place;
  if (!screens || !el) return;
  const file = { project, path, ext };
  failed = "";
  let n: number | null = null;
  let live = true;
  let last = "";
  let frame = 0;
  const update = () => {
    frame = 0;
    if (n === null) return;
    const at = where(el);
    const key = JSON.stringify(at);
    if (key === last) return;
    last = key;
    void screens.place(n, at).catch(() => {});
  };
  const soon = () => {
    if (!frame) frame = requestAnimationFrame(update);
  };
  const off = screens.onMessage((message) => {
    if (message.n !== n) return;
    if (message.changed !== undefined) onchanged(message.changed);
    if (message.link) link = message.link;
    if (message.closed) {
      n = null;
      onclosed();
    }
  });
  opening(file.path);
  // Read once: the screen's own changes make the text unsaved, and the zoom
  // moves it later through `place`.
  const [text, at] = untrack(() => [unsaved(), where(el) ?? { x: 0, y: 0, width: 1, height: 1 }] as const);
  screens
    .open({ ...file, text, theme: theme(), at })
    .then((number) => {
      opened();
      if (!live) {
        void screens.close(number).catch(() => {});
        return;
      }
      n = number;
      soon();
    })
    .catch((err: unknown) => {
      opened();
      if (live) failed = err instanceof Error ? err.message : String(err);
    });
  const resized = new ResizeObserver(soon);
  resized.observe(el);
  const drawn = new MutationObserver(soon);
  drawn.observe(document.body, { childList: true, subtree: true, attributes: true });
  window.addEventListener("resize", soon);
  window.addEventListener("scroll", soon, true);
  return () => {
    live = false;
    off();
    resized.disconnect();
    drawn.disconnect();
    window.removeEventListener("resize", soon);
    window.removeEventListener("scroll", soon, true);
    if (frame) cancelAnimationFrame(frame);
    if (n !== null) void screens.close(n).catch(() => {});
    link = null;
  };
});

async function openLink(): Promise<void> {
  const url = link?.url;
  link = null;
  if (url) await transport.call({ method: "open.url", params: { url } }).catch(() => {});
}
</script>

<div class="screen">
  {#if link}
    <p class="ask" role="status" data-testid="screen-link">
      <span>Open {link.host}?</span>
      <button type="button" class="btn sm" onclick={openLink}>Open</button>
      <button type="button" class="btn quiet sm" onclick={() => (link = null)}>Not now</button>
    </p>
  {/if}
  {#if failed}
    <p class="note" role="alert">{failed}</p>
  {/if}
  <div class="place" bind:this={place} data-testid="screen-place"></div>
</div>

<style>
  .screen {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .ask {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    margin: 0;
    padding: var(--sp-1) var(--sp-4);
    font-size: var(--fs-ui);
  }
  .ask span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .place {
    flex: 1;
    min-height: 0;
  }
  .note {
    padding: var(--sp-3) var(--sp-4);
    margin: 0;
    color: var(--danger);
  }
</style>
