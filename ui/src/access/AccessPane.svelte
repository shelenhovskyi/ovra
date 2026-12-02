<script lang="ts">
// Settings > Access on the board (docs/specs/redesign-board.md, A3a and A3b):
// what new tasks of the project start with; without a sandbox, the two
// yeses that let levels and saved answers count; the folders, ending in the
// fixed row "Everything else on this computer"; what always asks, even with
// full access; the answers the person saved, removable; and the pages for
// sites, keys, the project's own agent settings, all rules and the log.
import { untrack } from "svelte";
import { announce } from "../kit/announce.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import type { AccessLevel } from "../lib/protocol";
import { foldersOf } from "../policy/folders";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { openSettings } from "../settings/commands";
import FoldersPane from "../settings/FoldersPane.svelte";
import type { PaneId } from "../settings/panes.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import AccessMenu from "./AccessMenu.svelte";
import { thisComputer } from "./here.svelte";
import { type Choice, inForce, levelsCount, type Saved, savedAnswers } from "./levels";
import {
  ALWAYS_ASKS,
  checksOnly,
  commandsReach,
  commandsRow,
  EVERYTHING_ELSE,
  LEVEL_NAMES,
  levelsSwitch,
  levelsWait,
  onlyYou,
  savedAnswersSwitch,
} from "./words";

const { transport, workspace } = useOvra();
const computer = thisComputer(transport);
const policy = new ProjectPolicy(transport);

$effect(() => () => policy.dispose());
$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => void policy.show(project));
});

let busy = $state(false);
let error = $state<string | null>(null);
/** What the last removal did, with its Undo. */
let removed = $state<{ text: string; rules: NonNullable<typeof policy.rules> } | null>(null);

const here = $derived(computer.here);
const counts = $derived(levelsCount(here, policy.unsandboxed));
const level = $derived(inForce(policy.newTasks, counts));
const saved = $derived(policy.rules ? savedAnswers(policy.rules) : []);
const stay = $derived(
  policy.rules ? foldersOf(policy.rules).flatMap((f) => (f.level === "write" ? [] : [f.folder])) : [],
);
const name = $derived(workspace.project?.name ?? "this project");

async function run(change: () => Promise<void>): Promise<boolean> {
  if (busy) return false;
  busy = true;
  try {
    await change();
    error = null;
    return true;
  } catch (err) {
    error = reason(err);
    return false;
  } finally {
    busy = false;
  }
}

async function choose(to: AccessLevel, how: Choice): Promise<void> {
  try {
    await policy.setNewTasks(
      to,
      how.optIn || how.commands || policy.unsandboxed,
      how.commands || (policy.unsandboxed && policy.unsandboxedCommands),
    );
  } catch (err) {
    throw new Error(reason(err));
  }
  announce(`New tasks in ${name} start with ${LEVEL_NAMES[to]}.`);
}

async function remove(answer: Saved): Promise<void> {
  const rules = policy.rules;
  if (!rules) return;
  if (
    await run(() =>
      policy.save(
        rules.filter((_, i) => i !== answer.index),
        rules,
      ),
    )
  )
    removed = { text: `${answer.prefix ? "The prefix rule for" : "The answer for"} ${answer.text} is removed.`, rules };
}

async function undo(): Promise<void> {
  const back = removed;
  const now = policy.rules;
  if (!back || !now) return;
  if (await run(() => policy.save(back.rules, now))) removed = null;
}

function page(id: PaneId): void {
  openSettings(id);
}

function log(): void {
  settingsWindow.close(false);
  workspace.openSheet({ kind: "view", name: "audit" });
}
</script>

