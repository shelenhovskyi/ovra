<script lang="ts">
// The Coordinator field, fixed at the bottom of Needs you. A press or Mod+N
// opens the same composer upward in the same place, as wide as the column;
// `@` adds files and issues, `/` the project's commands, and files can be
// dropped or pasted. Start leaves the field empty with the focus in it.
// Why a task cannot start is one line with one button, before the press.
import ContextInput from "../agents/ContextInput.svelte";
import SlashMenu from "../agents/SlashMenu.svelte";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import type { ProjectId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { Composer } from "./composer.svelte";

let {
  composer,
  project,
  height = $bindable(0),
  field = $bindable(),
  onstarted,
}: {
  composer: Composer;
  project: ProjectId;
  /** How tall it is now, so the column can be scrolled clear of it. */
  height?: number;
  field?: HTMLTextAreaElement;
  onstarted?: () => void;
} = $props();

const { workspace } = useOvra();
const keys = formatShortcut(liveKeys("Mod+N", inBrowserTab()), isApple());

let slash = $state<SlashMenu>();
let context = $state<ContextInput>();

const blocker = $derived(composer.blocker);

function refresh(): void {
  slash?.refresh();
  context?.refresh();
}

async function start(): Promise<void> {
  if ((await composer.start()) !== null) onstarted?.();
  field?.focus();
}

function keydown(event: KeyboardEvent): void {
  if (slash?.keydown(event) || context?.keydown(event)) return;
  if (event.code === "Escape" && !event.defaultPrevented) {
    event.preventDefault();
    composer.open = false;
    return;
  }
  const composing = event.isComposing || event.keyCode === 229;
  if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.shiftKey && !composing) {
    event.preventDefault();
    void start();
  }
}

/** Opens the composer and puts the focus in its field. */
export async function focus(): Promise<void> {
  composer.open = true;
  await Promise.resolve();
  field?.focus();
}
</script>

<div class="composer" class:open={composer.open} bind:clientHeight={height}>
  {#if !composer.open}
    <button
      type="button"
      class="closed"
      title="Tell the Coordinator what to do ({keys})"
      aria-label="New task{composer.text ? ': draft' : ''}"
      onclick={() => void focus()}
    >
      <Icon name="plus" />
      <span class="hint" class:draft={composer.text !== ""}>{composer.text || "What should be done?"}</span>
      <kbd>{keys}</kbd>
    </button>
  {:else}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void start();
      }}
    >
      <textarea
        id="coordinator-field"
        aria-label="New task for the Coordinator"
        rows="3"
        placeholder="What should be done?"
        title="The Coordinator splits the task and gives the parts to agents"
        bind:this={field}
        bind:value={composer.text}
        oninput={refresh}
        onclick={refresh}
        onkeydown={keydown}
      ></textarea>
      <SlashMenu
        bind:this={slash}
        {field}
        bind:value={composer.text}
        {project}
        commands={composer.agent === "claude"}
        id="coordinator-slash"
      />
      <ContextInput
        bind:this={context}
        {field}
        bind:value={composer.text}
        {project}
        target={composer.target}
        id="coordinator-context"
      />
      {#if blocker}
        <p class="note">
          <span>{blocker.text}</span>
          {#if blocker.action}
            {@const settings = blocker.action.settings}
            <button type="button" class="btn sm" onclick={() => (workspace.place.settings = settings)}
              >{blocker.action.label}</button
            >
          {/if}
        </p>
      {:else if composer.error}
        <p class="note" role="alert">{composer.error}</p>
      {/if}
      <div class="row">
        <span class="grow"></span>
        <button type="button" class="btn quiet" onclick={() => (composer.open = false)}>Close</button>
        <button type="submit" class="btn primary" disabled={!composer.canStart}>Start task</button>
      </div>
    </form>
  {/if}
</div>

<style>
  .composer {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    padding: var(--sp-2);
    background: var(--s2);
    border-radius: var(--r-xl);
    box-shadow: var(--card-shadow);
  }
  .closed {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    min-height: var(--ctl-lg);
    padding: 0 var(--sp-3);
    color: var(--text-2);
    font: var(--t-body);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-pill);
    cursor: text;
  }
  .closed:hover {
    background: var(--s3);
  }
  .hint {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .hint.draft {
    color: var(--text);
  }
  kbd {
    flex: none;
    padding: 0 var(--sp-1);
    color: var(--text-2);
    font: var(--t-caption);
    border: 1px solid var(--separator);
    border-radius: var(--r-xs);
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--gap-ctl);
  }
  textarea {
    width: 100%;
    min-height: calc(var(--sp-16) + var(--sp-6));
    max-height: 40vh;
    padding: var(--sp-3);
    color: var(--text);
    font: var(--t-body);
    background: transparent;
    border: 0;
    border-radius: var(--r-lg);
    resize: none;
  }
  .note {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    margin: 0;
    padding: 0 var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .note span {
    flex: 1;
    min-width: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
  }
  .grow {
    flex: 1;
  }
</style>
