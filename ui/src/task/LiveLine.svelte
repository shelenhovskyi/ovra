<script lang="ts">
// The line above the task sheet's composer while the agent works: what it
// does now and for how long, the core's hint when it may be stuck, and Stop,
// which ends the step and leaves the task waiting for the person (without
// `onstop` the page has its Stop elsewhere, as the centre's header does).
// The stuck hint is one line with its own Stop and Send a hint, which puts
// the focus in the box that messages the agent (owner 2026-12-06).
import { nowLine, thinkingFirst } from "../agents/steps";
import { stuckLine } from "../agents/stuck";
import { elapsed } from "../kit/time";
import type { AgentMessage, SessionInfo } from "../lib/protocol";
import Icon from "../shell/Icon.svelte";

let {
  session,
  messages,
  writing,
  root,
  disabled,
  onstop,
  onstuckstop,
  onhint,
}: {
  session: SessionInfo;
  messages: AgentMessage[];
  /** The agent is writing text now. */
  writing: boolean;
  root: string | null;
  disabled: boolean;
  onstop?: () => void;
  /** Stop beside the stuck hint, where the live line has no Stop of its own. */
  onstuckstop?: () => void;
  /** Send a hint: to the box that messages the agent. */
  onhint?: () => void;
} = $props();

// A turn that has shown nothing yet says "Thinking" in the conversation (Conversation), not twice.
const step = $derived(
  thinkingFirst(session.status, session.activity, messages, writing)
    ? null
    : nowLine(session.status, session.activity, messages, writing, root),
);
const hint = $derived(session.status.state === "working" ? stuckLine(session.stuck ?? null) : null);
let since = $state(Date.now());
let now = $state(Date.now());
/**
 * The step began while this page was open, so its time is known. The step
 * found on opening began earlier: counting it from the opening would say
 * "32s" of a step ten minutes old.
 */
let counted = $state(false);
let first = true;

// Each new step counts from zero.
$effect.pre(() => {
  void step;
  since = Date.now();
  now = since;
  counted = !first;
  first = false;
});
$effect(() => {
  if (!step) return;
  const timer = setInterval(() => {
    now = Date.now();
  }, 1000);
  return () => clearInterval(timer);
});
// The stuck hint says how long nothing came: no second time beside it.
const time = $derived(counted && !hint && now - since >= 1000 ? elapsed(now - since) : "");
const stoppable = $derived(session.status.state === "working" || session.status.state === "waiting_for_approval");
</script>

{#if step}
  <div class="live" data-testid="task-live">
    <span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>
    <span class="what" title={step}>{step}</span>
    {#if time}<span class="time">· {time}</span>{/if}
    {#if stoppable && onstop}
      <button type="button" class="btn sm stop" {disabled} title="Stops this step; you can reply" onclick={onstop}
        ><Icon name="stop" small />Stop</button
      >
    {/if}
  </div>
{/if}
{#if hint}
  <div class="stuck" data-testid="task-stuck">
    <span class="why">{hint}</span>
    {#if onstuckstop && !(stoppable && onstop)}
      <button type="button" class="btn quiet sm" {disabled} onclick={onstuckstop}><Icon name="stop" small />Stop</button>
    {/if}
    {#if onhint}<button type="button" class="btn quiet sm" onclick={onhint}>Send a hint</button>{/if}
  </div>
{/if}

<style>
  .live {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--ctl-sm);
    min-width: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .what {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .time {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .stop {
    margin-left: auto;
  }
  .stuck {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--btn-gap);
    padding-left: var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
    border-left: 2px solid var(--warn);
  }
  .stuck .why {
    margin-right: auto;
  }
  .dots {
    display: inline-flex;
    flex: none;
    gap: var(--sp-1);
  }
  .dots i {
    width: 5px;
    height: 5px;
    background: currentColor;
    border-radius: 50%;
    animation: pulse 1.2s var(--ease-in-out) infinite;
  }
  .dots i:nth-child(2) {
    animation-delay: 0.2s;
  }
  .dots i:nth-child(3) {
    animation-delay: 0.4s;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dots i {
      animation: none;
    }
  }
</style>
