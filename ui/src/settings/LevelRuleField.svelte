<script lang="ts">
// Settings > Agents: how new Claude tasks choose a model and effort
// (docs/specs/model-effort.md). Auto lets the Coordinator pick for each part;
// "Auto, at most" holds it under a ceiling, which saves limits; "Always" gives
// every task one level. A model picked for one task still wins.
import { agentPrefs } from "../agents/prefs.svelte";
import { EFFORTS, type LevelRule, MODELS } from "../levels/rule";
import { EFFORT_NAMES, MODEL_NAMES } from "../levels/words";
import type { AgentEffort, AgentModel } from "../lib/protocol";

const rule = $derived(agentPrefs.levelRule);
const HINT: Record<LevelRule["kind"], string> = {
  auto: "The Coordinator picks for each task and part.",
  cap: "Saves limits: never above this.",
  always: "One choice for every task; nothing is picked.",
};

function kind(to: LevelRule["kind"]): void {
  if (to === "auto") agentPrefs.levelRule = { kind: "auto" };
  else if (to === "cap") agentPrefs.levelRule = { kind: "cap", model: "sonnet", effort: "high" };
  else agentPrefs.levelRule = { kind: "always", model: null, effort: null };
}

function model(value: string): void {
  const chosen = MODELS.find((m) => m === value);
  if (rule.kind === "cap" && chosen) agentPrefs.levelRule = { ...rule, model: chosen };
  if (rule.kind === "always") agentPrefs.levelRule = { ...rule, model: chosen ?? null };
}

function effort(value: string): void {
  const chosen = EFFORTS.find((e) => e === value);
  if (rule.kind === "cap" && chosen) agentPrefs.levelRule = { ...rule, effort: chosen };
  if (rule.kind === "always") agentPrefs.levelRule = { ...rule, effort: chosen ?? null };
}

const modelValue = $derived<AgentModel | "">(rule.kind === "auto" ? "" : (rule.model ?? ""));
const effortValue = $derived<AgentEffort | "">(rule.kind === "auto" ? "" : (rule.effort ?? ""));
</script>

<div class="rule" data-testid="level-rule">
  <div class="xrow">
    <span class="text">
      <label for="level-rule">Model and effort</label>
      <!-- Auto, the default, says nothing: its select says it. -->
      {#if rule.kind !== "auto"}<span class="hint" id="level-rule-why">{HINT[rule.kind]}</span>{/if}
    </span>
    <select
      id="level-rule"
      value={rule.kind}
      aria-describedby={rule.kind === "auto" ? undefined : "level-rule-why"}
      title={rule.kind === "auto" ? HINT.auto : undefined}
      onchange={(e) => kind(e.currentTarget.value as LevelRule["kind"])}
    >
      <option value="auto">Auto</option>
      <option value="cap">Auto, at most</option>
      <option value="always">Always</option>
    </select>
  </div>
  {#if rule.kind !== "auto"}
    <div class="xrow">
      <span class="text"><label for="level-rule-model">{rule.kind === "cap" ? "Highest model" : "Model"}</label></span>
      <select id="level-rule-model" value={modelValue} onchange={(e) => model(e.currentTarget.value)}>
        {#if rule.kind === "always"}<option value="">Account default</option>{/if}
        {#each MODELS as m (m)}<option value={m}>{MODEL_NAMES[m]}</option>{/each}
      </select>
    </div>
    <div class="xrow">
      <span class="text"><label for="level-rule-effort">{rule.kind === "cap" ? "Highest effort" : "Effort"}</label></span>
      <select id="level-rule-effort" value={effortValue} onchange={(e) => effort(e.currentTarget.value)}>
        {#if rule.kind === "always"}<option value="">Account default</option>{/if}
        {#each EFFORTS as e (e)}<option value={e}>{EFFORT_NAMES[e]}</option>{/each}
      </select>
    </div>
  {/if}
</div>

<style>
  /* Several rows in one island row: the same hairline between them (ArchiveField). */
  .xrow {
    min-height: calc(44px - 2 * var(--sp-2));
  }
  .xrow + .xrow {
    margin-top: var(--sp-2);
    padding-top: var(--sp-2);
    border-top: 1px solid var(--separator);
  }
</style>
