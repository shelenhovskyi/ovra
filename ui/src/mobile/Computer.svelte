<script lang="ts">
// The computer this phone is paired with: keep awake, how many agents work
// against the limit, notifications with quiet hours, Stop all tasks, and
// Forget this phone.
import { onMount } from "svelte";
import type { KeepAwakeMode } from "../lib/protocol";
import { waitingTasks } from "../needs/queue";
import Header from "./Header.svelte";
import { errorText, type Phone, utcOffset } from "./phone.svelte";
import { browserPushSupport, pushOn, turnPushOff, turnPushOn, unsubscribeHere } from "./push";
import { clock, minutes } from "./quiet";
import Screen from "./Screen.svelte";
import { groupTasks, phoneNeeds, phoneTasks } from "./tasks";

let { phone, name, onForgotten }: { phone: Phone; name: string; onForgotten: () => void } = $props();

const MODES: { mode: KeepAwakeMode; label: string }[] = [
  { mode: "off", label: "Off" },
  { mode: "while_agents_work", label: "While agents work" },
  { mode: "always", label: "Always, until Ovra quits" },
];

const support = browserPushSupport();
let notifying = $state(false);
let pushBusy = $state(false);
let pushError = $state<string | null>(null);
let confirming = $state(false);
let forgetError = $state<string | null>(null);

let stopping = $state(false);
let stopped = $state<string | null>(null);
const NIGHT = { from: 23 * 60, to: 8 * 60 };

/** Projects where agents work or wait now. */
const working = $derived(
  phone.projects.flatMap((project) => {
    const c = phone.capacity.get(project.id);
    return c && (c.working > 0 || c.queued > 0) ? [{ project, c }] : [];
  }),
);

const counts = $derived.by(() => {
  const groups = groupTasks(phoneTasks(phone));
  return [
    { label: "waiting", n: waitingTasks(phoneNeeds(phone)) },
    { label: "working", n: groups.working.length },
    { label: phone.projects.length === 1 ? "project" : "projects", n: phone.projects.length },
  ];
});

onMount(() => {
  pushOn().then(
    (on) => (notifying = on),
    () => {},
  );
});

async function togglePush(): Promise<void> {
  if (pushBusy) return;
  pushBusy = true;
  pushError = null;
  try {
    if (notifying) {
      await turnPushOff(phone);
      notifying = false;
    } else {
      pushError = await turnPushOn(phone);
      notifying = pushError === null;
    }
  } catch (err) {
    pushError = `Notifications could not be changed: ${errorText(err)}`;
  }
  pushBusy = false;
}

async function stopAll(): Promise<void> {
  stopping = true;
  const n = await phone.stopAll();
  stopping = false;
  stopped = n === null ? null : n === 1 ? "1 task stopped." : `${n} tasks stopped.`;
}

function toggleQuiet(): void {
  void phone.setQuiet(phone.quiet ? null : { ...NIGHT, offset: utcOffset() });
}

function changeQuiet(end: "from" | "to", event: Event): void {
  const input = event.currentTarget as HTMLInputElement;
  const at = minutes(input.value);
  if (!phone.quiet) return;
  const next = { ...phone.quiet, [end]: at ?? phone.quiet[end], offset: utcOffset() };
  // An empty field or a window of no length keeps the hours as they were.
  if (at === null || next.from === next.to) input.value = clock(phone.quiet[end]);
  else void phone.setQuiet(next);
}

async function forget(): Promise<void> {
  try {
    await phone.phoneCall({ method: "phone.forget" });
    void unsubscribeHere().catch(() => {});
    onForgotten();
  } catch (err) {
    forgetError = `The computer did not forget this phone: ${errorText(err)}`;
  }
}
</script>

