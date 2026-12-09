<script lang="ts">
// Status-bar item for the open project's language servers (docs/specs/lsp.md):
// hidden while there is nothing to say, otherwise a button that opens a small
// panel with each server, whether it is sandboxed, why it failed, a Stop
// button, and the servers that are not installed. Escape closes it.
// Code navigation is off for a language until the person turns it on: when
// the shown file's language has a server that is installed, or one of Ovra's
// own that one command installs, "Turn on code navigation" starts it (typing
// the install into a terminal first if needed), with "Don't offer again" for
// that language. Stopping a server turns its language off again. A failed or unsandboxed server
// still shows its item next to the offer.
import { tick, untrack } from "svelte";
import { serverLanguageFor } from "../editor/lsp/server-languages";
import { focusMain } from "../editor/open-files.svelte";
import { listCommands } from "../keys/commands";
import { runCommand } from "../keys/keybindings";
import StopButton from "../kit/StopButton.svelte";
import type { KnownServer, ServerInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { openTerminalIn } from "../terminal/open-in";
import { languageServers, runnableInstall } from "./servers.svelte";
import { swiftSetup } from "./swift-setup";

const { transport, workspace } = useOvra();
const lsp = languageServers(transport);

let opened = $state(false);
let button = $state<HTMLButtonElement>();
let panel = $state<HTMLElement>();
let stopError = $state<string | null>(null);
let stopped = $state<string | null>(null);

const servers = $derived(lsp.servers);
const untrusted = $derived(lsp.status?.trusted === false);
// The shown file's language decides what the item names.
const shownLanguage = $derived(workspace.openPath ? serverLanguageFor(workspace.openPath) : null);
// Without a file of a served language on screen, a missing server counts while none runs.
const shownHint = $derived(
  shownLanguage ? lsp.hints.find((k) => k.language === shownLanguage) : servers.length === 0 ? lsp.hints[0] : undefined,
);
const shownServer = $derived(servers.find((s) => s.language === shownLanguage));
/** The shown file's server, when one press can turn its navigation on (or it is being installed). */
const offer = $derived(
  untrusted || !shownLanguage
    ? null
    : (lsp.offers.find((k) => k.language === shownLanguage) ??
        (lsp.installing.has(shownLanguage) || lsp.settingUp.has(shownLanguage)
          ? lsp.status?.known.find((k) => k.language === shownLanguage)
          : null) ??
        null),
);
// The "!" means a server that failed or runs unsandboxed; a missing one says "not installed" instead.
const attention = $derived.by(() => {
  if (servers.some((s) => s.state === "failed")) return servers.length > 1 ? "one failed" : "failed";
  if (servers.some((s) => s.sandbox === null)) return "runs without a sandbox";
  return null;
});
const visible = $derived(servers.length > 0 || lsp.hints.length > 0 || (untrusted && lsp.needed.size > 0));
const label = $derived.by(() => {
  if (untrusted) return "Code hints off";
  // Beside the offer, the item speaks only of the servers that need attention.
  if (shownHint && !offer) return `${shownHint.name} not installed`;
  if (shownServer) return servers.length > 1 ? `${shownServer.name} +${servers.length - 1}` : shownServer.name;
  if (servers.length === 1) return servers[0]?.name ?? "";
  if (servers.length > 1) return `${servers.length} language servers`;
  return "Language servers";
});
// Needed ones first: those are what the person just ran into.
const missing = $derived([...lsp.hints, ...lsp.missing.filter((k) => !lsp.hints.includes(k))]);

// Again when trust changes: it decides whether servers may start.
$effect(() => {
  const project = workspace.project?.id ?? null;
  void workspace.project?.trusted;
  untrack(() => void lsp.show(project));
});

$effect(() => {
  if (!visible && opened) opened = false;
});

function stateText(server: ServerInfo): string {
  if (server.state === "starting") return "Starting";
  if (server.state === "running") return "Running";
  if (server.state === "failed") return "Failed";
  return "Stopped";
}

async function toggle(): Promise<void> {
  if (opened) {
    close();
    return;
  }
  opened = true;
  stopError = null;
  stopped = null;
  await tick();
  panel?.querySelector<HTMLElement>("h2")?.focus();
}

function close(): void {
  opened = false;
  button?.focus();
}

async function stop(server: ServerInfo): Promise<void> {
  try {
    await lsp.turnOff(server.language);
    stopError = null;
    stopped = `Stopped ${server.name}. Code navigation for ${server.language} files is off until you turn it on again.`;
  } catch (err) {
    stopError = `Could not stop ${server.name}: ${err instanceof Error ? err.message : String(err)}`;
  }
  // The item goes away with its last server: focus goes back to the editor then.
  await tick();
  if (panel?.isConnected) panel.querySelector<HTMLElement>("h2")?.focus();
  else if (button?.isConnected) button.focus();
  else await focusMain();
}

/**
 * Turns code navigation on for `known`'s language, installing its server
 * first when it is missing; Swift in an Xcode project gets its build server
 * set up first (swift-setup.ts), and turns on once that holds.
 */
async function turnOn(known: KnownServer): Promise<void> {
  const project = workspace.project;
  if (known.language === "swift" && known.path !== null && project) {
    const setup = await swiftSetup(transport, project.id, project.root).catch(() => null);
    if (setup) {
      run(setup);
      lsp.watchSetup(known.language, async () => (await swiftSetup(transport, project.id, project.root)) === null);
      return;
    }
  }
  lsp.turnOn(known.language);
  if (known.path === null) install(known);
}

/** Types `command` into a terminal of the project, shown in the side. */
function run(command: string): void {
  openTerminalIn("", { run: command });
  workspace.setSide({ open: true, tab: "terminal", scope: "project" });
  opened = false;
}

/** Types the server's install command into a terminal of the project; the server starts once it is found. */
function install(known: KnownServer): void {
  run(known.install);
  lsp.watchInstall(known.language);
}

/** The command that opens the project's trust card, while its panel is mounted. */
function trustCommand() {
  return listCommands().find((c) => c.id === "projects.review_trust");
}

function reviewTrust(): void {
  const command = trustCommand();
  opened = false;
  if (command) void runCommand(command);
}

/** Closes the panel when focus or a click goes elsewhere, without taking focus back. */
function onFocusout(event: FocusEvent): void {
  const next = event.relatedTarget;
  if (next instanceof Node && (panel?.contains(next) || button?.contains(next))) return;
  if (next) opened = false;
}

$effect(() => {
  if (!opened) return;
  const away = (event: Event) => {
    const target = event.target;
    if (target instanceof Node && !panel?.contains(target) && !button?.contains(target)) opened = false;
  };
  // Focus can leave the page from the panel (Tab past the last control) and come back elsewhere.
  window.addEventListener("pointerdown", away, true);
  window.addEventListener("focusin", away, true);
  return () => {
    window.removeEventListener("pointerdown", away, true);
    window.removeEventListener("focusin", away, true);
  };
});

function onKeydown(event: KeyboardEvent): void {
  if (event.code !== "Escape") return;
  event.preventDefault();
  event.stopPropagation();
  close();
}
</script>

{#if offer || visible}
<div class="lsp">
{#if offer}
  <div class="offer" data-testid="lsp-offer">
    {#if lsp.installing.has(offer.language)}
      <span class="item" role="status">Installing {offer.name}…</span>
    {:else if lsp.settingUp.has(offer.language)}
      <span class="item" role="status">Setting up {offer.name}…</span>
    {:else}
      <button
        type="button"
        class="item turn-on"
        title={offer.path
          ? `Starts ${offer.name} for Go to definition, hover and Find references`
          : `Installs ${offer.name} (${offer.install}) for Go to definition, hover and Find references`}
        onclick={() => void turnOn(offer)}>Turn on code navigation</button
      >
      <button
        type="button"
        class="item"
        aria-label={`Don't offer ${offer.name} again`}
        data-testid="lsp-offer-dismiss"
        onclick={() => lsp.decline(offer.language)}>Don't offer again</button
      >
    {/if}
  </div>
{/if}
<!-- A failed or unsandboxed server is never hidden behind the offer. -->
{#if visible && (!offer || attention)}
    <button
      type="button"
      class="item"
      data-testid="lsp-status"
      aria-expanded={opened}
      aria-controls="lsp-panel"
      aria-label={attention ? `${label}, ${attention}` : label}
      title={attention ? `Language server ${attention}` : undefined}
      bind:this={button}
      onclick={() => void toggle()}
    >
      {#if attention}<span class="mark" aria-hidden="true">!</span>{/if}{label}
    </button>
    <!-- Trusting the project is what turns the servers on. -->
    {#if untrusted && trustCommand()}
      <button type="button" class="item turn-on" data-testid="lsp-turn-on" onclick={reviewTrust}>Turn on</button>
    {/if}
    {#if opened}
      <div
        id="lsp-panel"
        class="panel"
        role="dialog"
        aria-labelledby="lsp-title"
        tabindex="-1"
        data-testid="lsp-panel"
        bind:this={panel}
        onkeydown={onKeydown}
        onfocusout={onFocusout}
      >
        <h2 id="lsp-title" tabindex="-1">Language servers</h2>
        <!-- The title stays; only what is under it scrolls. -->
        <div class="scroll">
        {#if untrusted}
          <p class="muted" data-testid="lsp-untrusted">
            Language servers run this project's code, so they start only in trusted projects.
          </p>
          {#if trustCommand()}
            <button class="btn sm" type="button" onclick={reviewTrust}>Check and trust…</button>
          {/if}
        {/if}
        {#if lsp.error}
          <p class="error" role="alert">Could not read the language servers: {lsp.error}</p>
        {/if}
        {#if stopError}
          <p class="error" role="alert">{stopError}</p>
        {/if}
        {#if stopped}
          <p class="muted" role="status">{stopped}</p>
        {/if}
        {#if servers.length > 0}
          <ul aria-label="Running language servers">
            {#each servers as server (server.id)}
              <li data-testid="lsp-server">
                <div class="row">
                  <strong>{server.name}</strong>
                  <span class="muted">{server.language}</span>
                  <span class="muted">{stateText(server)}</span>
                  {#if server.state === "starting" || server.state === "running"}
                    <StopButton label={`Stop ${server.name}`} onclick={() => void stop(server)} />
                  {/if}
                </div>
                {#if server.sandbox === null}
                  <p class="warn" data-testid="lsp-unsandboxed">
                    Runs without a sandbox: it can read and change your files and reach the network.
                  </p>
                {:else}
                  <p class="muted">
                    In the sandbox: reads the project, writes only its own cache, no network ({server.sandbox}).
                  </p>
                {/if}
                {#if server.state === "failed"}
                  <p class="error" data-testid="lsp-reason">{server.reason}</p>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
        {#if missing.length > 0}
          <h3>Not installed</h3>
          <ul aria-label="Not installed">
            {#each missing as known (known.language)}
              <li data-testid="lsp-missing">
                <div class="row">
                  <strong>{known.name}</strong>
                  <span class="muted">{known.language}</span>
                  {#if !untrusted && runnableInstall(known)}
                    {#if lsp.installing.has(known.language)}<span class="muted" role="status">Installing…</span>{/if}
                    <!-- Stays while it waits: a failed install is pressed again, never typed by hand. -->
                    <button class="btn sm" type="button" aria-label={`Install ${known.name}`} onclick={() => void turnOn(known)}
                      >Install</button
                    >
                  {/if}
                </div>
                <code>{known.install}</code>
              </li>
            {/each}
          </ul>
        {/if}
        </div>
      </div>
    {/if}
{/if}
</div>
{/if}

<style>
  .lsp {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    margin-left: auto;
  }
  .offer {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  button {
    font: inherit;
    padding: 2px var(--sp-3);
    color: var(--text);
    background: var(--s3);
    border: 1px solid transparent;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  button:hover {
    background: var(--s4);
  }
  .item {
    background: none;
    color: inherit;
  }
  .item:hover {
    background: var(--s3);
  }
  .turn-on {
    color: var(--accent);
  }
  h2:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .mark {
    margin-right: var(--sp-1);
    font-weight: 600;
    color: var(--warn);
  }
  .panel {
    position: absolute;
    right: 0;
    bottom: calc(100% + 6px);
    z-index: 80;
    display: flex;
    flex-direction: column;
    width: 380px;
    max-height: 60vh;
    padding: var(--sp-3) var(--sp-4);
    background: var(--s4);
    border-radius: var(--radius);
    box-shadow: var(--card-shadow);
    color: var(--text);
    font-size: var(--fs-ui);
  }
  .scroll {
    min-height: 0;
    overflow-y: auto;
  }
  h2 {
    flex: none;
    margin: 0 0 var(--sp-2);
    font-size: 14px;
    font-weight: 600;
  }
  h3 {
    margin: var(--sp-3) 0 var(--sp-1);
    font-size: var(--fs-ui);
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: var(--sp-1) 0;
    padding: 0;
  }
  li {
    padding: var(--sp-2) 0;
  }
  .row {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
  }
  .row strong {
    font-weight: 500;
  }
  .row button {
    margin-left: auto;
  }
  p {
    margin: 2px 0;
  }
  .muted {
    color: var(--text-2);
  }
  .warn {
    color: var(--warn);
  }
  .error {
    color: var(--danger);
  }
  code {
    display: block;
    margin-top: var(--sp-1);
    padding: var(--sp-1) var(--sp-2);
    border-radius: var(--radius-sm);
    background: var(--s3);
    font-size: var(--fs-ui-sm);
    user-select: all;
    overflow-wrap: anywhere;
  }
  @media (forced-colors: active) {
    .panel {
      border: 1px solid CanvasText;
    }
  }
</style>
