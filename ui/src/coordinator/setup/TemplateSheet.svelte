<script lang="ts">
// One agent template in a sheet at the page's right (spec section 2): who
// does one kind of work and how. A new one picks where it is kept; Save
// writes it through `team.save_template`, Remove through `remove_template`.
import { LEVEL_NAMES } from "../../access/words";
import { providerName, providers } from "../../agents/providers.svelte";
import { MODELS } from "../../levels/rule";
import { MODEL_NAMES } from "../../levels/words";
import type {
  AccessLevel,
  AgentEffort,
  AgentKind,
  AgentModel,
  Does,
  Listed,
  Place,
  Template,
} from "../../lib/protocol";
import { CoreError } from "../../lib/transport";
import { useOvra } from "../../shell/context";
import Icon from "../../shell/Icon.svelte";
import Chips from "./Chips.svelte";
import { MAX_INSTRUCTIONS, MAX_WHEN, problemOf } from "./templates";
import { DOES } from "./words";

const {
  listed,
  taken,
  cloud = false,
  onsave,
  onremove,
  onclose,
}: {
  /** null: a new template. */
  listed: Listed | null;
  /** The names other templates have. */
  taken: readonly string[];
  /** The project's "Parts in the cloud": then Claude in the cloud is offered. */
  cloud?: boolean;
  onsave: (place: Place, template: Template) => Promise<void>;
  onremove: (place: Place, name: string) => Promise<void>;
  onclose: () => void;
} = $props();

const { transport } = useOvra();
const names = providers(transport);

// svelte-ignore state_referenced_locally
const start: Template = listed ? { ...listed.template } : { name: "", agent: "claude", does: "builds" };
let name = $state(start.name);
// svelte-ignore state_referenced_locally
let place = $state<Place>(listed?.place ?? "project");
let agent = $state<AgentKind>(start.agent ?? "claude");
let model = $state<AgentModel | "">(start.model ?? "");
let effort = $state<AgentEffort | "">(start.effort ?? "");
let does = $state<Does>(start.does ?? "builds");
let access = $state<AccessLevel | "">(start.access ?? "");
let when = $state(start.when ?? "");
let instructions = $state(start.instructions ?? "");
let fallback = $state(start.fallback ?? "");
let saving = $state(false);
let error = $state<string | null>(null);

/** Ready agents, and the template's own even when it is not ready now. */
const agents = $derived([
  ...new Set<AgentKind>([
    ...names.startable,
    ...(cloud && names.startable.includes("claude") ? (["claude_cloud"] as const) : []),
    agent,
  ]),
]);
const claude = $derived(agent === "claude");
const inCloud = $derived(agent === "claude_cloud");
// A part in the cloud only builds (ADR 0035).
const doesChoices = $derived(
  claude ? DOES : inCloud ? DOES.filter(([d]) => d === "builds") : DOES.filter(([d]) => d !== "plans"),
);
$effect(() => {
  if (inCloud && does !== "builds") does = "builds";
});

const template = $derived.by((): Template => {
  const t: Template = { name: name.trim(), agent, does };
  if (claude && model) t.model = model;
  if (claude && effort) t.effort = effort;
  if (access) t.access = access;
  if (when.trim()) t.when = when.trim();
  if (instructions.trim()) t.instructions = instructions;
  if (start.skills?.length) t.skills = start.skills;
  if (fallback) t.fallback = fallback;
  return t;
});
const problem = $derived(problemOf(template, listed ? [] : taken));

const ACCESS: [AccessLevel | "", string][] = [
  ["", "Same as the task"],
  ["ask_first", "Ask first"],
  ["auto", "Auto"],
];

async function save(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  if (problem) {
    error = problem;
    return;
  }
  saving = true;
  error = null;
  try {
    await onsave(place, template);
    onclose();
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  } finally {
    saving = false;
  }
}

async function remove(): Promise<void> {
  if (!listed) return;
  try {
    await onremove(listed.place, listed.template.name);
    onclose();
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  }
}

/** Esc closes the sheet before the page. */
function key(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  onclose();
}

function focusFirst(node: HTMLElement): void {
  node.querySelector<HTMLElement>("input:not([disabled]), select")?.focus();
}
</script>

