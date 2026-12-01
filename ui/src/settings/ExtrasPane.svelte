<script lang="ts">
// Settings > Extras on the board (docs/specs/redesign-board.md, G2): every
// feature that is off until the person wants it, one switch each, so the
// board, the composer and the review stay plain. The switches are the same
// fields the old UI shows under Agents > Extra features.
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
</script>

<p class="lead">Each one adds one thing to the screen where you use it.</p>
<section aria-labelledby="extras-tasks" class="group">
  <h3 id="extras-tasks">Starting tasks</h3>
  <div class="box">
    <PlanFirstField />
    <AttemptsField />
    <ModelField />
    <MultiRepoField />
    <SchedulesSwitch />
    <AgentLimitField research />
  </div>
</section>
<section aria-labelledby="extras-review" class="group">
  <h3 id="extras-review">Reviewing and watching</h3>
  <div class="box">
    <SecondOpinionField />
    <ResourcesField />
    <PassportField />
    <TerminalStartField />
  </div>
</section>
<section aria-labelledby="extras-templates" class="group">
  <h3 id="extras-templates">Task templates</h3>
  <div class="box"><TemplatesField /></div>
</section>

<style>
  .lead {
    margin: 0 0 var(--sp-4);
    color: var(--text-2);
  }
  .group + .group {
    margin-top: var(--sp-5);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
</style>
