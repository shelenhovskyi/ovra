<script lang="ts">
// Settings > Access on the board (docs/specs/redesign-board.md, A3a and A3b):
// what new tasks of the project start with; without a sandbox, the two
// yeses that let levels and saved answers count; the folders, ending in the
// fixed row "Everything else on this computer"; what always asks, even with
// full access; what leaves this computer; the answers the person saved, removable; and the pages for
// sites, keys, the project's own agent settings, all rules and the log.
// Folders and what always asks are folded: the page leads with the level.
// Where the sandbox has a switch, the person turns it on here
// (docs/specs/sandbox-switch.md); it is this computer's, not the project's.
import { untrack } from "svelte";
import { announce } from "../kit/announce.svelte";
import UndoLine from "../kit/UndoLine.svelte";
import type { AccessLevel, AccessSwitches, ExtRow, PersonEnvSwitches } from "../lib/protocol";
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
  extensionsLeave,
  LEVEL_NAMES,
  leaves,
  levelsSwitch,
  levelsWait,
  onlyYou,
  sandboxLine,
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

/** The person's environment for agents without a sandbox (docs/specs/person-env.md); this computer's, not the project's. */
let env = $state<PersonEnvSwitches | null>(null);
$effect(() =>
  untrack(() => {
    void transport.call({ method: "agents.person_env" }).then(
      ({ data }) => (env = data),
      () => undefined,
    );
  }),
);

/** Extensions, for the background ones among what leaves this computer. */
let exts = $state<ExtRow[]>([]);
$effect(() => {
  const project = workspace.project?.id;
  untrack(() => {
    void transport.call({ method: "ext.list", params: project ? { project } : {} }).then(
      ({ data }) => (exts = data),
      () => undefined,
    );
  });
});

/** A remote machine's own switches (ADR 0016, amendment 2026-12-07); its window only. */
const machine = transport.remote ?? null;
let switches = $state<AccessSwitches | null>(null);
$effect(() =>
  untrack(() => {
    if (!machine) return;
    void transport.call({ method: "agents.access_switches" }).then(
      ({ data }) => (switches = data),
      () => undefined,
    );
  }),
);

async function setSwitches(change: Partial<AccessSwitches>): Promise<void> {
  if (!switches) return;
  switches = (await transport.call({ method: "agents.set_access_switches", params: change })).data;
  // The levels this machine gives changed.
  await policy.show(workspace.project?.id ?? null);
}

