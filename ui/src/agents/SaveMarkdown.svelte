<script lang="ts">
// "Save as Markdown…": the conversation as a file in the project, at a name
// the person can change. A name that is taken asks once: "Replace" writes
// over it. There is no system save dialog: Ovra writes only inside the
// project, through the core.
import Popover from "../kit/Popover.svelte";
import type { ProjectId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { exists } from "../viewers/load";

let {
  project,
  name,
  text,
  onclose,
  onsaved,
}: {
  project: ProjectId;
  /** The file name it starts with. */
  name: string;
  /** The Markdown, made when the person saves. */
  text: () => string;
  onclose: () => void;
  /** Saved at `path` (relative to the project). */
  onsaved: (path: string) => void;
} = $props();

const { transport } = useOvra();
// svelte-ignore state_referenced_locally
let path = $state(name);
/** The name is taken: the next Save replaces that file. */
let taken = $state<string | null>(null);
let error = $state<string | null>(null);
let busy = $state(false);

const clean = $derived(path.trim().replace(/^\/+/, ""));

async function save(): Promise<void> {
  if (!clean || busy) return;
  busy = true;
  error = null;
  try {
    if (taken !== clean && (await exists(transport, project, clean))) {
      taken = clean;
      return;
    }
    await transport.call({
      method: "fs.write_file",
      params: { project, path: clean, text: text(), expected_mtime_ms: null },
    });
    onsaved(clean);
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    busy = false;
  }
}
</script>

<Popover label="Save as Markdown" {onclose}>
  <form
    class="save"
    data-testid="save-markdown"
    onsubmit={(event) => {
      event.preventDefault();
      void save();
    }}
  >
    <label for="save-markdown-path">File in the project</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="save-markdown-path"
      class="field"
      spellcheck="false" autocorrect="off"
      autocomplete="off"
      autofocus
      bind:value={path}
      oninput={() => (taken = null)}
    />
    {#if taken === clean}<p class="note" role="status">{clean} exists. Replace it?</p>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <span class="buttons">
      <button type="button" class="btn quiet sm" onclick={onclose}>Cancel</button>
      <button type="submit" class="btn primary sm" disabled={!clean || busy}>{taken === clean ? "Replace" : "Save"}</button>
    </span>
  </form>
</Popover>

<style>
  .save {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-2);
    font: var(--t-small);
  }
  .note,
  .error {
    margin: 0;
  }
  .note {
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
</style>
