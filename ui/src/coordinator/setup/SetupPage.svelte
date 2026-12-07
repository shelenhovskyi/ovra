<script lang="ts">
// "Set up the Coordinator" (docs/specs/coordinator-setup.md, variant A): a
// page in place of the conversation, opened from More or the palette.
// Decides, access for new tasks, Pace, Computer, who does what, the agent
// templates (each in a sheet at the right) and, folded, More settings naming
// only what differs. `‹ Coordinator` and Esc go back.
import { untrack } from "svelte";
import Centre from "../../centre/Centre.svelte";
import { focusLost, takeLostFocus } from "../../kit/focus-lost";
import type { CatalogItem, Listed, Place, Project, Template } from "../../lib/protocol";
import AgentLimitField from "../../settings/AgentLimitField.svelte";
import { useOvra } from "../../shell/context";
import Icon from "../../shell/Icon.svelte";
import { coordinatorPlans } from "../memory/plan.svelte";
import { coordinatorThread } from "../thread.svelte";
import AccessRow from "./AccessRow.svelte";
import Chips from "./Chips.svelte";
import MoreSettings from "./MoreSettings.svelte";
import Steps from "./Steps.svelte";
import TemplateSheet from "./TemplateSheet.svelte";
import { custom, setupPage, team } from "./team.svelte";
import { fromSubagent, summary } from "./templates";
import { type Choice, COMPUTER, DECIDES, moreDiffers, PACE } from "./words";

const { project }: { project: Project } = $props();
const { transport } = useOvra();
const threads = coordinatorThread(transport);
const teams = team(transport);
const plans = coordinatorPlans(transport);
const keepsPlan = $derived(plans.plan(project.id)?.on ?? false);

const setup = $derived(teams.setup(project.id));
const own = $derived(setup ? custom(setup) : null);
/** One control for agents at once: the levels, or Custom with the person's own number under it (said once, in the field). */
const computers = $derived<readonly Choice<string>[]>([
  ...COMPUTER,
  ["custom", own === null ? "Custom…" : "Custom", "Your own number of agents at once."],
]);
/** Custom was picked here: its number field shows before a number of its own was kept. */
let customOpen = $state(false);
const showsCustom = $derived(own !== null || customOpen);
/** What More settings changes from the default, named on its folded row. */
const differs = $derived([...(keepsPlan ? ["Keeps a plan"] : []), ...moreDiffers(setup?.more ?? {})]);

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
        <section aria-labelledby="setup-decides">
          <h3 id="setup-decides">Decides</h3>
          <Chips
            label="Decides"
            testid="coordinator-decides"
            choices={DECIDES}
            value={threads.decides(project.id)}
            onpick={(d) => void run(threads.setDecides(project.id, d))}
          />
          <AccessRow {project} />
        </section>
        {#if setup}
          <section aria-labelledby="setup-pace">
            <h3 id="setup-pace">Pace</h3>
            <Chips
              label="Pace"
              testid="setup-pace-chips"
              choices={PACE}
              value={setup.pace}
              onpick={(pace) => void run(teams.setPace(project.id, pace))}
            />
          </section>
          <section aria-labelledby="setup-computer">
            <h3 id="setup-computer">Computer</h3>
            <Chips
              label="Computer"
              testid="setup-computer-chips"
              choices={computers}
              value={showsCustom ? "custom" : setup.computer}
              onpick={(c) => {
                customOpen = c === "custom";
                if (c !== "custom") void run(teams.setComputer(project.id, c as typeof setup.computer));
              }}
            />
            {#if showsCustom}<AgentLimitField />{/if}
          </section>
          <section aria-labelledby="setup-who">
            <h3 id="setup-who">Who does what</h3>
            <Steps
              templates={setup.templates}
              steps={setup.steps}
              onchange={(steps) => void run(teams.setSteps(project.id, steps))}
            />
            <div class="cloud">
              <span class="text">
                <label for="setup-cloud">Agents in the cloud</label>
                {#if setup.cloud}<span class="hint" id="setup-cloud-why"
                    >Agents you send to the cloud take this project's code to GitHub and to Anthropic's cloud.</span
                  >{/if}
              </span>
              <input
                id="setup-cloud"
                type="checkbox"
                role="switch"
                checked={setup.cloud ?? false}
                aria-describedby={setup.cloud ? "setup-cloud-why" : undefined}
                data-testid="setup-cloud"
                onchange={(e) => void run(teams.setCloud(project.id, e.currentTarget.checked), true)}
              />
            </div>
          </section>
          <section aria-labelledby="setup-agents">
            <div class="heading">
              <h3 id="setup-agents">Agents</h3>
              <span class="buttons">
                {#if importable.length > 0}<button type="button" class="btn quiet sm" onclick={() => void useSubagents()}
                    >Use from .claude/agents</button
                  >{/if}
                <button type="button" class="btn sm" data-testid="setup-add-agent" bind:this={addAgent} onclick={() => openSheet("new")}
                  ><Icon name="plus" small />Add agent…</button
                >
              </span>
            </div>
            {#if setup.templates.length > 0}
              <ul class="agents" data-testid="setup-agents">
                {#each setup.templates as listed (`${listed.place}/${listed.template.name}`)}
                  <li>
                    <button type="button" class="agent" class:off={listed.problem} onclick={() => openSheet(listed)}>
                      <span class="name">{listed.template.name}</span>
                      <span class="what">{listed.problem ?? summary(listed.template)}</span>
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
          <details class="more" data-testid="setup-more">
            <summary
              >More settings{#if differs.length > 0}<span class="differs">{differs.join(" · ")}</span>{/if}</summary
            >
            <div class="more-body">
              <label class="keep" title="The Coordinator keeps the goal, the stops on the way and what was not taken in .ovra/plan.md">
                <input
                  type="checkbox"
                  checked={keepsPlan}
                  data-testid="setup-keep-plan"
                  onchange={(e) => void run(plans.setOn(project.id, e.currentTarget.checked))}
                />
                Keep a plan
              </label>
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
    gap: var(--sp-6);
    padding: var(--sp-4) var(--centre-inset) var(--sp-8);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  h3 {
    margin: 0;
    font: var(--t-headline);
  }
  .heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--gap-ctl);
  }
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
  .agents {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .agent {
    display: flex;
    align-items: baseline;
    gap: var(--sp-3);
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    font: inherit;
    color: var(--text);
    text-align: left;
    background: var(--s2);
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .agent:hover {
    background: var(--s3);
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
  .more summary {
    display: flex;
    gap: var(--sp-3);
    align-items: center;
    margin-inline: calc(-1 * var(--sp-2));
    padding: var(--sp-1) var(--sp-2);
    font: var(--t-headline);
    border-radius: var(--r-control);
  }
  .more summary:hover {
    background: var(--sel);
  }
  .more summary::before {
    margin-right: calc(var(--sp-1) - var(--sp-3));
  }
  .keep {
    display: flex;
    gap: var(--gap-ctl);
    align-items: center;
  }
  .more-body {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin-top: var(--sp-2);
  }
  .cloud {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0 var(--sp-4);
    margin-top: var(--sp-2);
  }
  .cloud .text {
    display: flex;
    flex-direction: column;
  }
  .hint {
    font: var(--t-caption);
    color: var(--text-2);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
  @media (forced-colors: active) {
    .agent {
      border: 1px solid ButtonText;
    }
  }
</style>
