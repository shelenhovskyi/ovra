<script lang="ts">
// Settings > General, in the desktop app on macOS and Linux: installs the
// `ovra` command, which opens folders and files from a terminal
// (`app/src/cli.rs`). Says so when terminals will not find it yet.
import { untrack } from "svelte";
import type { ShellCommandState } from "../lib/transport";
import { useOvra } from "../shell/context";

/** The line that puts `~/.local/bin` on a shell's PATH. */
const EXPORT = 'export PATH="$HOME/.local/bin:$PATH"';

const { transport } = useOvra();
let shown = $state<ShellCommandState | null>(null);
let error = $state<string | null>(null);
let busy = $state(false);
let copied = $state(false);

$effect(() => {
  let gone = false;
  void untrack(() => transport.shellCommand)
    ?.status()
    .then(
      (now) => {
        if (!gone) shown = now;
      },
      () => {},
    );
  return () => {
    gone = true;
  };
});

async function run(action: "install" | "remove"): Promise<void> {
  const command = transport.shellCommand;
  if (!command || busy) return;
  busy = true;
  error = null;
  try {
    shown = await command[action]();
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    busy = false;
  }
}

async function copy(): Promise<void> {
  await navigator.clipboard.writeText(EXPORT).then(
    () => (copied = true),
    () => {},
  );
}
</script>

{#if shown}
  <div class="xrow" data-testid="command-line">
    <span class="text">
      <span id="command-line-label">Command line</span>
      {#if shown.installed && !shown.on_path}
        <span class="hint">
          ~/.local/bin is not on your PATH. Add <code>{EXPORT}</code> to your shell's profile.
          <button type="button" class="btn quiet sm" onclick={() => void copy()}>{copied ? "Copied" : "Copy"}</button>
        </span>
      {/if}
    </span>
    <button
      type="button"
      class="btn sm"
      disabled={busy}
      aria-describedby="command-line-label"
      onclick={() => void run(shown?.installed ? "remove" : "install")}
      >{#if shown.installed}Remove{:else}Install <code>ovra</code> command{/if}</button
    >
  </div>
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
{/if}

<style>
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
