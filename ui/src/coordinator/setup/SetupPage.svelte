<script lang="ts">
// "Set up the Coordinator" (docs/specs/coordinator-setup.md): a page in
// place of the conversation, opened from More or the palette. Islands of
// rows in plain words (variant A of the friendlier set-up, owner 2026-12-08):
// Plan, Working with you, Speed and your plan, Team with the agent templates
// (each in a sheet at the right) and, folded, More naming what it holds or
// what differs there. `‹ Coordinator` and Esc go back.
import { untrack } from "svelte";
import { agentSessions } from "../../agents/sessions.svelte";
import Centre from "../../centre/Centre.svelte";
import { focusLost, takeLostFocus } from "../../kit/focus-lost";
import type { CatalogItem, Listed, More, Place, Project, Template } from "../../lib/protocol";
import AgentLimitField from "../../settings/AgentLimitField.svelte";
import { useOvra } from "../../shell/context";
import Icon from "../../shell/Icon.svelte";
import { memoryPage } from "../memory/notes.svelte";
import { coordinatorPlans, DRAFT_PLAN } from "../memory/plan.svelte";
import { coordinatorThread } from "../thread.svelte";
import AccessRow from "./AccessRow.svelte";
import Chips from "./Chips.svelte";
import ChoiceMenu from "./ChoiceMenu.svelte";
import MoreSettings from "./MoreSettings.svelte";
import Steps from "./Steps.svelte";
import TemplateSheet from "./TemplateSheet.svelte";
import { custom, setupPage, team } from "./team.svelte";
import { fromSubagent, summary } from "./templates";
import { type Choice, COMPUTER, DECIDES, moreDiffers, PACE, QUIET_LINE, REPORTS } from "./words";

const { project }: { project: Project } = $props();
const { transport } = useOvra();
const threads = coordinatorThread(transport);
const teams = team(transport);
const plans = coordinatorPlans(transport);
const plan = $derived(plans.plan(project.id));
const keepsPlan = $derived(plan?.on ?? false);
const stops = $derived(plan?.stops?.length ?? 0);
const planLine = $derived.by(() => {
  if (!plan?.goal && stops === 0) return "No plan yet.";
  const done = (plan?.stops ?? []).filter((s) => s.state === "done").length;
  const at = stops > 0 ? `${done} of ${stops} steps` : "No steps yet";
  return plan?.goal ? `${plan.goal} · ${at}` : at;
});
const sessions = agentSessions(transport);

const setup = $derived(teams.setup(project.id));
const own = $derived(setup ? custom(setup) : null);
/** One control for agents at once: the levels, or Custom with the person's own number under it (said once, in the field). */
const computers = $derived<readonly Choice<string>[]>([
  ...COMPUTER,
  ["custom", own === null ? "Your own number…" : String(own), "Your own number of agents at once."],
]);
/** Custom was picked here: its number field shows before a number of its own was kept. */
let customOpen = $state(false);
const showsCustom = $derived(own !== null || customOpen);
/** What More changes from the default, named on its folded row; else what it holds. */
const differs = $derived(moreDiffers(setup?.more ?? {}));
const MORE_HOLDS = "After Keep, long tasks, done means";
const decides = $derived(threads.decides(project.id));
const reports = $derived(setup?.more?.reports ?? "ends");
const quiet = $derived(setup?.more?.quiet);

/** The line of the picked choice. */
function labelLine<T extends string>(choices: readonly Choice<T>[], value: T): string {
  return choices.find(([v]) => v === value)?.[2] ?? "";
}

/**
 * `patch` with the person's time zone, which the daily report and quiet
 * hours read; dropped once neither is on.
 */
function zoned(patch: Partial<More>): Partial<More> {
  const next = { ...(setup?.more ?? {}), ...patch };
  const needs = next.reports === "daily" || next.quiet !== undefined;
  return { ...patch, time_zone: needs ? Intl.DateTimeFormat().resolvedOptions().timeZone : undefined };
}

/** The other end of quiet hours is kept when one time changes; an empty field leaves them. */
function setQuiet(end: "from" | "to", time: string): void {
  if (!quiet || time === "") return;
  void run(teams.setMore(project.id, zoned({ quiet: { ...quiet, [end]: time } })));
}

function openPlan(): void {
  setupPage.open = false;
  memoryPage.show("plan");
}

/** "Plan it together": back to the conversation, where the Coordinator drafts it. */
async function draftPlan(): Promise<void> {
  setupPage.open = false;
  await run(sessions.tellCoordinator(project.id, DRAFT_PLAN));
}

