<script lang="ts">
// "New" in Skills and instructions: a short form for one kind of item. A
// skill, subagent, command or instructions file is made from a template and
// then opened for editing; a hook is added to `.claude/settings.json` after
// one sentence says what it will run and when; a tool server is added to
// `.mcp.json`, where it stays off until the person turns it on. Nothing is
// written before "Create".
import type { CatalogKind, ProjectId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import {
  folderPath,
  HOOK_MOMENTS,
  hookRisk,
  NEW_KINDS,
  nameProblem,
  newFile,
  SERVERS_FILE,
  SETTINGS_FILE,
  serverNameProblem,
  withHook,
  withServer,
} from "./new-items";
import { readText, writeText } from "./teach";

let {
  transport,
  project,
  kind,
  done,
  cancel,
}: {
  transport: Transport;
  project: ProjectId;
  kind: CatalogKind;
  /** The file written; `edit` when it was made from a template to fill in. */
  done: (path: string, edit: boolean) => void;
  cancel: () => void;
} = $props();

let name = $state("");
let description = $state("");
let command = $state("");
let moment = $state<string>(HOOK_MOMENTS[0].id);
let busy = $state(false);
let error = $state("");
let tried = $state(false);

const label = $derived(NEW_KINDS.find((k) => k.kind === kind)?.label ?? "");
const picked = $derived(HOOK_MOMENTS.find((m) => m.id === moment) ?? HOOK_MOMENTS[0]);
const problem = $derived.by(() => {
  switch (kind) {
    case "rules":
      return folderPath(name) === null ? "Give a folder inside the project." : null;
    case "skill":
    case "subagent":
      return nameProblem(name) ?? (description.trim() === "" ? "Say what it is for." : null);
    case "command":
      return nameProblem(name);
    case "hook":
      return command.trim() === "" ? "Give the command to run." : null;
    case "mcp_server":
      return serverNameProblem(name) ?? (command.trim() === "" ? "Give its command or https:// address." : null);
  }
});

function message(err: unknown): string {
  return err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err);
}

/**
 * The file as it is now, made empty first when it is missing (or always,
 * with `fresh`: `fs.create` refuses a file that is there), so that every
 * write checks its time and nothing written meanwhile is lost.
 */
async function existing(path: string, fresh = false): Promise<{ text: string; mtime: number }> {
  const found = fresh ? null : await readText(transport, project, path);
  if (found) return found;
  await transport.call({ method: "fs.create", params: { project, path, dir: false } });
  const made = await readText(transport, project, path);
  if (!made) throw new Error(`${path} could not be made.`);
  return made;
}

async function create(): Promise<void> {
  tried = true;
  if (busy || problem) return;
  busy = true;
  error = "";
  try {
    if (kind === "hook") {
      const file = await existing(SETTINGS_FILE);
      await writeText(transport, project, SETTINGS_FILE, withHook(file.text, picked, command), file.mtime);
      done(SETTINGS_FILE, false);
    } else if (kind === "mcp_server") {
      const file = await existing(SERVERS_FILE);
      await writeText(transport, project, SERVERS_FILE, withServer(file.text, name, command), file.mtime);
      done(SERVERS_FILE, false);
    } else {
      const made = newFile(kind, kind === "rules" ? (folderPath(name) ?? "") : name, description);
      // Refused when the file is there already: nothing is overwritten.
      const file = await existing(made.path, true);
      await writeText(transport, project, made.path, made.text, file.mtime);
      done(made.path, true);
    }
  } catch (err) {
    error =
      err instanceof CoreError && err.error.code === "conflict"
        ? kind === "hook" || kind === "mcp_server"
          ? "The file changed while you were here. Try again."
          : "That file is there already."
        : message(err);
  } finally {
    busy = false;
  }
}
</script>

<form
  class="new"
  data-testid="catalog-new"
  aria-labelledby="catalog-new-title"
  onsubmit={(e) => {
    e.preventDefault();
    void create();
  }}
>
  <h3 id="catalog-new-title" class="title">New {label.toLowerCase()}</h3>
  {#if kind === "rules"}
    <label for="new-name">Folder</label>
    <p class="hint">Agents read its <code>AGENTS.md</code> when they work there. Leave empty for the whole project.</p>
    <input id="new-name" bind:value={name} placeholder="ui" data-testid="new-name" />
    <label for="new-description">First line</label>
    <input id="new-description" bind:value={description} data-testid="new-description" />
  {:else if kind === "hook"}
    <label for="new-moment">When</label>
    <select id="new-moment" bind:value={moment} data-testid="new-moment">
      {#each HOOK_MOMENTS as m (m.id)}<option value={m.id}>{m.label}</option>{/each}
    </select>
    <label for="new-command">Command</label>
    <input id="new-command" bind:value={command} placeholder="just fmt" spellcheck="false" data-testid="new-command" />
    <p class="warn" data-testid="new-risk">{hookRisk(picked)}</p>
  {:else if kind === "mcp_server"}
    <label for="new-name">Name</label>
    <input id="new-name" bind:value={name} spellcheck="false" data-testid="new-name" />
    <label for="new-command">Command or address</label>
    <input
      id="new-command"
      bind:value={command}
      placeholder="npx -y @example/server or https://…"
      spellcheck="false"
      data-testid="new-command"
    />
  {:else}
    <label for="new-name">Name</label>
    <input id="new-name" bind:value={name} spellcheck="false" data-testid="new-name" />
    <label for="new-description">{kind === "command" ? "What it does" : "When to use it"}</label>
    <input id="new-description" bind:value={description} data-testid="new-description" />
  {/if}
  {#if tried && problem}<p class="error" role="alert">{problem}</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="buttons">
    <button type="button" class="btn quiet" onclick={cancel}>Cancel</button>
    <button type="submit" class="btn primary" aria-disabled={busy} data-testid="new-create">Create</button>
  </div>
</form>

<style>
  .new {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    max-width: 560px;
    padding: var(--sp-3) var(--sp-5) var(--sp-6);
    overflow-y: auto;
  }
  .title {
    margin: 0 0 var(--sp-2);
    font: var(--t-title2);
    letter-spacing: -0.02em;
  }
  label {
    margin-top: var(--sp-2);
    font-weight: 500;
  }
  .hint {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  input,
  select {
    height: var(--ctl);
    padding: 0 var(--sp-2);
    font: var(--t-body);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  .warn {
    margin: var(--sp-2) 0 0;
    color: var(--warn);
  }
  .error {
    margin: var(--sp-2) 0 0;
    color: var(--danger);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
    justify-content: flex-end;
    margin-top: var(--sp-3);
  }
  @media (forced-colors: active) {
    input,
    select {
      border: 1px solid ButtonText;
    }
  }
</style>
