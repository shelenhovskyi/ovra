<script lang="ts">
// The current branch, and under it the branch menu (it moves nothing) to
// switch to another local branch or create one.
import { tick, untrack } from "svelte";
import type { RepoStatus } from "../lib/protocol";
import Icon from "../shell/Icon.svelte";
import BranchMenu from "./BranchMenu.svelte";
import type { GitModel } from "./model.svelte";

let { model, status }: { model: GitModel; status: RepoStatus } = $props();

let open = $state(false);
let creating = $state(false);
let toggleButton = $state<HTMLElement>();
let menu = $state<BranchMenu>();

const label = $derived(
  status.branch ??
    (status.head ? `No branch, at commit ${status.head.slice(0, 7)} (detached HEAD)` : "No branch (detached HEAD)"),
);

function toggle(): void {
  open = !open;
  creating = false;
}

// "Git: switch branch…" and "Git: new branch…" from the palette.
$effect(() => {
  const wanted = model.branchMenu;
  if (!wanted) return;
  untrack(async () => {
    model.branchMenu = null;
    if (!open) {
      open = true;
      creating = wanted === "create";
    } else if (wanted === "create") creating = true;
    else {
      await tick();
      menu?.focus();
    }
  });
});
</script>

<div class="branch">
  <button
    type="button"
    class="current"
    data-testid="git-branch"
    title={label}
    aria-expanded={open}
    aria-controls="git-branch-menu"
    bind:this={toggleButton}
    onclick={toggle}
  >
    <Icon name="branch" small />
    <span class="visually-hidden">Branch:</span>
    <span class="label">{label}</span>
    <Icon name="chevron" small />
  </button>
  {#if !status.head}
    <p class="upstream">No commits yet.</p>
  {/if}
  {#if open}
    <BranchMenu
      bind:this={menu}
      bind:creating
      source={model}
      id="git-branch-menu"
      anchor={toggleButton}
      onclose={() => {
        open = false;
        creating = false;
      }}
    />
  {/if}
</div>

<style>
  .branch {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .current {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    width: 100%;
    min-width: 0;
    /* Its text, not its hover fill, sits on the panel's text line. */
    margin-inline-start: calc(-1 * var(--sp-2));
    padding: var(--sp-1) var(--sp-2);
    font: inherit;
    font-weight: 600;
    color: var(--text);
    text-align: left;
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .current:hover {
    background: var(--s3);
  }
  .current:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .upstream {
    display: flex;
    gap: var(--sp-2);
    margin: 0;
    font-size: var(--fs-ui);
    color: var(--text-2);
    min-width: 0;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
