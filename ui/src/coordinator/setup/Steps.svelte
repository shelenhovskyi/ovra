<script lang="ts">
// "Who does what" on the setup page (spec section 3): which template plans
// the task, which does its parts (with exceptions by kind of work) and which
// checks a part before Keep. Unset, Claude plans and does every part.
import { providerName } from "../../agents/providers.svelte";
import type { Exception, Listed, Steps, Template } from "../../lib/protocol";
import Icon from "../../shell/Icon.svelte";
import { usable } from "./templates";

const { templates, steps, onchange }: { templates: readonly Listed[]; steps: Steps; onchange: (steps: Steps) => void } =
  $props();

const MAX_EXCEPTIONS = 8;
const MAX_WHEN = 80;

const leads = $derived(usable(templates, ["plans"]).filter((t) => (t.agent ?? "claude") === "claude"));
const parts = $derived(usable(templates, ["builds", "researches"]));
const checkers = $derived(usable(templates, ["checks"]));
const exceptions = $derived(steps.exceptions ?? []);

const label = (t: Template) => `${t.name} · ${providerName(t.agent ?? "claude")}`;

/** `steps` with `key` set to `value`, or left out when empty. */
function withStep(key: "plans" | "parts" | "checks", value: string): Steps {
  const next: Steps = { ...steps };
  if (value) next[key] = value;
  else delete next[key];
  return next;
}

function setExceptions(list: Exception[]): void {
  const next: Steps = { ...steps };
  if (list.length > 0) next.exceptions = list;
  else delete next.exceptions;
  onchange(next);
}

/** An exception being added: it is kept once it says when it applies. */
let pending = $state<Exception | null>(null);

function addException(): void {
  const first = parts[0];
  if (first) pending = { when: "", template: first.name };
}

/** Changes exception `at` (`exceptions.length`: the one being added); one left without words goes. */
function changeException(at: number, patch: Partial<Exception>): void {
  const list = pending ? [...exceptions, pending] : [...exceptions];
  const changed = { ...list[at], ...patch } as Exception;
  if (at === exceptions.length && pending) {
    pending = changed;
    if (!changed.when) return;
    pending = null;
  }
  list[at] = changed;
  setExceptions(list.filter((e) => e.when));
}
</script>

<div class="steps" data-testid="setup-steps">
  <div class="row">
    <label for="step-plans">Plans and splits</label>
    <select id="step-plans" value={steps.plans ?? ""} onchange={(e) => onchange(withStep("plans", e.currentTarget.value))}>
      <option value="">Claude</option>
      {#each leads as t (t.name)}<option value={t.name}>{label(t)}</option>{/each}
    </select>
  </div>
  <div class="row">
    <label for="step-parts">Does the parts</label>
    <select id="step-parts" value={steps.parts ?? ""} onchange={(e) => onchange(withStep("parts", e.currentTarget.value))}>
      <option value="">Claude</option>
      {#each parts as t (t.name)}<option value={t.name}>{label(t)}</option>{/each}
    </select>
  </div>
  {#each pending ? [...exceptions, pending] : exceptions as exception, i (i)}
    <div class="row exception" data-testid="setup-exception">
      <input
        type="text"
        aria-label="Kind of work"
        placeholder="UI work"
        maxlength={MAX_WHEN}
        value={exception.when}
        onchange={(e) => changeException(i, { when: e.currentTarget.value.trim() })}
      />
      <select
        aria-label="Done by"
        value={exception.template}
        onchange={(e) => changeException(i, { template: e.currentTarget.value })}
      >
        {#each parts as t (t.name)}<option value={t.name}>{label(t)}</option>{/each}
      </select>
      <button
        type="button"
        class="btn quiet icon sm"
        aria-label="Remove"
        title="Remove"
        onclick={() => (i === exceptions.length ? (pending = null) : setExceptions(exceptions.filter((_, j) => j !== i)))}
        ><Icon name="close" small /></button
      >
    </div>
  {/each}
  {#if parts.length > 0 && !pending && exceptions.length < MAX_EXCEPTIONS}
    <button type="button" class="btn quiet sm add" onclick={addException}>Add exception</button>
  {/if}
  {#if checkers.length > 0 || steps.checks}
    <div class="row">
      <label for="step-checks">Checks before Keep</label>
      <select
        id="step-checks"
        value={steps.checks ?? ""}
        onchange={(e) => onchange(withStep("checks", e.currentTarget.value))}
      >
        <option value="">Off</option>
        {#each checkers as t (t.name)}<option value={t.name}>{label(t)}</option>{/each}
      </select>
    </div>
  {/if}
</div>

<style>
  .steps {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--gap-ctl);
  }
  select {
    min-width: 12rem;
  }
  .exception {
    justify-content: flex-end;
  }
  .exception input {
    flex: 1;
    min-width: 0;
    max-width: 16rem;
  }
  .add {
    align-self: flex-end;
  }
</style>