/** The template in the sheet: a listed one, "new", or none. */
let sheet = $state<Listed | "new" | null>(null);
/** What opened the sheet: focus goes back there when it closes, or to Add agent if that row went. */
let opener: Element | null = null;
let addAgent = $state<HTMLButtonElement>();

function openSheet(which: Listed | "new"): void {
  opener = document.activeElement;
  sheet = which;
}

function closeSheet(): void {
  sheet = null;
  setTimeout(() => {
    if (!focusLost()) return;
    const back = opener instanceof HTMLElement && opener.isConnected ? opener : addAgent;
    back?.focus();
  }, 0);
}
let error = $state<string | null>(null);
let frame = $state<HTMLElement>();
let subagents = $state<CatalogItem[]>([]);
const importable = $derived(
  subagents.filter((s) => !setup?.templates.some((t) => t.template.name === fromSubagent(s.name, null, "")?.name)),
);

$effect(() => {
  const id = project.id;
  untrack(() => {
    void loadSubagents(id);
    plans.load(id).catch(() => {});
  });
});

async function loadSubagents(id: string): Promise<void> {
  try {
    const { data } = await transport.call({ method: "catalog.list", params: { project: id } });
    subagents = data.items.filter((i) => i.kind === "subagent" && i.path.startsWith(".claude/agents/"));
  } catch {
    subagents = [];
  }
}

/** Makes a Claude template from each of the project's Claude subagents that has none yet. */
async function useSubagents(): Promise<void> {
  error = null;
  try {
    for (const item of importable) {
      const { data } = await transport.call({
        method: "fs.read_file",
        params: { project: project.id, path: item.path },
      });
      const made = data.body.kind === "text" ? fromSubagent(item.name, item.description, data.body.text) : null;
      if (made) await teams.saveTemplate(project.id, "project", made);
    }
  } catch (err) {
    error = reason(err);
  }
}

function reason(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

async function run(change: Promise<void>, why = false): Promise<void> {
  error = null;
  try {
    await change;
  } catch (err) {
    error = why ? reason(err) : "Could not change it. Try again.";
  }
}

function back(): void {
  setupPage.open = false;
}

/** Esc goes back to the conversation, unless something on top took it. */
function key(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented || sheet) return;
  // A popover over the page (the access menu) makes the page inert and closes first.
  if (!frame || frame.closest("[inert]") || document.querySelector("dialog:modal, [role=menu]")) return;
  event.preventDefault();
  back();
}

const taken = $derived(setup ? [...new Set(setup.templates.map((t) => t.template.name))] : []);
</script>

<svelte:window onkeydown={key} />

