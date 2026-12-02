<script lang="ts">
// Settings > General > Copies: keep one copy of the project made and set up
// ahead, which the next task takes (docs/specs/ready-copy.md). Shown only for
// projects whose copies run setup steps; its size shows once it is made.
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

async function set(on: boolean): Promise<void> {
  try {
    const { data } = await transport.call({ method: "orchestration.set_ready", params: { project, on } });
    ready = data;
  } catch {
    // The switch shows what the core still says.
    if (ready) ready = { ...ready };
  }
}
</script>

{#if ready?.needed}
  <div class="xrow">
    <span class="text">
      <label for="ready-copy">Keep a copy ready</label>
      <span class="hint" id="ready-copy-why" data-testid="ready-copy-hint"
        >{ready.on && ready.state === "ready" && ready.disk
          ? `The next task starts in it, set up. Uses ${diskLabel(ready.disk)}.`
          : "The next task starts in it, set up."}</span
      >
    </span>
    <input
      id="ready-copy"
      type="checkbox"
      role="switch"
      checked={ready.on}
      onchange={(event) => void set(event.currentTarget.checked)}
      aria-describedby="ready-copy-why"
      data-testid="ready-copy"
    />
  </div>
{/if}
