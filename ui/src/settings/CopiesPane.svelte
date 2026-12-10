<script lang="ts">
// Settings > General > Copies on the board (docs/specs/redesign-board.md,
// G3): each task works in its own copy of the project. Says what a new copy
// runs before its agent starts (docs/specs/worktree-setup.md) and lists the
// copies no task uses, which only the person removes.
import Leftovers from "../agents/Leftovers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { useOvra } from "../shell/context";
import AttachmentsField from "./AttachmentsField.svelte";
import CopiesDiskField from "./CopiesDiskField.svelte";
import ReadyCopyField from "./ReadyCopyField.svelte";

const { transport, workspace } = useOvra();
const sessions = agentSessions(transport);
const project = $derived(workspace.project);
const left = $derived(project ? (sessions.leftovers.get(project.id) ?? []) : []);

$effect(() => {
  // A front end without tasks lists no copies.
  if (project) sessions.show(project.id).catch(() => undefined);
});
</script>

<section aria-labelledby="copies-setup" class="group">
  <h3 id="copies-setup">A new copy</h3>
  <div class="box">
    <!-- One sentence; how a copy is made waits behind Learn more (owner 2026-12-06). -->
    <div class="note">
      Each task works in its own copy of the last commit.
      <details class="more">
        <summary>Learn more</summary>
        Before its agent starts, Ovra copies the files named in <code>.worktreeinclude</code> and runs the steps in
        <code>.ovra/worktree.json</code>, for example <code>pnpm install</code>. Without the first, Ovra clones
        <code>node_modules</code>, <code>target</code>, <code>.build</code> and <code>Pods</code>. No agent tool can change
        these files, and a command that names them always asks.
      </details>
    </div>
    {#if project}
      <ReadyCopyField {transport} project={project.id} />
      <CopiesDiskField {transport} project={project.id} />
      <AttachmentsField {transport} project={project.id} />
    {/if}
  </div>
</section>
<section aria-labelledby="copies-left" class="group">
  <h3 id="copies-left">Copies left behind</h3>
  <div class="box">
    {#if project && left.length > 0}
      <Leftovers project={project.id} />
    {:else}
      <p class="note" data-testid="no-leftovers">None.</p>
    {/if}
  </div>
</section>

<style>
  .group + .group {
    margin-top: var(--sp-5);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .note {
    margin: 0;
  }
  code {
    font-family: var(--mono);
  }
  .more {
    display: inline;
  }
  .more summary {
    display: inline;
    color: var(--accent);
    cursor: pointer;
  }
  .more[open] {
    display: block;
    margin-top: var(--sp-2);
    color: var(--text-2);
  }
  .more[open] summary {
    display: block;
    margin-bottom: var(--sp-1);
  }
</style>