<div class="setup" bind:this={frame}>
  <Centre label="Set up" place="coordinator-setup">
    {#snippet trail()}
      <button type="button" class="btn quiet sm" data-testid="setup-back" onclick={back} {@attach takeLostFocus}
        ><Icon name="chevron-left" small />Coordinator</button
      >
    {/snippet}
    {#snippet body()}
      <div class="page" data-testid="setup-page">
        <h3 id="setup-plan">Plan</h3>
        <div class="box" role="group" aria-labelledby="setup-plan">
          <label class="xrow">
            <span class="text"
              ><span>Keep a plan</span><span class="hint">Goal and steps, written down.</span></span
            >
            <input
              type="checkbox"
              role="switch"
              checked={keepsPlan}
              data-testid="setup-keep-plan"
              onchange={(e) => void run(plans.setOn(project.id, e.currentTarget.checked))}
            />
          </label>
          {#if keepsPlan}
            <div class="xrow" data-testid="setup-plan-row">
              <span class="text"><span>Plan</span><span class="hint">{planLine}</span></span>
              {#if stops > 0 || plan?.goal}
                <button type="button" class="btn sm" onclick={openPlan}>Open</button>
              {:else}
                <button type="button" class="btn sm" onclick={() => void draftPlan()}>Plan it together</button>
              {/if}
            </div>
          {/if}
        </div>

        <h3 id="setup-with-you">Working with you</h3>
        <div class="box" role="group" aria-labelledby="setup-with-you">
          <div class="xrow">
            <span class="text"
              ><span id="setup-decides">How much it decides alone</span>{#if decides !== "balanced"}<span class="hint"
                  >{labelLine(DECIDES, decides)}</span
                >{/if}</span
            >
            <Chips
              label="How much it decides alone"
              testid="coordinator-decides"
              choices={DECIDES}
              value={decides}
              line={false}
              onpick={(d) => void run(threads.setDecides(project.id, d))}
            />
          </div>
          <AccessRow {project} />
          {#if setup}
            <div class="xrow">
              <span class="text">Tell me</span>
              <ChoiceMenu
                label="Tell me"
                testid="setup-reports"
                choices={REPORTS}
                value={reports}
                onpick={(r) => void run(teams.setMore(project.id, zoned({ reports: r === "ends" ? undefined : r })))}
              />
            </div>
            <label class="xrow">
              <span class="text"
                ><span>Quiet hours</span>{#if quiet}<span class="hint">{QUIET_LINE}</span>{/if}</span
              >
              {#if quiet}
                <span class="times">
                  <input
                    type="time"
                    aria-label="Quiet from"
                    data-testid="setup-quiet-from"
                    value={quiet.from}
                    onchange={(e) => setQuiet("from", e.currentTarget.value)}
                  />–<input
                    type="time"
                    aria-label="Quiet until"
                    data-testid="setup-quiet-to"
                    value={quiet.to}
                    onchange={(e) => setQuiet("to", e.currentTarget.value)}
                  />
                </span>
              {/if}
              <input
                type="checkbox"
                role="switch"
                checked={quiet !== undefined}
                data-testid="setup-quiet"
                onchange={(e) =>
                  void run(
                    teams.setMore(
                      project.id,
                      zoned({ quiet: e.currentTarget.checked ? { from: "22:00", to: "08:00" } : undefined }),
                    ),
                  )}
              />
            </label>
          {/if}
        </div>
        {#if setup}
          <h3 id="setup-speed">Speed and your plan</h3>
          <div class="box" role="group" aria-labelledby="setup-speed">
            <div class="xrow">
              <span class="text"
                ><span>Speed</span>{#if setup.pace !== "standard"}<span class="hint">{labelLine(PACE, setup.pace)}</span
                  >{/if}</span
              >
              <ChoiceMenu
                label="Speed"
                testid="setup-pace"
                choices={PACE}
                value={setup.pace}
                onpick={(pace) => void run(teams.setPace(project.id, pace))}
              />
            </div>
            <div class="xrow">
              <span class="text"
                ><span>Agents at once</span></span
              >
              <ChoiceMenu
                label="Agents at once"
                testid="setup-computer"
                choices={computers}
                value={showsCustom ? "custom" : setup.computer}
                onpick={(c) => {
                  customOpen = c === "custom";
                  if (c !== "custom") void run(teams.setComputer(project.id, c as typeof setup.computer));
                }}
              />
            </div>
            {#if showsCustom}<AgentLimitField />{/if}
          </div>

          <h3 id="setup-who">Team</h3>
          <div class="box" role="group" aria-labelledby="setup-who">
            <Steps
              templates={setup.templates}
              steps={setup.steps}
              onchange={(steps) => void run(teams.setSteps(project.id, steps))}
            />
            <label class="xrow">
              <span class="text">
                <span>Agents in the cloud</span>
                {#if setup.cloud}<span class="hint" id="setup-cloud-why"
                    >Agents you send to the cloud take this project's code to GitHub and to Anthropic's cloud.</span
                  >{/if}
              </span>
              <input
                type="checkbox"
                role="switch"
                checked={setup.cloud ?? false}
                aria-describedby={setup.cloud ? "setup-cloud-why" : undefined}
                data-testid="setup-cloud"
                onchange={(e) => void run(teams.setCloud(project.id, e.currentTarget.checked), true)}
              />
            </label>
            <div class="xrow">
              <span class="text"
                ><span id="setup-agents">Your agents</span></span
              >
              <span class="buttons">
                {#if importable.length > 0}<button type="button" class="btn quiet sm" onclick={() => void useSubagents()}
                    >Use from .claude/agents</button
                  >{/if}
                <button type="button" class="btn sm" data-testid="setup-add-agent" bind:this={addAgent} onclick={() => openSheet("new")}
                  ><Icon name="plus" small />Add agent</button
                >
              </span>
            </div>
            {#each setup.templates as listed (`${listed.place}/${listed.template.name}`)}
              <button type="button" class="agent" class:off={listed.problem} data-testid="setup-agent" onclick={() => openSheet(listed)}>
                <span class="name">{listed.template.name}</span>
                <span class="what">{listed.problem ?? summary(listed.template)}</span>
              </button>
            {/each}
          </div>

          <details class="more" data-testid="setup-more">
            <summary>More<span class="differs">{differs.length > 0 ? differs.join(" · ") : MORE_HOLDS}</span></summary>
            <div class="box">
              <MoreSettings
                project={project.id}
                more={setup.more ?? {}}
                templates={setup.templates.map((t) => t.template)}
                onchange={(id, patch) => void run(teams.setMore(id, patch))}
              />
            </div>
          </details>
        {/if}
        {#if error}<p class="error" role="alert">{error}</p>{/if}
      </div>
    {/snippet}
  </Centre>
  {#if sheet && setup}
    {#key sheet}
      <TemplateSheet
        listed={sheet === "new" ? null : sheet}
        {taken}
        cloud={setup.cloud ?? false}
        onsave={(place: Place, template: Template) => teams.saveTemplate(project.id, place, template)}
        onremove={(place: Place, name: string) => teams.removeTemplate(project.id, place, name)}
        onclose={closeSheet}
      />
    {/key}
  {/if}
</div>

<style>
  .setup {
    position: relative;
    height: 100%;
    min-width: 0;
  }
  .page {
    display: flex;
    flex-direction: column;
    padding: var(--sp-4) var(--centre-inset) var(--sp-8);
    font: var(--t-body);
  }
  /* A group's name over its island (Settings B). */
  h3 {
    margin: var(--sp-5) 0 var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  h3:first-child {
    margin-top: 0;
  }
  /* An island of rows, as in Settings: each row at least --box-row tall, a hairline between rows. */
  .page :global(.box) {
    display: flex;
    flex-direction: column;
    padding: 0 var(--box-pad);
    background: var(--s2);
    border-radius: var(--r-box);
  }
  .page :global(.box > :not(.steps)),
  .page :global(.box .steps > *) {
    box-sizing: border-box;
    min-height: var(--box-row);
    margin: 0;
    padding: var(--sp-2) 0;
  }
  .page :global(.box > * + *),
  .page :global(.box .steps > * + *) {
    border-top: 1px solid var(--separator);
  }
  .page :global(.box .btn:not(.icon, .quiet)) {
    min-width: var(--btn-min);
  }
  /* A row: its name and one short line on the left, its control at the end. */
  .page :global(.xrow) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 0 var(--sp-4);
  }
  .page :global(.xrow > .text) {
    display: flex;
    flex-direction: column;
    grid-column: 1;
  }
  .page :global(.xrow > :last-child:not(.text)) {
    grid-column: 3;
  }
  .page :global(.hint) {
    font: var(--t-caption);
    color: var(--text-2);
  }
  .page :global(input[type="checkbox"][role="switch"]) {
    flex: none;
    width: var(--sp-10);
    height: var(--sp-6);
    margin: 0;
    appearance: none;
    background: var(--sel) radial-gradient(circle at 12px 50%, var(--text-2) 7px, transparent 7.5px) no-repeat;
    border-radius: var(--r-pill);
    box-shadow: inset 0 0 0 1px var(--text-3);
    cursor: pointer;
  }
  @media (prefers-reduced-motion: no-preference) {
    .page :global(input[type="checkbox"][role="switch"]) {
      transition:
        background-color var(--dur-1) var(--ease-out),
        background-position var(--dur-1) var(--ease-out);
    }
  }
  .page :global(input[type="checkbox"][role="switch"]:checked) {
    background: var(--accent) radial-gradient(circle at 28px 50%, var(--accent-ink) 7px, transparent 7.5px) no-repeat;
    box-shadow: none;
  }
  .times {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .times input {
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  .page .box .agent {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    width: calc(100% + 2 * var(--sp-2));
    margin-inline: calc(-1 * var(--sp-2));
    padding-inline: var(--sp-2);
    font: inherit;
    color: var(--text);
    text-align: left;
    background: none;
    border-inline: 0;
    border-bottom: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .agent:hover {
    background: var(--sel);
  }
  .agent .name {
    font-weight: 600;
  }
  .what,
  .differs {
    font: var(--t-small);
    color: var(--text-2);
  }
  .off .name {
    color: var(--text-2);
  }
  /* The whole line opens it; the shared chevron (theme.css) says it does. */
  .more {
    margin-top: var(--sp-5);
  }
  .more summary {
    display: flex;
    gap: var(--sp-3);
    align-items: center;
    margin-inline: calc(-1 * var(--sp-2));
    padding: var(--sp-1) var(--sp-2);
    font: var(--t-body);
    border-radius: var(--r-control);
  }
  .more summary:hover {
    background: var(--sel);
  }
  .more summary::before {
    margin-right: calc(var(--sp-1) - var(--sp-3));
  }
  .more[open] summary {
    margin-bottom: var(--sp-2);
  }
  .error {
    margin: var(--sp-3) 0 0;
    color: var(--danger);
  }
  @media (forced-colors: active) {
    .page :global(.box) {
      border: 1px solid CanvasText;
    }
  }
</style>
