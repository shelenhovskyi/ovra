<script lang="ts">
// One agent template in a sheet at the page's right (spec section 2): who
// does one kind of work and how. It asks what it will do first, then which
// agent, what for and its name; the rest is folded under More with its
// defaults (variant A of the friendlier set-up, 2026-12-08). Save writes it
// through `team.save_template`, Remove through `remove_template`.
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
import type { IconName } from "../../shell/icons";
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

/** Each kind of work's mark on its card. */
const DOES_ICON: Record<Does, IconName> = { plans: "network", builds: "edited", checks: "check", researches: "search" };
/** More opens by itself for a template that already sets something in it. */
// svelte-ignore state_referenced_locally
const moreOpen = !!(start.model || start.effort || start.access || start.instructions || start.fallback);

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
  node.querySelector<HTMLElement>('[role="radio"][aria-checked="true"], input:not([disabled]), select')?.focus();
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
  <div class="field" role="radiogroup" aria-label="What will it do?">
    <span>What will it do?</span>
    <span class="cards">
      {#each doesChoices as [d, label, line] (d)}
        <button type="button" role="radio" class="card" aria-checked={does === d} onclick={() => (does = d)}>
          <Icon name={DOES_ICON[d]} />
          <span class="card-name">{label}</span>
          <span class="card-line">{line}</span>
        </button>
      {/each}
    </span>
  </div>
  <div class="field">
    <span>Which agent</span>
    <Chips label="Which agent" choices={agents.map((id) => [id, names.name(id), ""] as const)} value={agent} line={false} onpick={(a) => (agent = a)} />
  </div>
  <label class="field"
    ><span>Use it for</span><input
      type="text"
      bind:value={when}
      maxlength={MAX_WHEN}
      placeholder="Code changes with tests"
    /></label
  >
  {#if !listed}
    <label class="field"
      ><span>Name</span><input type="text" bind:value={name} placeholder="builder" maxlength="40" required /></label
    >
  {/if}
  <details class="more" open={moreOpen}>
    <summary>More<span class="differs">Model, access, instructions</span></summary>
    <div class="more-body">
      {#if !listed}
        <label class="check"
          ><input
            type="checkbox"
            checked={place === "personal"}
            onchange={(e) => (place = e.currentTarget.checked ? "personal" : "project")}
          />Use in all my projects</label
        >
      {/if}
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
        ><span>Instructions</span><textarea bind:value={instructions} rows="5" maxlength={MAX_INSTRUCTIONS}></textarea></label
      >
      <label class="field"
        ><span>If it is not available</span>
        <select bind:value={fallback}>
          <option value="">Claude</option>
          {#each taken.filter((n) => n !== template.name) as other (other)}<option value={other}>{other}</option>{/each}
        </select></label
      >
    </div>
  </details>
  {#if !claude && !inCloud}<p class="note">{providerName(agent)} bills its own account, not Claude's.</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="buttons">
    {#if listed}<button type="button" class="btn quiet sm" onclick={() => void remove()}>Remove</button>{/if}
    <button type="button" class="btn quiet sm" onclick={onclose}>Cancel</button>
    <button type="submit" class="btn primary sm" disabled={saving}>{listed ? "Save" : "Add"}</button>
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
  .cards {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--sp-2);
  }
  .card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-1);
    padding: var(--sp-3);
    font: var(--t-small);
    color: var(--text-2);
    text-align: left;
    background: var(--s3);
    border: 1px solid transparent;
    border-radius: var(--r-box);
    cursor: pointer;
  }
  .card:hover {
    background: var(--btn-h);
  }
  .card[aria-checked="true"] {
    color: var(--text-2);
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .card[aria-checked="true"] :global(svg) {
    color: var(--accent);
  }
  .card-name {
    font: var(--t-body);
    font-weight: 500;
    color: var(--text);
  }
  .more summary {
    display: flex;
    gap: var(--sp-3);
    align-items: center;
    padding: var(--sp-1) 0;
    color: var(--text);
  }
  .differs {
    font: var(--t-small);
    color: var(--text-2);
  }
  .more-body {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    margin-top: var(--sp-2);
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: var(--gap-ctl);
  }
  /* Fields as in the other panes: one hairline edge, room inside. */
  input[type="text"],
  select,
  textarea {
    box-sizing: border-box;
    min-height: var(--ctl);
    padding: 0 var(--sp-3);
    font: var(--t-body);
    color: var(--text);
    background: var(--s1);
    border: 1px solid var(--ctl-edge);
    border-radius: var(--r-control);
  }
  textarea {
    padding-block: var(--sp-2);
    resize: vertical;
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
    .card {
      border-color: ButtonText;
    }
    .card[aria-checked="true"] {
      border-color: Highlight;
    }
  }
</style>
