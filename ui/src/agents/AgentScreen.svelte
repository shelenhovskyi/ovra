<script lang="ts">
// The terminal of a session that runs Claude in a terminal
// (`docs/specs/claude-terminal-fallback.md`): Claude asks there, so the
// person answers on this screen. It shows the core's screen and sends keys
// and its size back; Shift+Tab leaves it.
import "@xterm/xterm/css/xterm.css";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { untrack } from "svelte";
import type { SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { attachScreen, resizeScreen, typeKeys } from "./screen";

const { session, ended, agent }: { session: SessionId; ended: boolean; agent: string } = $props();
const { transport } = useOvra();

let host: HTMLDivElement;
let term: Terminal | undefined = $state();

/** xterm draws its own colours, so it gets the theme tokens' values. */
function colours(): { background: string; foreground: string; cursor: string } {
  const css = getComputedStyle(document.documentElement);
  const token = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  return { background: token("--s1", "black"), foreground: token("--text", "white"), cursor: token("--text", "white") };
}

$effect(() =>
  untrack(() => {
    const t = new Terminal({
      fontFamily:
        getComputedStyle(document.documentElement).getPropertyValue("--mono").trim() ||
        'ui-monospace, "SF Mono", Menlo, Consolas, monospace',
      fontSize: 13,
      lineHeight: 1.2,
      scrollback: 5000,
      theme: colours(),
    });
    const fit = new FitAddon();
    t.loadAddon(fit);
    t.open(host);
    t.attachCustomKeyEventHandler((event) => {
      // Shift+Tab is the way out of the screen (WCAG 2.1.2).
      if (event.type === "keydown" && event.code === "Tab" && event.shiftKey) {
        event.preventDefault();
        t.blur();
        host.closest<HTMLElement>("[data-screen-leave]")?.focus();
        return false;
      }
      return true;
    });
    t.textarea?.setAttribute("aria-describedby", `agent-screen-${session}-hint`);
    const subs = [
      t.onData((data) => typeKeys(transport, session, data)),
      t.onResize(({ cols, rows }) => resizeScreen(transport, session, { cols, rows })),
    ];
    const detach = attachScreen(transport, session, { write: (data) => t.write(data), reset: () => t.reset() });
    const refit = () => {
      const dims = fit.proposeDimensions();
      if (dims && dims.cols > 0 && dims.rows > 0 && (dims.cols !== t.cols || dims.rows !== t.rows)) {
        t.resize(dims.cols, dims.rows);
      }
    };
    refit();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(refit);
    observer?.observe(host);
    term = t;
    return () => {
      observer?.disconnect();
      detach();
      for (const sub of subs) sub.dispose();
      t.dispose();
    };
  }),
);

$effect(() => {
  if (term) term.options.disableStdin = ended;
});
</script>

<section class="screen" aria-label="{agent}'s terminal" data-testid="agent-screen" tabindex="-1" data-screen-leave>
  <p class="hint" id="agent-screen-{session}-hint">
    {ended
      ? `${agent} ran in a terminal.`
      : `${agent} runs in a terminal and asks here: answer in it. A message you send waits there until you press Enter. Shift+Tab leaves it.`}
  </p>
  <div class="host" bind:this={host}></div>
</section>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: var(--sp-2) 0;
  }
  .hint {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .host {
    height: 320px;
    padding: var(--sp-2) 0 0 var(--sp-3);
    background: var(--s1);
    border-radius: var(--r-md);
    overflow: hidden;
  }
</style>
