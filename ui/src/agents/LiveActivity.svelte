<script lang="ts">
// The end of a working session's transcript: the text the agent is writing as it
// streams in, and one line with what it does now and for how long, so a long
// turn never looks frozen. Not a live region: the transcript's own region
// speaks the agent's finished text.
import { rise } from "../kit/motion";
import Pulse from "../kit/Pulse.svelte";
import type { AgentMessage, AgentStatus, Stuck } from "../lib/protocol";
import AgentText from "./AgentText.svelte";
import { liveStep } from "./steps";
import { stuckLine } from "./stuck";

/**
 * `agent`: the provider's display name. `root`: the session's folder; files in it show relative to it.
 * `stuck`: the core's hint that the turn may be stuck, one quiet line under what it does.
 * `line`: false leaves out that line and the hint, for the task sheet that shows them above its composer.
 */
let {
  agent = "Agent",
  status,
  messages,
  partial = "",
  root = null,
  stuck = null,
  onlink,
  line = true,
}: {
  agent?: string;
  status: AgentStatus;
  messages: AgentMessage[];
  partial?: string;
  root?: string | null;
  stuck?: Stuck | null;
  onlink?: (href: string) => void;
  line?: boolean;
} = $props();

const hint = $derived(status.state === "working" ? stuckLine(stuck) : null);

const step = $derived(line ? liveStep(status, messages, partial !== "", root) : null);
</script>

{#if partial && status.state === "working"}
  <li class="assistant_text streaming" data-testid="streaming-text" in:rise={{ y: 4 }}>
    <span class="who visually-hidden">{agent}</span>
    <AgentText text={partial} streaming {onlink} />
  </li>
{/if}
{#if step}
  <li class="live" data-testid="live-activity" in:rise={{ y: 0 }}><Pulse word={step} /></li>
{/if}
{#if hint && line}
  <!-- A hint, not an alarm: Stop and the reply box are where they always are. -->
  <li class="stuck" data-testid="stuck-hint">{hint}{hint.endsWith(".") ? "" : "."} Stop it, or send it a hint.</li>
{/if}

<style>
  /* The same room above it as the finished answer gets for Copy and Reply (Transcript), so the text keeps its place when the turn ends. */
  .streaming {
    padding-top: calc(var(--ctl-sm) - var(--sp-2));
  }
  .who {
    display: block;
    font-size: var(--fs-ui);
    color: var(--text-2);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
    -webkit-user-select: none;
    user-select: none;
  }
  /* What runs now is the line to watch: full ink, its time stays quiet (owner, 2026-12-08). */
  .live :global(.what) {
    color: var(--text);
  }
  .stuck {
    font-size: var(--fs-ui);
    color: var(--text-2);
    border-left: 2px solid var(--warn);
    padding-left: var(--sp-2);
  }
</style>