{#snippet toggle(label: string, line: string, on: () => boolean, set: (on: boolean) => Promise<void>, id: string)}
  <label class="row">
    <span class="text"><strong>{label}</strong><span class="line" id="{id}-line">{line}</span></span>
    <input
      type="checkbox"
      role="switch"
      checked={on()}
      disabled={policy.rules === null || busy}
      aria-describedby="{id}-line"
      data-testid={id}
      onchange={(event) => {
        const input = event.currentTarget;
        // What the core keeps, also after a refusal.
        void run(() => set(input.checked)).then(() => (input.checked = on()));
      }}
    />
  </label>
{/snippet}

{#snippet link(id: PaneId, title: string, line: string)}
  <button type="button" class="row link" onclick={() => page(id)} data-testid="access-open-{id}"
    ><span class="text"><strong>{title}</strong><span class="line">{line}</span></span><Icon
      name="chevron-right"
      small
    /></button
  >
{/snippet}

<div class="access" data-testid="access-pane">
  {#if !workspace.project}
    <p class="line">Open a project to set what its agents may do without asking.</p>
  {:else}
    <section>
      <h3>New tasks start with</h3>
      <div class="box">
        <AccessMenu
          heading="You can change it for one task from the task itself."
          levels={policy.levels}
          current={level}
          {here}
          {counts}
          commands={policy.unsandboxedCommands}
          commandsReach={commandsReach(here, name)}
          project={name}
          stored={policy.newTasks}
          suggest={policy.suggested ? policy.newTasks : null}
          {stay}
          onchoose={choose}
        />
      </div>
    </section>

    {#if computer.known && !here.sandbox}
      <section>
        <h3>Without a sandbox</h3>
        <div class="box">
          {@render toggle(
            `Levels on ${here.computer}`,
            [levelsSwitch(here, policy.unsandboxed), policy.unsandboxed ? null : levelsWait(policy.newTasks)]
              .filter(Boolean)
              .join(" "),
            () => policy.unsandboxed,
            (on) => policy.setLevelsWithoutSandbox(on),
            "access-levels-switch",
          )}
          {@render toggle(
            `Saved answers on ${here.computer}`,
            savedAnswersSwitch(here, policy.savedAnswersOn, saved.length),
            () => policy.savedAnswersOn,
            (on) => policy.setSavedAnswers(on),
            "access-saved-switch",
          )}
        </div>
      </section>
    {/if}

    {#if policy.unsandboxedCommands}
      <!-- Shown wherever it is on: a task without a trusted sandbox can turn it on on any computer. -->
      <section>
        <h3>Commands without a sandbox</h3>
        <div class="box">
          <div class="row" data-testid="access-commands-row">
            <span class="text"
              ><strong>{commandsRow(here).title}</strong><span class="line">{commandsRow(here).line}</span></span
            >
            <button
              type="button"
              class="btn quiet sm"
              disabled={busy}
              data-testid="access-commands-off"
              onclick={() => void run(() => policy.stopCommandsWithoutSandbox())}>Turn off</button
            >
          </div>
        </div>
      </section>
    {/if}

    <section>
      <h3>Folders</h3>
      <div class="box">
        <p class="line">A rule you made stricter stays, even for a task with full access.</p>
        <div class="row">
          <span class="text"><strong>{name}</strong><span class="line">The project: each task works in a separate copy, at its level.</span></span>
        </div>
        <FoldersPane />
        <div class="row" data-testid="access-everything-else">
          <span class="text"><strong>{EVERYTHING_ELSE.title}</strong><span class="line">{EVERYTHING_ELSE.line}</span></span>
          <span class="line">{EVERYTHING_ELSE.level}</span>
        </div>
      </div>
      {#if checksOnly(here)}<p class="line after">{checksOnly(here)}</p>{/if}
    </section>

    <section>
      <h3>Always asks, even with full access</h3>
      <div class="box">
        {#each ALWAYS_ASKS as row (row.title)}
          <div class="row"><span class="text"><strong>{row.title}</strong><span class="line">{row.line}</span></span></div>
        {/each}
      </div>
      {#if checksOnly(here)}<p class="line after">{checksOnly(here)}</p>{/if}
    </section>

    <section>
      <h3>Never asks about</h3>
      <div class="box" data-testid="access-saved">
        <p class="line">Answers you saved with “Always allow”. Exact, unless marked as a prefix rule.</p>
        {#each saved as answer (answer.index)}
          <div class="row" data-testid="access-saved-row">
            {#if answer.prefix}<span class="mark">Prefix rule</span>{/if}
            <span class="text"
              ><code class="cmd" title={answer.text}
                >{answer.prefix ? "anything that starts with " : ""}{answer.text}</code
              ><span class="line">{answer.rule.tool}{answer.since ? ` · since ${answer.since}` : ""}</span></span
            >
            <button
              type="button"
              class="btn quiet icon"
              aria-label="Remove the answer for {answer.text}"
              title="Remove"
              disabled={busy}
              onclick={() => void remove(answer)}><Icon name="close" small /></button
            >
          </div>
        {:else}
          <p class="line">None yet.</p>
        {/each}
        {#if removed}
          <span class="row">
            <ResultLine text={removed.text} />
            <button type="button" class="btn quiet sm" disabled={busy} onclick={() => void undo()}>Undo</button>
          </span>
        {/if}
      </div>
      <p class="line after">{onlyYou(here)}</p>
    </section>

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <section>
      <h3>More</h3>
      <div class="box">
        {@render link("network", "Sites the agent's own fetch may open without asking", "The hosts agents in a sandbox may reach.")}
        {@render link("keys", "Keys", "Agents ask before the first use of each key.")}
        {@render link("trust", "Project's own agent settings", "Whether agents load this project's hooks, rules and skills.")}
        {@render link("rules", "All rules", "Every rule of this project, in the order they are checked.")}
        <button type="button" class="row link" onclick={log} data-testid="access-open-log"
          ><span class="text"><strong>Activity log</strong><span class="line">Every command and file change, by task.</span></span><Icon
            name="chevron-right"
            small
          /></button
        >
      </div>
    </section>
  {/if}
</div>

<style>
  .access {
    display: flex;
    flex-direction: column;
    gap: var(--sp-6);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  h3 {
    margin: 0;
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .line {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .after {
    padding: 0 var(--sp-4);
  }
  .cmd {
    overflow: hidden;
    font-family: var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mark {
    flex: none;
    padding: 0 var(--sp-2);
    border: 1px solid var(--separator);
    border-radius: var(--r-pill);
    color: var(--text-2);
    font: var(--t-small);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