{#snippet top()}
  <Header title="Computer" status={phone.status} />
{/snippet}

<Screen {top}>
<section class="card connected" aria-label="This computer">
  <p class="state" class:on={phone.status === "open"}>{phone.status === "open" ? "Connected" : "Not connected"}</p>
  <dl class="counts">
    {#each counts as { label, n } (label)}
      <div><dt>{label}</dt><dd>{n}</dd></div>
    {/each}
  </dl>
</section>

{#if phone.error}<p class="error" role="alert">{phone.error}</p>{/if}

<section aria-labelledby="awake">
  <h2 class="group-title" id="awake">Keep awake</h2>
  {#if phone.power}
    <div class="island" role="radiogroup" aria-labelledby="awake">
      {#each MODES as { mode, label } (mode)}
        <label class="choice">
          <span>{label}</span>
          <input type="radio" name="keep-awake" checked={phone.power.mode === mode} onchange={() => void phone.setMode(mode)} />
        </label>
      {/each}
    </div>
    <p class="fine note">
      {phone.power.problem ?? (phone.power.awake ? "The computer stays awake now." : "The computer may sleep now.")}
    </p>
  {/if}
</section>

{#if working.length > 0}
  <section aria-labelledby="agents">
    <h2 class="group-title" id="agents">Agents</h2>
    <ul class="island" data-testid="capacity">
      {#each working as { project, c } (project.id)}
        <li class="choice">
          <span>{project.name}</span>
          <span class="fine">{c.working} of {c.limit} working{c.queued > 0 ? `, ${c.queued} waiting` : ""}</span>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<section aria-labelledby="notifications">
  <h2 class="group-title" id="notifications">Notifications</h2>
  {#if support === "ready"}
    <ul class="island">
      <li>
        <label class="choice">
          <span>Tell me when a task needs me</span>
          <input type="checkbox" role="switch" checked={notifying} disabled={pushBusy} onchange={() => void togglePush()} />
        </label>
      </li>
    </ul>
    <p class="fine note">They say only that something waits, never what, and pass through your phone maker's push service.</p>
  {:else if support === "add_to_home_screen"}
    <p class="fine note">To get notifications, tap Share, then Add to Home Screen, and open Ovra from there. It pairs again with a new code from the computer.</p>
  {:else}
    <p class="fine note">This browser cannot show notifications.</p>
  {/if}
  {#if pushError}<p class="error" role="alert">{pushError}</p>{/if}
</section>

{#if notifying && phone.quiet !== undefined}
  <section aria-labelledby="quiet">
    <h2 class="group-title" id="quiet">Quiet hours</h2>
    <ul class="island">
      <li>
        <label class="choice">
          <span>No notifications at night</span>
          <input type="checkbox" role="switch" checked={phone.quiet !== null} onchange={toggleQuiet} />
        </label>
      </li>
      {#if phone.quiet}
        <li class="choice">
          <label class="time">From <input type="time" value={clock(phone.quiet.from)} onchange={(e) => changeQuiet("from", e)} /></label>
          <label class="time">to <input type="time" value={clock(phone.quiet.to)} onchange={(e) => changeQuiet("to", e)} /></label>
        </li>
      {/if}
    </ul>
  </section>
{/if}

{#if working.length > 0}
  <button type="button" class="btn danger wide" disabled={stopping} data-testid="stop-all" onclick={() => void stopAll()}
    >Stop all tasks</button
  >
{/if}
{#if stopped}<p class="fine note" role="status">{stopped}</p>{/if}

<section aria-labelledby="this-phone">
  <h2 class="group-title" id="this-phone">This phone</h2>
  <p class="fine note">Paired as {name}.</p>
  {#if confirming}
    <p class="note">After this, the phone cannot reach Ovra until you pair it again.</p>
    <div class="actions">
      <button type="button" class="btn" onclick={() => (confirming = false)}>Cancel</button>
      <button type="button" class="btn danger" onclick={() => void forget()}>Forget</button>
    </div>
  {:else}
    <button type="button" class="btn danger wide" onclick={() => (confirming = true)}>Forget this phone</button>
  {/if}
  {#if forgetError}<p class="error" role="alert">{forgetError}</p>{/if}
</section>
</Screen>

<style>
  .state {
    margin: 0;
    font: 600 1.0625rem / 1.375rem var(--font);
    color: var(--text-2);
  }
  .state.on {
    color: var(--ok);
  }
  .counts {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: var(--sp-3);
    margin: 0;
  }
  .counts div {
    display: flex;
    flex-direction: column-reverse;
  }
  dd {
    margin: 0;
    font: 700 1.375rem / 1.75rem var(--font);
    font-variant-numeric: tabular-nums;
  }
  dt {
    font: var(--t-small);
    color: var(--text-2);
  }
  .choice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    min-height: 48px;
    padding: 0 var(--sp-4);
  }
  .choice input {
    width: 22px;
    height: 22px;
    accent-color: var(--accent);
    flex: none;
  }
  .time {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .choice .time input {
    width: auto;
    height: auto;
  }
  .note {
    margin: var(--sp-2) var(--sp-4) 0;
  }
  .error {
    color: var(--danger);
  }
  .wide {
    width: 100%;
    margin-top: var(--sp-3);
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-3);
    margin-top: var(--sp-3);
  }
</style>
