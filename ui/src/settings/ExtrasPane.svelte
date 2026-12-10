<script lang="ts">
// Settings > Extras: every feature that is off until the person wants it,
// one switch each, so the task list, the new-task box and the review stay
// plain. Rows in islands, as in Settings B (owner's pick, 2026-12-02): what
// was on when the page opened comes first, so a glance shows the setup; a
// row flipped now stays where it is until the next visit.
import type { Component } from "svelte";
import { untrack } from "svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import SchedulesSwitch from "../schedules/SchedulesSwitch.svelte";
import AgentLimitField from "./AgentLimitField.svelte";
import AttemptsField from "./AttemptsField.svelte";
import ContextMeterField from "./ContextMeterField.svelte";
import FrameRateField from "./FrameRateField.svelte";
import MultiRepoField from "./MultiRepoField.svelte";
import NamesHereField from "./NamesHereField.svelte";
import PassportField from "./PassportField.svelte";
import PlanFirstField from "./PlanFirstField.svelte";
import PlanLimitsField from "./PlanLimitsField.svelte";
import ResourcesField from "./ResourcesField.svelte";
import RunTestsField from "./RunTestsField.svelte";
import TakeRecommendedField from "./TakeRecommendedField.svelte";
import TemplatesField from "./TemplatesField.svelte";
import TerminalStartField from "./TerminalStartField.svelte";
import WebInspectorField from "./WebInspectorField.svelte";

type Pref =
  | "planFirst"
  | "attempts"
  | "multiRepo"
  | "showResources"
  | "contextMeter"
  | "planLimits"
  | "showPassport"
  | "frameRate"
  | "webInspector";
type Row = { pref: Pref; field: Component; group: "tasks" | "review" };

const ROWS: Row[] = [
  { pref: "planFirst", field: PlanFirstField, group: "tasks" },
  { pref: "attempts", field: AttemptsField, group: "tasks" },
  { pref: "multiRepo", field: MultiRepoField, group: "tasks" },
  { pref: "showResources", field: ResourcesField, group: "review" },
  { pref: "contextMeter", field: ContextMeterField, group: "review" },
  { pref: "planLimits", field: PlanLimitsField, group: "review" },
  { pref: "showPassport", field: PassportField, group: "review" },
  { pref: "frameRate", field: FrameRateField, group: "review" },
  { pref: "webInspector", field: WebInspectorField, group: "review" },
];

/** What was on when the page opened: read once, so rows do not jump under the pointer. */
const on = untrack(() => new Set(ROWS.filter((r) => agentPrefs[r.pref]).map((r) => r.pref)));
const first = ROWS.filter((r) => on.has(r.pref));
const tasks = ROWS.filter((r) => r.group === "tasks" && !on.has(r.pref));
const review = ROWS.filter((r) => r.group === "review" && !on.has(r.pref));
</script>

{#if first.length > 0}
  <section aria-labelledby="extras-on" class="group">
    <h3 id="extras-on">On</h3>
    <div class="box">
      {#each first as row (row.pref)}<row.field />{/each}
    </div>
  </section>
{/if}
<section aria-labelledby="extras-tasks" class="group">
  <h3 id="extras-tasks">Starting tasks</h3>
  <div class="box">
    {#each tasks as row (row.pref)}<row.field />{/each}
    <SchedulesSwitch />
    <TakeRecommendedField />
    <NamesHereField />
    <AgentLimitField research />
  </div>
</section>
<section aria-labelledby="extras-review" class="group">
  <h3 id="extras-review">Reviewing and watching</h3>
  <div class="box">
    {#each review as row (row.pref)}<row.field />{/each}
    <TerminalStartField />
    <RunTestsField />
  </div>
</section>
<!-- The list is the region; this heading names it. -->
<div class="group">
  <h3 id="extras-templates">Task templates</h3>
  <div class="box"><TemplatesField labelledby="extras-templates" /></div>
</div>

<style>
  .group + .group {
    margin-top: var(--sp-5);
  }
</style>
