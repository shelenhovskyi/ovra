<script lang="ts">
// Settings > Safety > Folders: folders outside the project that agents may
// read, or write, each at one of three levels (docs/specs/unsandboxed-rules.md,
// "Folders outside the project"). The levels are rules the core checks.
import { FOLDER_LEVELS, type FolderLevel, folderName, folderProblem, foldersOf, withFolder } from "../policy/folders";
import { type ProjectPolicy, reason } from "../policy/policy.svelte";

const { policy, blocked }: { policy: ProjectPolicy; blocked: string | null } = $props();

const folders = $derived(policy.rules ? foldersOf(policy.rules) : []);
let path = $state("");
let level = $state<FolderLevel>("read");
let busy = $state(false);
let error = $state<string | null>(null);

async function change(folder: string, to: FolderLevel | null): Promise<boolean> {
  const rules = policy.rules;
  if (!rules || busy) return false;
  busy = true;
  try {
    await policy.save(withFolder(rules, folder, to), rules);
    error = null;
    return true;
  } catch (err) {
    error = reason(err);
    return false;
  } finally {
    busy = false;
  }
}

async function add(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  const folder = path.trim();
  const problem = folderProblem(folder);
  if (problem) {
    error = problem;
    return;
  }
  if (await change(folder, level)) path = "";
}

async function setLevel(folder: string, select: HTMLSelectElement): Promise<void> {
  await change(folder, select.value as FolderLevel);
  // What the core keeps, also after a refusal.
  select.value = foldersOf(policy.rules ?? []).find((f) => f.folder === folder)?.level ?? select.value;
}
</script>

<section class="folders" aria-labelledby="safety-folders-title" data-testid="safety-folders">
  <h3 id="safety-folders-title">Folders outside the project</h3>
  <p class="hint" id="safety-folders-hint">
    Agents ask before each file outside the project, unless you name its folder here.{blocked && !policy.unsandboxed
      ? " Without a sandbox, reading and writing there count only with “Also without a sandbox” on."
      : ""}
  </p>
  {#if folders.length > 0}
    <ul>
      {#each folders as item (item.folder)}
        <li data-testid="safety-folder">
          <span class="path" title={item.folder}>{item.folder}</span>
          <select
            aria-label={`Access to ${folderName(item.folder)}`}
            value={item.level}
            disabled={busy}
            onchange={(event) => void setLevel(item.folder, event.currentTarget)}
            data-testid="safety-folder-level"
          >
            {#each FOLDER_LEVELS as option (option.id)}
              <option value={option.id}>{option.title}</option>
            {/each}
          </select>
          <button
            type="button"
            class="btn danger sm"
            aria-label={`Remove ${folderName(item.folder)}`}
            disabled={busy}
            onclick={() => void change(item.folder, null)}
            data-testid="safety-folder-remove">Remove</button
          >
        </li>
      {/each}
    </ul>
  {/if}
  <form onsubmit={add} aria-label="Add a folder">
    <fieldset disabled={policy.rules === null || busy}>
      <input
        bind:value={path}
        placeholder="/Users/you/Projects/docs"
        aria-label="Folder's full path"
        aria-describedby="safety-folders-hint"
        aria-invalid={error ? "true" : undefined}
        autocomplete="off"
        spellcheck="false"
        data-testid="safety-folder-path"
      />
      <select bind:value={level} aria-label="Access" data-testid="safety-folder-new-level">
        {#each FOLDER_LEVELS as option (option.id)}
          <option value={option.id}>{option.title}</option>
        {/each}
      </select>
      <button type="submit" class="btn sm" data-testid="safety-folder-add">Add</button>
    </fieldset>
  </form>
  {#if error}
    <p class="error" role="alert" data-testid="safety-folder-error">{error}</p>
  {/if}
</section>

<style>
  .folders {
    margin: var(--sp-4) 0 0;
    padding: var(--sp-2) var(--sp-4) var(--sp-3);
    background: var(--s1);
    border-radius: var(--r-md);
    box-shadow: 0 0 0 1px var(--separator);
  }
  h3 {
    margin: 0;
    font: inherit;
    font-weight: 600;
  }
  .hint {
    margin: var(--sp-1) 0 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  ul {
    margin: var(--sp-2) 0 0;
    padding: 0;
    list-style: none;
  }
  li,
  fieldset {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
  }
  li {
    padding: var(--sp-1) 0;
  }
  li + li {
    border-top: 1px solid var(--separator);
  }
  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  form {
    margin: var(--sp-2) 0 0;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  input,
  select {
    font: inherit;
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--radius);
  }
  input {
    flex: 1;
    min-width: 0;
  }
  .error {
    margin: var(--sp-2) 0 0;
    color: var(--danger);
  }
  @media (forced-colors: active) {
    input,
    select {
      border: 1px solid ButtonText;
    }
  }
</style>
