<script lang="ts">
// The line above the task sheet's composer while the agent works: what it
// does now and for how long, the core's hint when it may be stuck, and Stop,
// which ends the step and leaves the task waiting for the person (without
// `onstop` the page has its Stop elsewhere, as the centre's header does).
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
}: {
  session: SessionInfo;
  messages: AgentMessage[];
  /** The agent is writing text now. */
  writing: boolean;
  root: string | null;
  disabled: boolean;
  onstop?: () => void;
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

// Each new step counts from zero.
$effect.pre(() => {
  void step;
  since = Date.now();
  now = since;
});
$effect(() => {
  if (!step) return;
  const timer = setInterval(() => {
    now = Date.now();
  }, 1000);
  return () => clearInterval(timer);
});
const time = $derived(now - since >= 1000 ? elapsed(now - since) : "");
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
{#if hint}<p class="stuck" data-testid="task-stuck">{hint} Stop it, or send it a hint.</p>{/if}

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
    margin: 0;
    padding-left: var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
    border-left: 2px solid var(--warn);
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
