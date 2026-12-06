<script lang="ts">
// Settings > General > Copies: keep one copy of the project made and set up
// ahead, which the next task takes (docs/specs/ready-copy.md). Shown only for
// projects whose copies run setup steps; its size shows once it is made.
// Without steps, the ones Ovra suggests from the lockfiles, used in one press.
import { diskLabel } from "../agents/resources";
import type { ProjectId, ReadyCopy } from "../lib/protocol";
import type { Transport } from "../lib/transport";

const { transport, project }: { transport: Transport; project: ProjectId } = $props();

let ready = $state<ReadyCopy | null>(null);

$effect(() => {
  ready = null;
  const asked = project;
  transport
    .call({ method: "orchestration.ready", params: { project: asked } })
    .then(({ data }) => {
      if (asked === project) ready = data;
    })
    // A front end without tasks keeps no copy.
    .catch(() => undefined);
});

let failed = $state("");

async function useSetup(): Promise<void> {
  failed = "";
  try {
    const { data } = await transport.call({ method: "orchestration.use_setup", params: { project } });
    ready = data;
  } catch (e) {
    failed = e instanceof Error ? e.message : String(e);
  }
}

async function set(input: HTMLInputElement): Promise<void> {
  try {
    const { data } = await transport.call({
      method: "orchestration.set_ready",
      params: { project, on: input.checked },
    });
    ready = data;
  } catch {
    // The switch shows what the core still says.
    if (ready) input.checked = ready.on;
  }
}
</script>

{#if ready && !ready.needed && ready.suggested?.length}
  <div class="xrow" data-testid="setup-suggested">
    <span class="text" title="Saved as .ovra/worktree.json. Each task's copy runs it before its agent starts.">
      Prepare copies with
      {#each ready.suggested as step, i (i)}{#if i > 0},{/if}
        <code>{step.join(" ")}</code>{/each}
      {#if failed}<span class="hint" role="alert">{failed}</span>{/if}
    </span>
    <button type="button" class="btn sm" onclick={() => void useSetup()} data-testid="setup-use">Use</button>
  </div>
{:else if ready?.needed}
  <div class="xrow">
    <span class="text">
      <label for="ready-copy" title="Ovra sets up the next task's copy ahead, so its agent starts at once."
        >Keep a copy ready</label
      >
      {#if ready.on && ready.state === "ready" && ready.disk}
        <span class="hint" data-testid="ready-copy-hint">Uses {diskLabel(ready.disk)}.</span>
      {/if}
    </span>
    <input
      id="ready-copy"
      type="checkbox"
      role="switch"
      checked={ready.on}
      onchange={(event) => void set(event.currentTarget)}
      data-testid="ready-copy"
    />
  </div>
{/if}
