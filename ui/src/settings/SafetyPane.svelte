<script lang="ts">
// Settings > Safety: one question on top, how freely Claude works in the open
// project, then the pages under it (Rules, Network, Keys, Trust). The three
// levels only choose the policy's existing switches (`policy/levels.ts`,
// ADR 0015): rules, the sandbox and the network allowlist do not change.
import { untrack } from "svelte";
import { foldersOf } from "../policy/folders";
import { LEVELS, type Level, quietBlocked } from "../policy/levels";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { openSettings } from "./commands";
import type { PaneId } from "./panes.svelte";

const { transport, workspace } = useOvra();
const policy = new ProjectPolicy(transport);
let busy = $state(false);
let error = $state<string | null>(null);

$effect(() => () => policy.dispose());
$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => void policy.show(project));
});

// Quiet mode only works under a sandbox the core trusts; the setup check
// says whether this computer has one. Unknown, or a check that failed,
// leaves the levels as they are: the core decides each call either way.
let blocked = $state<string | null>(null);
$effect(() => {
  void transport
    .call({ method: "setup.check", params: { project: null } })
    .then(({ data }) => (blocked = quietBlocked(data.sandbox)))
    .catch(() => {});
});

const rules = $derived(policy.rules?.length ?? null);
/** Whether the open project brings Claude settings of its own; null until known. */
let ownSettings = $state<{ project: string; any: boolean } | null>(null);
$effect(() => {
  const project = workspace.project?.id;
  if (!project) return;
  void transport
    .call({ method: "agents.project_config", params: { project } })
    .then((answer) => (ownSettings = { project, any: answer.data.current.items.length > 0 }))
    .catch(() => {});
});
/** "Not trusted" only when there is something to trust. */
function trustValue(): string {
  const project = workspace.project;
  if (project?.trusted) return "Trusted";
  return ownSettings?.project === project?.id && ownSettings?.any === false ? "None" : "Not trusted";
}
const pages: { id: PaneId; title: string; value: () => string }[] = [
  { id: "rules", title: "Rules", value: () => (rules === null ? "" : rules === 0 ? "None" : String(rules)) },
  { id: "folders", title: "Folders", value: () => String(policy.rules ? foldersOf(policy.rules).length || "" : "") },
  { id: "network", title: "Network", value: () => "" },
  { id: "keys", title: "Keys", value: () => "" },
  { id: "trust", title: "Trust", value: trustValue },
];

// Arrowing through the radios is how a screen reader reads them: the
// arrows only move the mark, and Space, Enter or a click saves the level
// under it (round 11, A11Y-2).
let arrowed = false;
/** The level the arrows moved to, not saved yet. */
let pending = $state<Level | null>(null);

function onLevelKey(event: KeyboardEvent): void {
  const input = event.target;
  if (!(input instanceof HTMLInputElement)) return;
  if (event.code.startsWith("Arrow")) arrowed = true;
  else if (event.code === "Space" || event.code === "Enter") {
    event.preventDefault();
    pending = null;
    if (input.value !== policy.level) void choose(input.value as Level, input);
  }
}

function onLevelChange(level: Level, input: HTMLInputElement): void {
  if (arrowed) {
    arrowed = false;
    pending = level === policy.level ? null : level;
    return;
  }
  pending = null;
  void choose(level, input);
}

/** Leaving the group unsaved puts the mark back on the saved level. */
function onLevelsOut(event: FocusEvent & { currentTarget: HTMLFieldSetElement }): void {
  const to = event.relatedTarget;
  if (to instanceof Node && event.currentTarget.contains(to)) return;
  pending = null;
  for (const radio of event.currentTarget.querySelectorAll("input")) radio.checked = radio.value === policy.level;
}

async function setUnsandboxed(input: HTMLInputElement): Promise<void> {
  if (!busy) {
    busy = true;
    try {
      await policy.setUnsandboxed(input.checked);
      error = null;
    } catch (err) {
      error = reason(err);
    } finally {
      busy = false;
    }
  }
  // What the core keeps, also after a refusal.
  input.checked = policy.unsandboxed;
}

async function choose(level: Level, input: HTMLInputElement): Promise<void> {
  if (!busy) {
    busy = true;
    try {
      await policy.setLevel(level);
      error = null;
    } catch (err) {
      error = reason(err);
    } finally {
      busy = false;
    }
  }
  // What the core keeps, also after a refusal or while a change runs.
  for (const radio of input.closest("fieldset")?.querySelectorAll("input") ?? []) {
    radio.checked = radio.value === policy.level;
  }
}
</script>

