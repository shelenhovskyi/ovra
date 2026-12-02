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
import ModelField from "./ModelField.svelte";
import MultiRepoField from "./MultiRepoField.svelte";
import PassportField from "./PassportField.svelte";
import PlanFirstField from "./PlanFirstField.svelte";
import ResourcesField from "./ResourcesField.svelte";
import SecondOpinionField from "./SecondOpinionField.svelte";
import TemplatesField from "./TemplatesField.svelte";
import TerminalStartField from "./TerminalStartField.svelte";

type Pref = "planFirst" | "attempts" | "pickModel" | "multiRepo" | "secondOpinion" | "showResources" | "showPassport";
type Row = { pref: Pref; field: Component; group: "tasks" | "review" };

const ROWS: Row[] = [
  { pref: "planFirst", field: PlanFirstField, group: "tasks" },
  { pref: "attempts", field: AttemptsField, group: "tasks" },
  { pref: "pickModel", field: ModelField, group: "tasks" },
  { pref: "multiRepo", field: MultiRepoField, group: "tasks" },
  { pref: "secondOpinion", field: SecondOpinionField, group: "review" },
  { pref: "showResources", field: ResourcesField, group: "review" },
  { pref: "showPassport", field: PassportField, group: "review" },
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
    <div class="isl">
      {#each first as row (row.pref)}<row.field />{/each}
    </div>
  </section>
{/if}
<section aria-labelledby="extras-tasks" class="group">
  <h3 id="extras-tasks">Starting tasks</h3>
  <div class="isl">
    {#each tasks as row (row.pref)}<row.field />{/each}
    <SchedulesSwitch />
    <AgentLimitField research />
  </div>
</section>
<section aria-labelledby="extras-review" class="group">
  <h3 id="extras-review">Reviewing and watching</h3>
  <div class="isl">
    {#each review as row (row.pref)}<row.field />{/each}
    <TerminalStartField />
  </div>
</section>
<!-- The list is the region; this heading names it. -->
<div class="group">
  <h3 id="extras-templates">Task templates</h3>
  <div class="isl pad"><TemplatesField labelledby="extras-templates" /></div>
</div>

<style>
  .group + .group {
    margin-top: var(--sp-5);
  }
  h3 {
    margin: 0 0 var(--sp-2) var(--sp-1);
    font: var(--t-caption);
    font-weight: 600;
    color: var(--text-2);
  }
  /* An island of rows: name and one short line on the left, the switch at the end. */
  .isl {
    background: var(--s2);
    border-radius: var(--r-md);
  }
  .isl.pad {
    padding: var(--sp-3) var(--sp-4);
  }
  .isl > :global(*) {
    padding: var(--sp-2) var(--sp-4);
  }
  .isl > :global(* + *) {
    border-top: 1px solid var(--separator);
  }
  .isl :global(.xrow) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0 var(--sp-4);
    min-height: 44px;
  }
  .isl :global(.xrow > .text) {
    display: flex;
    flex-direction: column;
  }
  .isl :global(.xrow > .error) {
    grid-column: 1 / -1;
  }
  .isl :global(.hint) {
    margin: 0;
    font: var(--t-caption);
    font-weight: 400;
    color: var(--text-2);
  }
  @media (forced-colors: active) {
    .isl {
      border: 1px solid CanvasText;
    }
  }
</style>
