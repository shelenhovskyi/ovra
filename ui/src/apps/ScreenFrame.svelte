<script lang="ts">
// A tool server's screen under its call in the task conversation (MCP Apps,
// docs/specs/mcp-apps.md, ADR 0041). Its page comes from an origin of its
// own on this computer's loopback, framed with `sandbox` and no `allow`
// features; it talks to Ovra only through the bridge, and only this frame's
// window at that origin is heard. Where the task's network is limited it
// waits for the person's press; once the session ends it says Closed.
import type { Screen, SessionId } from "../lib/protocol";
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
let asText = $state(false);
/** Bumped by Reload: a new frame, a new bridge. */
let load = $state(0);
const origin = $derived(new URL(screen.url).origin);
const runs = $derived(all.runs(screen) && !asText);

function call(session: SessionId, method: string, params: unknown): Promise<unknown> {
  return transport
    .call({ method: "apps.call", params: { session, screen: screen.id, method, params } })
    .then(({ data }) => data);
}

$effect(() => {
  void load;
  const target = frame;
  if (!runs || !target) return;
  const post = (message: unknown) => target.contentWindow?.postMessage(message, origin);
  const bridge = new ScreenBridge(screen.server, {
    post,
    call: (method, params) => call(screen.session, method, params),
    data: async () =>
      (await transport.call({ method: "apps.data", params: { session: screen.session, screen: screen.id } })).data,
    theme: () => (document.documentElement.dataset.scheme === "light" ? "light" : "dark"),
    width: () => Math.round(target.getBoundingClientRect().width),
    resize: (h) => (height = h),
    // The person is in the screen: they clicked it and nothing else since.
    activated: () => document.activeElement === target,
    draft,
    open: async (url) => {
      await transport.call({ method: "open.url", params: { url } });
    },
  });
  const listen = (event: MessageEvent) => {
    if (event.source !== target.contentWindow || event.origin !== origin) return;
    void bridge.receive(event.data);
  };
  window.addEventListener("message", listen);
  return () => {
    bridge.teardown();
    window.removeEventListener("message", listen);
  };
});
</script>

<div class="screen" data-testid="tool-screen">
  <div class="head">
    <span class="from">From {screen.server}</span>
    {#if screen.closed}<span class="flag">Closed</span>{/if}
    {#if runs}
      <button type="button" class="btn quiet sm" onclick={() => (load += 1)}>Reload</button>
    {/if}
    {#if all.runs(screen)}
      <button type="button" class="btn quiet sm" aria-pressed={asText} onclick={() => (asText = !asText)}
        >Show as text</button
      >
    {/if}
  </div>
  {#if runs}
    {#key load}<iframe
        bind:this={frame}
        src={screen.url}
        title="{screen.server} screen"
        sandbox="allow-scripts allow-same-origin allow-forms"
        referrerpolicy="no-referrer"
        style:height="{height}px"
      ></iframe>{/key}
  {:else if !asText}
    <button
      type="button"
      class="btn sm"
      title={screen.ask_first
        ? `Its page can reach the internet past this task's network limits${screen.hosts.length ? `: ${screen.hosts.join(", ")}` : ""}.`
        : undefined}
      onclick={() => all.show(screen)}>Show screen</button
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