<div class="safety" data-testid="safety">
  <fieldset
    class="levels"
    disabled={policy.rules === null}
    onkeydown={onLevelKey}
    onfocusout={onLevelsOut}
    aria-describedby={blocked ? "safety-pending safety-no-sandbox" : "safety-pending"}
  >
    <legend>How freely can Claude work here?</legend>
    {#each LEVELS as level (level.id)}
      <label class="level">
        <input
          type="radio"
          name="safety-level"
          value={level.id}
          checked={policy.level === level.id}
          disabled={blocked !== null && !policy.unsandboxed && level.id !== "ask"}
          onchange={(event) => onLevelChange(level.id, event.currentTarget)}
          data-testid={`safety-${level.id}`}
        />
        <span class="text"><strong>{level.title}</strong><span>{level.line}</span></span>
      </label>
    {/each}
    <p class="pending" id="safety-pending" role="status" data-testid="safety-pending">
      {pending ? `Press Space to use ${LEVELS.find((l) => l.id === pending)?.title}.` : ""}
    </p>
  </fieldset>
  {#if blocked}
    <!-- The person's opt-in (docs/specs/unsandboxed-rules.md): off by default, the risk said beside it. -->
    <label class="unsandboxed">
      <input
        type="checkbox"
        checked={policy.unsandboxed}
        disabled={policy.rules === null || busy}
        onchange={(event) => void setUnsandboxed(event.currentTarget)}
        aria-describedby="safety-unsandboxed-risk"
        data-testid="safety-unsandboxed"
      />
      <span class="text"
        ><strong>Also without a sandbox</strong><span id="safety-unsandboxed-risk"
          >Agents here are not contained: what you allow runs with your access to this computer. Commands and web
          requests still ask unless you allow them.</span
        ></span
      >
    </label>
  {/if}
  {#if blocked && !policy.unsandboxed}
    <p class="blocked" id="safety-no-sandbox" data-testid="safety-no-sandbox">
      {blocked}{policy.level !== "ask" ? " Your choice has no effect here." : ""}
      <button type="button" class="link" onclick={() => openSettings("setup")} data-testid="safety-open-setup"
        >Check setup</button
      >
    </p>
  {:else if policy.level !== "ask"}
    <details class="note" data-testid="safety-still-asks">
      <summary>Keys, pushes and protected files still ask.</summary>
      <p>
        {blocked
          ? "Without a sandbox, reads in the project folder, commands that only read, and edits in a separate copy run without asking. Other commands and web requests ask, unless your rules allow them."
          : policy.level === "own"
          ? "Reads in the project folder, web requests to named sites, and edits and commands in a separate copy run without asking."
          : "Reads in the project folder and edits in a separate copy run without asking. Commands, web requests and edits to files that say what commands run ask, unless your rules allow them."}
        Protected files, git changes, files your rules hold, tasks in this folder, keys and pushes still ask.
      </p>
    </details>
  {/if}
  {#if policy.level === "own" && !blocked}
    <p class="warning" role="status" data-testid="safety-risk">
      A harmful instruction in a file could then run unseen and send data to any allowed site. Changes still wait for
      your review.
    </p>
  {/if}
  {#if error ?? policy.error}
    <p class="error" role="alert" data-testid="safety-error">{error ?? policy.error}</p>
  {/if}
  <ul class="pages">
    {#each pages as page (page.id)}
      <li>
        <button type="button" onclick={() => openSettings(page.id)} data-testid={`safety-open-${page.id}`}
          ><span class="name">{page.title}</span><span class="value">{page.value()}</span><Icon
            name="chevron-right"
            small
          /></button
        >
      </li>
    {/each}
  </ul>
</div>

<style>
  .levels,
  .pages {
    margin: 0;
    padding: var(--sp-1) 0;
    background: var(--s1);
    border: 0;
    border-radius: var(--r-md);
    box-shadow: 0 0 0 1px var(--separator);
  }
  .pending {
    margin: 0;
    padding: 0 var(--sp-4);
    color: var(--text-2);
  }
  .pending:empty {
    display: none;
  }
  legend {
    float: left;
    width: 100%;
    padding: var(--sp-2) var(--sp-4) var(--sp-1);
    font-weight: 600;
  }
  .level {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-3);
    clear: both;
    padding: var(--sp-2) var(--sp-4);
  }
  .level input,
  .unsandboxed input {
    margin: var(--sp-1) 0 0;
  }
  .text {
    display: flex;
    flex-direction: column;
  }
  .text strong {
    font-weight: 500;
  }
  .text span {
    font: var(--t-small);
    color: var(--text-2);
  }
  .note {
    margin: var(--sp-2) 0 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .note summary {
    cursor: default;
  }
  .note p {
    margin: var(--sp-1) 0 0;
  }
  .unsandboxed {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-3);
    margin: var(--sp-2) 0 0;
    padding: var(--sp-2) var(--sp-4);
    background: var(--s1);
    border-radius: var(--r-md);
    box-shadow: 0 0 0 1px var(--separator);
  }
  .blocked {
    margin: var(--sp-2) 0 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .link {
    padding: 0;
    font: inherit;
    color: var(--accent);
    background: transparent;
    border: 0;
    cursor: default;
  }
  .warning {
    margin: var(--sp-2) 0 0;
    font: var(--t-small);
    color: var(--warn);
  }
  .error {
    margin: var(--sp-2) 0 0;
    color: var(--danger);
  }
  .pages {
    margin-top: var(--sp-4);
    list-style: none;
  }
  .pages li + li {
    border-top: 1px solid var(--separator);
  }
  .pages button {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    height: var(--row);
    padding: 0 var(--sp-3) 0 var(--sp-4);
    font: var(--t-body);
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 0;
    cursor: default;
  }
  .pages button:hover {
    background: var(--s3);
  }
  .name {
    flex: 1;
  }
  .value {
    color: var(--text-2);
  }
  .pages :global(.icon) {
    color: var(--text-3);
  }
</style>
