<script lang="ts">
// A Claude task's model and effort as one quiet word in its reply box, where
// such a choice is looked for (docs/specs/model-effort.md, variant A, owner's
// pick 2026-12-02; moved from the header 2026-12-03): "Sonnet · medium", or
// "Models per part" while the Coordinator picks for each part. Pressing it opens why, and
// the choices for the whole task, above the box, under the plan's use (as in
// the new-task box's run settings). Beside it, when turned on
// in Settings: how full the context is, and a word near the plan's limit.

import { agentSessions } from "../agents/sessions.svelte";
import { DEFAULT_ACCOUNT } from "../agents/setup/claude-accounts.svelte";
import { announce } from "../kit/announce.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import { scrollEnd } from "../kit/scroll-end";
import type { Level, SessionInfo } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import ContextRing from "./ContextRing.svelte";
import LevelMenu from "./LevelMenu.svelte";
import PlanMeters from "./PlanMeters.svelte";
import PlanWord from "./PlanWord.svelte";
import { levelOf, levelWord, runWords, taskWord } from "./words";

let {
  session,
  up = false,
  running,
}: {
  session: SessionInfo;
  /** The choices open above it, as from a reply box. */
  up?: boolean;
  /** The model the agent said it started with ("claude-opus-5-5"), named as it runs. */
  running?: string;
} = $props();

const { transport } = useOvra();
const sessions = agentSessions(transport);

let open = $state(false);
let error = $state<string | null>(null);

const parts = $derived(
  sessions.workers(session.id).flatMap((id) => {
    const part = sessions.byId.get(id);
    return part ? [part] : [];
  }),
);
const shown = $derived(taskWord(session, parts));
/** The words under the reply box, as Claude's own box says them: "Opus 5.5 High" (owner, 2026-12-08). */
const words = $derived(shown.auto ? { model: shown.word, effort: null } : runWords(levelOf(session), running));

async function choose(level: Level): Promise<void> {
  try {
    await transport.call({ method: "agents.set_level", params: { session: session.id, level } });
    error = null;
    announce(`${session.title} now uses ${levelWord(level)}.`);
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err);
  }
}
</script>

{#if session.agent === "claude"}
  <PlanWord {session} />
  <ContextRing {session} {up} />
  <span class="level">
    <button
      type="button"
      class="btn quiet sm msg-word word"
      aria-haspopup="dialog"
      aria-expanded={open}
      title="Model and effort: why, and change"
      data-testid="task-level"
      onclick={() => (open = !open)}
      >{words.model}{#if words.effort}<span class="dim">{words.effort}</span>{/if}</button
    >
    {#if open}
      <div class="place" class:up {@attach inside} {@attach scrollEnd}>
        <Popover label="Model and effort" onclose={() => (open = false)}>
          <div class="meters"><PlanMeters account={session.account ?? DEFAULT_ACCOUNT} session={session.id} /></div>
          <LevelMenu
            {session}
            {parts}
            auto={shown.auto}
            onchoose={(level) => void choose(level)}
          />
          {#if error}<p class="error" role="alert">{error}</p>{/if}
        </Popover>
      </div>
    {/if}
  </span>
{/if}

<style>
  .level {
    position: relative;
    display: inline-flex;
    min-width: 0;
  }
  .word {
    min-width: 0;
    white-space: nowrap;
  }
  .place {
    position: absolute;
    top: 100%;
    left: 0;
    z-index: 3;
    width: min(360px, 80vw);
    max-height: 70vh;
    overflow-y: auto;
    margin-top: var(--sp-1);
  }
  .place.up {
    top: auto;
    bottom: 100%;
    right: 0;
    left: auto;
    margin: 0 0 var(--sp-1);
  }
  .meters {
    padding: var(--sp-1) var(--sp-1) var(--sp-3);
    margin-bottom: var(--sp-2);
    border-bottom: 1px solid var(--separator);
  }
  .error {
    margin: var(--sp-2) 0 0;
    color: var(--danger);
    font: var(--t-small);
  }
</style>