async function setEnv(change: Partial<PersonEnvSwitches>): Promise<void> {
  if (!env) return;
  env = (await transport.call({ method: "agents.set_person_env", params: { ...env, ...change } })).data;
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

{#snippet link(id: PaneId, title: string)}
  <button type="button" class="row link" onclick={() => page(id)} data-testid="access-open-{id}"
    ><span class="text"><strong>{title}</strong></span><Icon
      name="chevron-right"
      small
    /></button
  >
{/snippet}

{#snippet sandboxSwitch()}
  {#if computer.switch !== null}
    <section>
      <div class="box">
        <label class="row">
          <span class="text"
            ><strong>Sandbox</strong><span class="line" id="access-sandbox-line">{sandboxLine(computer)}</span></span
          >
          <input
            type="checkbox"
            role="switch"
            checked={computer.switch}
            disabled={busy}
            aria-describedby="access-sandbox-line"
            data-testid="access-sandbox-switch"
            onchange={(event) => {
              const input = event.currentTarget;
              void run(() => computer.setSandbox(input.checked)).then(() => (input.checked = computer.switch ?? false));
            }}
          />
        </label>
      </div>
    </section>
  {/if}
{/snippet}

<div class="access" data-testid="access-pane">
  {#if !workspace.project}
    <p class="line">Open a project to set what its agents may do without asking.</p>
    {@render sandboxSwitch()}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  {:else}
    <section>
      <div class="box">
        <AccessMenu
          heading="New tasks in {name} start with"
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
          onsandbox={computer.switch === false ? () => computer.setSandbox(true) : null}
          sandboxBelow={computer.switch !== null}
        />
      </div>
    </section>

    {@render sandboxSwitch()}

    {#if machine && switches}
      <section data-testid="access-machine">
        <h3>{machine.machine.name}</h3>
        <div class="box">
          {@render toggle(
            "Bypass on this machine",
            "Off: tasks here run at Auto at most. On: Full access and Bypass too, with nothing asking at Bypass.",
            () => switches?.machine_bypass ?? false,
            (on) => setSwitches({ machine_bypass: on }),
            "access-machine-bypass",
          )}
          {#if computer.known && !here.sandbox}
            {@render toggle(
              "Run without a sandbox",
              "This machine has no sandbox, so tasks below Auto do not run. On: they run as Auto.",
              () => switches?.machine_unsandboxed ?? false,
              (on) => setSwitches({ machine_unsandboxed: on }),
              "access-machine-unsandboxed",
            )}
          {/if}
        </div>
      </section>
    {/if}

    {#if computer.known && !here.sandbox}
      <section data-testid="access-no-sandbox">
        <h3>Without a sandbox</h3>
        <div class="box">
          {@render toggle(
            `Levels in ${name}`,
            [levelsSwitch(here, policy.unsandboxed), policy.unsandboxed ? null : levelsWait(policy.newTasks)]
              .filter(Boolean)
              .join(" "),
            () => policy.unsandboxed,
            (on) => policy.setLevelsWithoutSandbox(on),
            "access-levels-switch",
          )}
          {@render toggle(
            `Saved answers in ${name}`,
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

    <details>
      <summary><h3>Folders</h3></summary>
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
    </details>

    <details data-testid="access-leaves">
      <summary><h3>What leaves this computer</h3></summary>
      <div class="box">
        {#each [...leaves(here), ...extensionsLeave(exts)] as row (row.title)}
          <div class="row"><span class="text"><strong>{row.title}</strong><span class="line">{row.line}</span></span></div>
        {/each}
      </div>
    </details>

    <details>
      <summary><h3>Always asks, even with full access</h3></summary>
      <div class="box">
        {#each ALWAYS_ASKS as row (row.title)}
          <div class="row"><span class="text"><strong>{row.title}</strong><span class="line">{row.line}</span></span></div>
        {/each}
      </div>
      {#if checksOnly(here)}<p class="line after">{checksOnly(here)}</p>{/if}
    </details>

    {#if env}
      <details data-testid="access-env">
        <summary><h3>Your environment</h3></summary>
        <div class="box">
          {@render toggle(
            "Hide my environment from agents",
            "Without a sandbox, agents get your variables, such as GITHUB_TOKEN and SSH_AUTH_SOCK, but never your Claude login. On: only what they need to run.",
            () => env?.hide_env ?? false,
            (on) => setEnv({ hide_env: on }),
            "access-hide-env",
          )}
          {@render toggle(
            "Keys only through the proxy",
            "Without a sandbox, an agent gets each key you saved as its variable. On: keys reach agents only in a sandbox.",
            () => env?.keys_proxy_only ?? false,
            (on) => setEnv({ keys_proxy_only: on }),
            "access-keys-proxy",
          )}
        </div>
      </details>
    {/if}

    <!-- Shown once there is a saved answer: an empty section says nothing. -->
    {#if saved.length > 0 || removed}
    <section>
      <h3>Never asks about</h3>
      <div class="box" data-testid="access-saved">
        {#if saved.length > 0}<p class="line">Answers you saved with “Always allow”. Exact, unless marked as a prefix rule.</p>{/if}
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
        {/each}
        {#if removed}
          <UndoLine text={removed.text} busy={busy} onundo={() => void undo()} />
        {/if}
      </div>
      {#if saved.length > 0}<p class="line after">{onlyYou(here)}</p>{/if}
    </section>
    {/if}

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <section>
      <h3>More</h3>
      <div class="box">
        {@render link("network", "Sites")}
        {@render link("keys", "Keys")}
        {@render link("trust", "Project's own agent settings")}
        {@render link("rules", "All rules")}
        <button type="button" class="row link" onclick={log} data-testid="access-open-log"
          ><span class="text"><strong>Activity log</strong></span><Icon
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
  section,
  details[open] {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  /* What rarely changes is folded: one island row that opens (Settings B). */
  summary {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 44px;
    padding: 0 var(--sp-4);
    list-style: none;
    background: var(--s2);
    border-radius: var(--r-md);
    cursor: default;
  }
  /* Its own chevron stands at the row's right end, as on the other Settings rows. */
  summary::before {
    content: none;
  }
  summary::after {
    content: "";
    width: 7px;
    height: 7px;
    margin-right: var(--sp-1);
    border-right: 1.5px solid var(--text-3);
    border-bottom: 1.5px solid var(--text-3);
    transform: rotate(-45deg);
    transition: transform var(--dur-2) var(--ease-out);
  }
  details[open] summary::after {
    transform: rotate(45deg);
  }
  summary:hover {
    background: var(--sel-focus);
  }
  /* Doubled: the Settings window styles every h3 of its panes. */
  .access.access summary h3 {
    margin: 0;
    color: var(--text);
    font: var(--t-body);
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
    border-radius: 0;
    background: none;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .link:hover {
    background: var(--sel-focus);
  }
  .link strong {
    font-weight: 400;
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
    border-radius: var(--r-control);
    color: var(--text-2);
    font: var(--t-small);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
  @media (forced-colors: active) {
    summary {
      border: 1px solid CanvasText;
    }
    summary::after {
      border-color: CanvasText;
    }
  }
</style>
