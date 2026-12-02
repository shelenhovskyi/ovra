<script lang="ts">
// "Things to check" on the Coordinator page (the classic Agents header's
// warning badge, `agents/Attention.svelte`): what the setup check found that
// would get in the way of a task, leading to Settings > Setup check, and the
// ANTHROPIC_API_KEY warning (ADR 0006) once, until the person says Got it.
// It also says when the project's own Claude settings are off or changed
// while the trust card above is folded away (`trust-state`), and opens it.
import { untrack } from "svelte";
import { trustWaiting } from "../agents/setup/trust-state.svelte";
import { openSettings } from "../settings/commands";
import { checkRows, problemLine } from "../settings/setup-check";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";

const { transport, workspace } = useOvra();
const SEEN = "ovra.api-key-seen";

let problems = $state<string[]>([]);
let keyWarning = $state<string | null>(null);
let keySeen = $state(seen());
/** The latest check: a reply for an earlier project is stale. */
let run = 0;

function seen(): boolean {
  try {
    return localStorage.getItem(SEEN) === "1";
  } catch {
    return false;
  }
}

function gotIt(): void {
  keySeen = true;
  try {
    localStorage.setItem(SEEN, "1");
  } catch {
    // Blocked storage: the note comes back next time.
  }
}

async function check(project: string | null): Promise<{ problems: string[]; key: string | null }> {
  const { data } = await transport.call({ method: "setup.check", params: { project } });
  const rows = checkRows(data);
  const claude = rows.find((row) => row.id === "agent:claude");
  return {
    // A missing sandbox goes first: this line is where it is said, never folded into "and 1 more".
    problems: rows
      .filter((row) => row.level === "problem")
      .sort((a, b) => Number(b.id === "sandbox") - Number(a.id === "sandbox"))
      .map(problemLine),
    key: claude?.level === "warning" && claude.fix?.includes("ANTHROPIC_API_KEY") ? claude.fix : null,
  };
}

$effect(() => {
  const project = workspace.project?.id ?? null;
  untrack(() => {
    const mine = ++run;
    check(project)
      // A check that timed out once, while the computer was busy, is asked again before it shows.
      .then((first) => (first.problems.some((t) => /could not be checked/.test(t)) ? check(project) : first))
      .then((found) => {
        if (mine !== run) return;
        problems = found.problems;
        keyWarning = found.key;
      })
      // A check that could not run says nothing here; Settings > Setup check says why.
      .catch(() => {
        if (mine === run) problems = [];
      });
  });
});
</script>

{#if problems.length > 0}
  <p class="note" data-testid="coordinator-setup">
    <Icon name="warning" small />
    <span class="text"
      >{problems[0]}{problems.length > 1
        ? `, and ${problems.length - 1} more`
        : ""}.</span
    >
    <button type="button" class="btn sm" onclick={() => openSettings("setup")}>Check setup</button>
  </p>
{/if}
{#if trustWaiting.waiting && !trustWaiting.shown}
  <p class="note" data-testid="coordinator-trust">
    <Icon name="shield-alert" small />
    <span class="text"
      >{trustWaiting.changed
        ? "This project's own Claude settings changed, so they stay off until you check them"
        : "This project's own Claude settings are off until you trust them"}{trustWaiting.warnings > 0
        ? ` (${trustWaiting.warnings} ${trustWaiting.warnings === 1 ? "warning" : "warnings"})`
        : ""}.</span
    >
    <button type="button" class="btn sm" onclick={() => trustWaiting.open?.()}>Check and trust…</button>
  </p>
{/if}
{#if keyWarning && !keySeen}
  <p class="note" data-testid="coordinator-api-key">
    <Icon name="warning" small />
    <span class="text">{keyWarning}</span>
    <button type="button" class="btn sm" onclick={gotIt}>Got it</button>
  </p>
{/if}

<style>
  .note {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    margin: 0 0 var(--sp-3);
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    background: var(--s2);
    border-radius: var(--r-md);
  }
  .note > :global(.icon) {
    flex: none;
    color: var(--warn);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .note .btn {
    flex: none;
  }
</style>
