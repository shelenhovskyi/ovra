<script lang="ts">
// What the agent left running in the background (a test run it started with
// run_in_background, a subagent): one line each above the composer, with how
// long it has run, its output's end one press away, and Stop. The agent goes
// on by itself once the work ends, so the task stays Working until then. A
// watch (its Monitor) only waits to wake it: an eye, not a clock, and the task
// does not count as working for it.
import { elapsed, span } from "../kit/time";
import type { BackgroundJob, SessionInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";

let { session }: { session: SessionInfo } = $props();

const { transport } = useOvra();
const jobs = $derived(session.background ?? []);
let now = $state(Date.now());
/** The job whose output is open, its text, and a stop on its way. */
let open = $state<string | null>(null);
let output = $state<string | null>(null);
let stopping = $state<string | null>(null);

$effect(() => {
  if (jobs.length === 0) return;
  const timer = setInterval(() => {
    now = Date.now();
  }, 1000);
  return () => clearInterval(timer);
});

// The open output follows the command while it runs.
$effect(() => {
  const id = open;
  if (!id) return;
  if (!jobs.some((j) => j.id === id)) {
    open = null;
    return;
  }
  let gone = false;
  const read = async () => {
    try {
      const reply = await transport.call({
        method: "agents.background_output",
        params: { session: session.id, job: id },
      });
      if (!gone) output = reply.data.output.trimEnd() || "Nothing yet.";
    } catch {
      if (!gone) output = "The output cannot be read.";
    }
  };
  void read();
  const timer = setInterval(() => void read(), 2000);
  return () => {
    gone = true;
    clearInterval(timer);
  };
});

/** Each command's last line of output, read every few seconds: what it is at without a press. */
let last = $state<Record<string, string>>({});
const read = $derived(
  jobs
    .filter((j) => j.kind !== "agent")
    .slice(0, 3)
    .map((j) => j.id),
);
$effect(() => {
  const ids = read;
  if (ids.length === 0) return;
  let gone = false;
  const poll = async () => {
    const lines: Record<string, string> = {};
    for (const id of ids) {
      try {
        const reply = await transport.call({
          method: "agents.background_output",
          params: { session: session.id, job: id },
        });
        const line = reply.data.output.trimEnd().split("\n").pop()?.trim();
        if (line) lines[id] = line;
      } catch {
        // It ended meanwhile: the list drops it.
      }
    }
    if (!gone) last = lines;
  };
  void poll();
  const timer = setInterval(() => void poll(), 5000);
  return () => {
    gone = true;
    clearInterval(timer);
  };
});

/** The row's hover: what the agent waits for, as its turning ring says it. */
function waits(job: BackgroundJob): string {
  const time = span(Math.max(0, now - job.started_ms));
  return job.kind === "watch"
    ? `Watching "${job.description}" · ${time}: it only wakes the agent`
    : `Waiting for "${job.description}" · ${time}`;
}

function toggle(job: BackgroundJob): void {
  output = null;
  open = open === job.id ? null : job.id;
}

async function stop(job: BackgroundJob): Promise<void> {
  stopping = job.id;
  try {
    await transport.call({ method: "agents.stop_background", params: { session: session.id, job: job.id } });
  } catch {
    // It ended meanwhile, or the session did: the list says what runs.
  } finally {
    stopping = null;
  }
}
</script>

{#each jobs as job (job.id)}
  <div class="job" data-testid="task-background" title={waits(job)}>
    <Icon name={job.kind === "watch" ? "eye" : "clock"} small />
    {#if job.kind !== "agent"}
      <button
        type="button"
        class="what"
        aria-expanded={open === job.id}
        title="Show its output"
        onclick={() => toggle(job)}>{job.description || (job.kind === "watch" ? "Watch" : "Background command")}</button
      >
    {:else}
      <span class="what">{job.description || "Background agent"}</span>
    {/if}
    <span class="time">· {elapsed(Math.max(0, now - job.started_ms))}</span>
    {#if last[job.id] && open !== job.id}<span class="last" data-testid="task-background-last">{last[job.id]}</span>{/if}
    <button
      type="button"
      class="btn sm stop"
      disabled={stopping === job.id}
      title="Stops this; the agent hears it stopped"
      onclick={() => void stop(job)}><Icon name="stop" small />Stop</button
    >
  </div>
  {#if open === job.id}
    <pre class="output" data-testid="task-background-output" aria-live="polite">{output ?? "Reading…"}</pre>
  {/if}
{/each}

<style>
  .job {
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
    padding: 0;
    overflow: hidden;
    font: inherit;
    color: inherit;
    text-align: start;
    text-overflow: ellipsis;
    white-space: nowrap;
    background: none;
    border: 0;
  }
  button.what:hover {
    color: var(--text);
    text-decoration: underline;
  }
  .time {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .last {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    font: var(--t-caption);
    font-family: var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .stop {
    flex: none;
    margin-left: auto;
  }
  .output {
    max-height: 160px;
    margin: 0;
    padding: var(--sp-2);
    overflow: auto;
    font: var(--t-caption);
    font-family: var(--mono);
    color: var(--text-2);
    white-space: pre-wrap;
    word-break: break-all;
    background: var(--s2);
    border-radius: var(--r-md);
  }
</style>