<div
  class="sheet"
  role="dialog"
  tabindex="-1"
  aria-label={listed ? `Agent ${listed.template.name}` : "New agent"}
  data-testid="template-sheet"
  onkeydown={key}
  {@attach focusFirst}
>
<form onsubmit={(e) => void save(e)}>
  <div class="head">
    <h3>{listed ? listed.template.name : "New agent"}</h3>
    <button type="button" class="btn quiet icon sm" aria-label="Close" title="Close" onclick={onclose}
      ><Icon name="close" small /></button
    >
  </div>
  {#if listed?.problem}<p class="problem" role="note">{listed.problem}</p>{/if}
  {#if !listed}
    <label class="field"
      ><span>Name</span><input type="text" bind:value={name} placeholder="builder" maxlength="40" required /></label
    >
    <div class="field" role="group" aria-label="Kept for">
      <span>Kept for</span>
      <span class="places">
        <label><input type="radio" bind:group={place} value="project" />This project</label>
        <label><input type="radio" bind:group={place} value="personal" />All my projects</label>
      </span>
    </div>
  {/if}
  <label class="field"
    ><span>Agent</span>
    <select bind:value={agent}>
      {#each agents as id (id)}<option value={id}>{names.name(id)}</option>{/each}
    </select></label
  >
  {#if claude}
    <div class="pair">
      <label class="field"
        ><span>Model</span>
        <select bind:value={model}>
          <option value="">Lead chooses</option>
          {#each MODELS as m (m)}<option value={m}>{MODEL_NAMES[m]}</option>{/each}
        </select></label
      >
      <label class="field"
        ><span>Effort</span>
        <select bind:value={effort}>
          <option value="">Lead chooses</option>
          <option value="low">Low</option>
          <option value="medium">Medium</option>
          <option value="high">High</option>
          <option value="xhigh">Extra high</option>
          <option value="max">Max</option>
        </select></label
      >
    </div>
  {/if}
  <div class="field">
    <span>Does</span>
    <Chips label="Does" choices={doesChoices} value={does} onpick={(d) => (does = d)} />
  </div>
  <label class="field"
    ><span>Access</span>
    <select bind:value={access}>
      {#each ACCESS as [value, label] (value)}<option {value}>{label}</option>{/each}
      <!-- A template saved at Edit files or Work alone keeps showing it. -->
      {#if start.access && !ACCESS.some(([value]) => value === start.access)}<option value={start.access}
          >{LEVEL_NAMES[start.access]}</option
        >{/if}
    </select></label
  >
  <label class="field"
    ><span>When to use</span><input
      type="text"
      bind:value={when}
      maxlength={MAX_WHEN}
      placeholder="Code changes with tests"
    /></label
  >
  <label class="field"
    ><span>Instructions</span><textarea bind:value={instructions} rows="6" maxlength={MAX_INSTRUCTIONS}></textarea></label
  >
  <label class="field"
    ><span>If not available</span>
    <select bind:value={fallback}>
      <option value="">Claude</option>
      {#each taken.filter((n) => n !== template.name) as other (other)}<option value={other}>{other}</option>{/each}
    </select></label
  >
  {#if !claude && !inCloud}<p class="note">{providerName(agent)} bills its own account, not Claude's.</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="buttons">
    {#if listed}<button type="button" class="btn quiet sm" onclick={() => void remove()}>Remove</button>{/if}
    <button type="submit" class="btn primary sm" disabled={saving}>Save</button>
  </div>
</form>
</div>

<style>
  .sheet {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 4;
    width: min(380px, 90%);
    padding: var(--pad-dialog) var(--pad-dialog) var(--scroll-end);
    overflow-y: auto;
    background: var(--s2);
    border-left: 1px solid var(--separator);
    box-shadow: var(--shadow);
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h3 {
    margin: 0;
    font: var(--t-headline);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .field > span:first-child {
    font: var(--t-small);
    color: var(--text-2);
  }
  .pair {
    display: flex;
    gap: var(--gap-ctl);
  }
  .pair .field {
    flex: 1;
  }
  .places {
    display: flex;
    gap: var(--sp-4);
  }
  .places label {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
  }
  textarea {
    resize: vertical;
    font: inherit;
  }
  .note,
  .problem {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  @media (forced-colors: active) {
    .sheet {
      border-left-color: CanvasText;
    }
  }
</style>
