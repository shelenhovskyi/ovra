<script lang="ts">
// "Things to check" on the Coordinator page (the classic Agents header's
// warning badge, `agents/Attention.svelte`): what the setup check found that
// would get in the way of a task, leading to Settings > Setup check, and the
// ANTHROPIC_API_KEY warning (ADR 0006) once, until the person says Got it.
// It also says when the project's own Claude settings are off or changed
// while the trust card above is folded away (`trust-state`), and opens it.
// When Claude is signed out for this project but another account on this
// computer could run it (an added one that is signed in, or a found
// `~/.claude-*` folder), the note offers that account in one press: people
// who sign in through `CLAUDE_CONFIG_DIR` otherwise only see "Sign in".
import { untrack } from "svelte";
import { nameFromFolder } from "../agents/setup/account-texts";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { trustWaiting } from "../agents/setup/trust-state.svelte";
import { openSettings } from "../settings/commands";
import { checkRows, problemLine } from "../settings/setup-check";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";

const { transport, workspace } = useOvra();
const accounts = claudeAccounts(transport);
const SEEN = "ovra.api-key-seen";

let problems = $state<string[]>([]);
let keyWarning = $state<string | null>(null);
let keySeen = $state(seen());
/** Another account that could run Claude here, offered instead of "Sign in to Claude". */
let other = $state<{ text: string; label: string; use: () => Promise<void> } | null>(null);
let busy = $state(false);
/** Bumped to check again after an account was put to use. */
let again = $state(0);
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

type Found = { problems: string[]; key: string | null; other: typeof other };

async function check(project: string | null): Promise<Found> {
  const { data } = await transport.call({ method: "setup.check", params: { project } });
  const rows = checkRows(data);
  const claude = rows.find((row) => row.id === "agent:claude");
  const claudeState = data.agents.find((a) => a.id === "claude")?.setup.state.state;
  const signedOut = claudeState === "signed_out" || claudeState === "signed_out_in_sandbox";
  const offer = signedOut ? await otherAccount(project) : null;
  return {
    // A missing sandbox goes first: this line is where it is said, never folded into "and 1 more".
    problems: rows
      .filter((row) => row.level === "problem" && !(offer && row.id === "agent:claude"))
      .sort((a, b) => Number(b.id === "sandbox") - Number(a.id === "sandbox"))
      .map(problemLine),
    key: claude?.level === "warning" && claude.fix?.includes("ANTHROPIC_API_KEY") ? claude.fix : null,
    other: offer,
  };
}

async function otherAccount(project: string | null): Promise<typeof other> {
  await accounts.load(project);
  const ready = accounts.signedIn;
  if (ready && project) {
    return {
      text: `Claude is signed out for this project, but signed in as ${ready.account.name}`,
      label: `Use ${ready.account.name}`,
      use: () => accounts.makeDefault(ready.account.id, project),
    };
  }
  const dir = accounts.overview?.found[0];
  if (!dir) return null;
  const name = nameFromFolder(dir);
  return {
    text: `Claude is signed out here. Another Claude account is in ${dir}`,
    label: `Use ${name}`,
    use: async () => {
      await accounts.save({ provider: "claude", id: "", name, config_dir: dir });
      const added = accounts.list.find((s) => s.account.config_dir === dir);
      if (added) await accounts.makeDefault(added.account.id, project);
    },
  };
}

async function useOther(): Promise<void> {
  if (!other || busy) return;
  busy = true;
  try {
    await other.use();
    again++;
  } catch {
    // Settings > Agents lists the accounts and says what went wrong.
    openSettings("agents");
  } finally {
    busy = false;
  }
}

/** The account the project's tasks start with: when the box's Use <name> changes it, the note checks again. */
const using = $derived(accounts.projectAccount);

$effect(() => {
  const project = workspace.project?.id ?? null;
  void again;
  void using;
  untrack(() => {
    const mine = ++run;
    check(project)
      // A check that timed out once, while the computer was busy, is asked again before it shows.
      .then((first) => (first.problems.some((t) => /could not be checked/.test(t)) ? check(project) : first))
      .then((found) => {
        if (mine !== run) return;
        problems = found.problems;
        keyWarning = found.key;
        other = found.other;
      })
      // A check that could not run says nothing here; Settings > Setup check says why.
      .catch(() => {
        if (mine !== run) return;
        problems = [];
        other = null;
      });
  });
});
</script>

<!-- What to check, in one quiet line: each part opens where it is fixed (owner, 2026-12-04, design-leads 5A). -->
{#if problems.length > 0 || (trustWaiting.waiting && !trustWaiting.shown)}
  <p class="note quiet" data-testid="coordinator-checks">
    <Icon name="warning" small />
    <span class="text parts">
      {#if problems.length > 0}<button type="button" class="btn quiet sm" data-testid="coordinator-setup" title="Check setup" onclick={() => openSettings("setup")}
          >{problems[0]}{problems.length > 1 ? `, and ${problems.length - 1} more` : ""}</button
        >{/if}{#if problems.length > 0 && trustWaiting.waiting && !trustWaiting.shown}<span class="sep" aria-hidden="true">·</span>{/if}{#if trustWaiting.waiting && !trustWaiting.shown}<button
          type="button"
          class="btn quiet sm"
          data-testid="coordinator-trust"
          title="Check and trust…"
          onclick={() => trustWaiting.open?.()}
          >{trustWaiting.changed ? "Project's Claude settings changed" : "Project's Claude settings off"}{trustWaiting.warnings > 0
            ? ` (${trustWaiting.warnings} ${trustWaiting.warnings === 1 ? "warning" : "warnings"})`
            : ""}</button
        >{/if}
    </span>
  </p>
{/if}
{#if other}
  <p class="note" data-testid="coordinator-account">
    <Icon name="warning" small />
    <span class="text">{other.text}.</span>
    <button type="button" class="btn sm" disabled={busy} onclick={() => void useOther()}>{other.label}</button>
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
  /* The checks' line: no plate, the quiet colour; its parts are the buttons. */
  .parts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
  }
  .note.quiet {
    padding: 0;
    color: var(--text-2);
    background: none;
  }
  .sep {
    margin-inline: var(--sp-1);
  }
</style>
