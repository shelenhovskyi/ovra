<script lang="ts">
// A tool server's screen under its call in the task conversation (MCP Apps,
// docs/specs/mcp-apps.md, ADR 0041). Its page comes from an origin of its
// own on this computer's loopback, framed with `sandbox` and no `allow`
// features; it talks to Ovra only through the bridge, and only this frame's
// window at that origin is heard. Where the task's network is limited it
// waits for the person's press; once the session ends it says Closed. A
// frame that loads a second page (the screen navigated away) is removed.
import { untrack } from "svelte";
import type { Screen } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { ScreenBridge } from "./bridge";
import { screens } from "./screens.svelte";

let {
  screen,
  draft,
}: {
  screen: Screen;
  /** Puts a screen's message into the task's reply box if it is empty; false if not. */
  draft: (text: string) => boolean;
} = $props();

const { transport } = useOvra();
const all = screens(transport);
let frame = $state<HTMLIFrameElement>();
let height = $state(160);
/** The person hid it with Hide screen. */
let hidden = $state(false);
/** It loaded a page other than its own: removed until Reload. */
let left = $state(false);
/** Bumped by Reload: a new frame, a new bridge. */
let load = $state(0);
let loads = 0;
let bridge: ScreenBridge | null = null;
const origin = $derived(new URL(screen.url).origin);
const runs = $derived(all.runs(screen) && !hidden && !left);

/** A press waits for the screen to let go: the frame stays until it did. */
let leaving = $state(false);

/** Lets the screen go, then removes its frame as `then` says. */
async function letGo(then: () => void): Promise<void> {
  leaving = true;
  await bridge?.teardown();
  bridge = null;
  then();
  leaving = false;
}

function reload(): void {
  void letGo(() => {
    left = false;
    load += 1;
  });
}

function hide(): void {
  void letGo(() => (hidden = true));
}

function loaded(): void {
  loads += 1;
  if (loads > 1) {
    // Its own page loads once; anything after is somewhere else: it goes at once.
    bridge = null;
    left = true;
  }
}

$effect(() => {
  void load;
  const target = frame;
  const at = origin;
  if (!runs || !target) return;
  loads = 0;
  const { id, session, server } = untrack(() => screen);
  const made = new ScreenBridge(server, {
    post: (message) => target.contentWindow?.postMessage(message, at),
    call: async (method, params) =>
      (await transport.call({ method: "apps.call", params: { session, screen: id, method, params } })).data,
    data: async () => (await transport.call({ method: "apps.data", params: { session, screen: id } })).data,
    theme: () => (document.documentElement.dataset.scheme === "light" ? "light" : "dark"),
    width: () => Math.round(target.getBoundingClientRect().width),
    resize: (h) => (height = h),
    // Right after the person clicked in the screen: it holds focus and the click is still fresh.
    activated: () => document.activeElement === target && navigator.userActivation?.isActive === true,
    draft: (text) => untrack(() => draft)(text),
    open: async (url) => {
      await transport.call({ method: "open.url", params: { url } });
    },
  });
  bridge = made;
  const listen = (event: MessageEvent) => {
    if (event.source !== target.contentWindow || event.origin !== at) return;
    void made.receive(event.data);
  };
  window.addEventListener("message", listen);
  return () => {
    window.removeEventListener("message", listen);
    if (bridge === made) bridge = null;
  };
});
</script>

<div class="screen" data-testid="tool-screen">
  <div class="head">
    <span class="from">From {screen.server}</span>
    {#if screen.closed}<span class="flag">Closed</span>{/if}
    {#if (runs || left) && !screen.closed}
      <button type="button" class="btn quiet sm" disabled={leaving} onclick={reload}>Reload</button>
    {/if}
    {#if runs}<button type="button" class="btn quiet sm" disabled={leaving} onclick={hide}>Hide screen</button>{/if}
  </div>
  {#if runs}
    {#key load}<iframe
        bind:this={frame}
        src={screen.url}
        title="{screen.server} screen"
        sandbox="allow-scripts allow-same-origin allow-forms"
        referrerpolicy="no-referrer"
        style:height="{height}px"
        onload={loaded}
      ></iframe>{/key}
  {:else if left}
    <p class="flag">The screen left its page.</p>
  {:else}
    <button
      type="button"
      class="btn sm"
      title={screen.ask_first
        ? `Its page can reach the internet past this task's network limits${screen.hosts.length ? `: ${screen.hosts.join(", ")}` : ""}.`
        : undefined}
      onclick={() => {
        hidden = false;
        all.show(screen);
      }}>Show screen</button
    >
  {/if}
</div>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin-block: var(--sp-1);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
  }
  .from {
    flex: 1;
    color: var(--text-2);
    font: var(--t-small);
  }
  .flag {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .screen > .btn {
    align-self: flex-start;
  }
  iframe {
    width: 100%;
    max-height: 640px;
    background: white;
    border: 1px solid var(--separator);
    border-radius: var(--r-xs);
  }
</style>
