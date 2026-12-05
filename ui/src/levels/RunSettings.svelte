<script lang="ts">
// The new-task box's run settings (owner's pick A, 2026-12-04): one button by
// Start opens the plan's use, the model, the effort and, with several Claude
// accounts, the account, which is switched rarely and so sits one press deeper.
// The button says only what differs from the default: a sliders icon, or
// "Home · Opus · high"; near a plan limit an amber number when Plan limits is on.
import { agentPrefs } from "../agents/prefs.svelte";
import { accountStatus } from "../agents/setup/account-texts";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import type { Composer } from "../home/new-task.svelte";
import Popover from "../kit/Popover.svelte";
import type { AgentEffort, AgentModel } from "../lib/protocol";
import { settings as settingsPane } from "../settings/panes.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import PlanMeters from "./PlanMeters.svelte";
import { planUsageNow } from "./plan.svelte";
import { EFFORTS, MODELS } from "./rule";
import { planWord } from "./usage";
import { EFFORT_NAMES, MODEL_NAMES } from "./words";

let { composer }: { composer: Composer } = $props();

const { transport } = useOvra();
const accounts = claudeAccounts(transport);

let open = $state(false);
/** The account list, one press under its row. */
let picking = $state(false);

const account = $derived(composer.account ?? accounts.projectAccount);
const several = $derived(accounts.list.length > 1);
const words = $derived(
  [
    several && composer.account !== null && composer.account !== accounts.projectAccount
      ? accounts.name(composer.account)
      : null,
    composer.model ? MODEL_NAMES[composer.model] : null,
    composer.effort ? EFFORT_NAMES[composer.effort].toLowerCase() : null,
  ].filter((w) => w !== null),
);
const near = $derived(agentPrefs.planLimits && planUsageNow.windows ? planWord(planUsageNow.windows) : null);
const nearPercent = $derived(near?.match(/\d+%/)?.[0] ?? null);

const models: { id: AgentModel | null; name: string }[] = [
  { id: null, name: "Default" },
  ...MODELS.map((m) => ({ id: m, name: MODEL_NAMES[m] })),
];
const efforts: { id: AgentEffort | null; name: string }[] = [
  { id: null, name: "Default" },
  ...EFFORTS.map((e) => ({ id: e, name: EFFORT_NAMES[e] })),
];

/** Why an account cannot start a task now, or that it is the project's; null otherwise. */
function accountLine(id: string): string | null {
  const state = accounts.list.find((a) => a.account.id === id);
  if (!state || accountStatus(state).ok) return id === accounts.projectAccount ? "Default for this project" : null;
  return accounts.signedOut(id) ? "Signed out" : "Not ready";
}

function close(): void {
  open = false;
  picking = false;
}

function manage(): void {
  close();
  settingsPane.pane = "agents";
  settingsWindow.show();
}
</script>

<span class="anchor">
  <button
    type="button"
    class="chip"
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-label={words.length > 0 ? `Run settings: ${words.join(", ")}` : "Run settings"}
    title="Model, effort, account and plan use"
    data-testid="run-settings"
    onclick={() => (open ? close() : (open = true))}
    ><Icon name="sliders" small />{#if words.length > 0}<span>{words.join(" · ")}</span>{/if}{#if nearPercent}<span
        class="warn">{nearPercent}</span
      >{/if}</button
  >
  {#if open}
    <div class="up">
      <Popover label="Run settings" onclose={close}>
        <div class="panel">
          <PlanMeters />
          <div class="group" role="radiogroup" aria-label="Model">
            <span class="label">Model</span>
            {#each models as m (m.name)}
              <button
                type="button"
                role="radio"
                class="seg"
                aria-checked={composer.model === m.id}
                onclick={() => {
                  composer.model = m.id;
                  composer.modelTyped = false;
                }}>{m.name}</button
              >
            {/each}
          </div>
          <div class="group" role="radiogroup" aria-label="Effort">
            <span class="label">Effort</span>
            {#each efforts as e (e.name)}
              <button
                type="button"
                role="radio"
                class="seg"
                aria-checked={composer.effort === e.id}
                onclick={() => (composer.effort = e.id)}>{e.name}</button
              >
            {/each}
          </div>
          {#if several}
            <div class="accounts">
              <button
                type="button"
                class="item"
                aria-expanded={picking}
                onclick={() => (picking = !picking)}
                ><Icon name="person" small /><span class="grow">Account</span><span class="value"
                  >{accounts.name(account)}</span
                ><Icon name="chevron" small /></button
              >
              {#if picking}
                {#each accounts.list as state (state.account.id)}
                  {@const line = accountLine(state.account.id)}
                  <button
                    type="button"
                    class="item pick"
                    class:off={!accountStatus(state).ok}
                    role="menuitemradio"
                    aria-checked={account === state.account.id}
                    onclick={() => {
                      composer.account = state.account.id;
                      picking = false;
                    }}
                    ><span class="grow"
                      >{state.account.name}{#if line}<span class="line">{line}</span>{/if}</span
                    ><span class="tick">{#if account === state.account.id}<Icon name="check" small />{/if}</span></button
                  >
                {/each}
                <button type="button" class="item pick" onclick={manage}>Manage accounts…</button>
              {/if}
            </div>
          {/if}
        </div>
      </Popover>
    </div>
  {/if}
</span>

<style>
  .anchor {
    position: relative;
    flex: none;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    height: var(--ctl-sm);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: var(--t-caption);
    white-space: nowrap;
    background: var(--btn);
    border: 0;
    border-radius: var(--r-control);
  }
  .chip:hover {
    background: var(--btn-h);
  }
  .chip[aria-expanded="true"] {
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .warn {
    color: var(--warn);
  }
  .up {
    position: absolute;
    right: 0;
    bottom: calc(100% + var(--sp-2));
    z-index: 2;
    width: min(calc(var(--sp-16) * 5), 86vw);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
    padding: var(--sp-1);
  }
  .group {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1);
  }
  .label {
    width: 100%;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .seg {
    padding: var(--sp-1) var(--sp-3);
    color: var(--text);
    font: var(--t-small);
    background: var(--btn);
    border: 0;
    border-radius: var(--r-control);
  }
  .seg:hover {
    background: var(--btn-h);
  }
  .seg[aria-checked="true"] {
    color: var(--accent-ink);
    background: var(--accent);
  }
  .accounts {
    display: flex;
    flex-direction: column;
    padding-top: var(--sp-2);
    border-top: 1px solid var(--separator);
  }
  .item {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl);
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
  }
  .item:hover {
    background: var(--sel-focus);
  }
  .item.pick {
    padding-left: var(--sp-8);
  }
  .item.off {
    color: var(--text-2);
  }
  .value {
    color: var(--text-2);
  }
  .line {
    display: block;
    color: var(--text-2);
    font: var(--t-caption);
  }
  .tick {
    display: grid;
    flex: none;
    width: var(--icon-sm);
    color: var(--accent);
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  @media (forced-colors: active) {
    .chip,
    .seg {
      border: 1px solid ButtonText;
    }
    .seg[aria-checked="true"] {
      color: HighlightText;
      background: Highlight;
    }
  }
</style>
