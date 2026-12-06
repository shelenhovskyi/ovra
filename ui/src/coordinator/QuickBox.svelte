<script lang="ts">
// `Mod+N` anywhere (track P): over a task, a small "Tell the Coordinator"
// box opens; the person stays where they are, the Coordinator answers or
// starts a task, and its answer lands in the Coordinator conversation
// ("1 new reply" on the row).
// On the Coordinator page `Mod+N` puts the focus in the page's own box.
// Mounted once by the window, it also keeps the conversation loaded for the
// row and the project's Claude accounts, and takes what a task hands over
// (a report to turn into a task).
import { untrack } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { type HandOff, handOffs } from "../home/hand-off.svelte";
import { registerCommand } from "../keys/commands";
import Popover from "../kit/Popover.svelte";
import { useOvra } from "../shell/context";
import Box from "./Box.svelte";
import { coordinatorBox } from "./dock.svelte";
import { memoryPage } from "./memory/notes.svelte";
import { quickBox } from "./quick.svelte";
import { setupPage } from "./setup/team.svelte";
import { coordinatorThread } from "./thread.svelte";

const { transport, workspace } = useOvra();
const threads = coordinatorThread(transport);
const box = coordinatorBox(transport);
const sessions = agentSessions(transport);
const accounts = claudeAccounts(transport);
const project = $derived(workspace.project);

/** What the box sent last, until it closes. */
let sent = $state<string | null>(null);

$effect(() => {
  const id = project?.id ?? null;
  untrack(() => {
    box.project = id;
    if (id) {
      threads.watch(id);
      sessions.show(id).catch(() => {});
    }
    // Which account starts this project's tasks (its default) is the open project's, never the last one loaded.
    accounts.ensure(id).catch(() => {});
  });
});

// The row says "Draft kept" while the box holds text. The draft is the
// project's: another project opens with its own (or none), never this one's.
// Drafts are kept in the browser's storage, so a reload brings them back.
let draftOf: string | null = null;
$effect(() => {
  const id = project?.id ?? null;
  const text = box.composer.text;
  untrack(() => {
    if (id !== draftOf) {
      // The first project shown takes its kept draft too (after a reload), unless the box already holds text.
      if (draftOf !== null || !box.composer.text) box.composer.text = id ? (threads.drafts.get(id) ?? "") : "";
      draftOf = id;
    }
    if (id) threads.drafts.set(id, box.composer.text);
  });
});

/** Puts the focus in the Coordinator page's box. */
function focusDock(): void {
  const field = document.getElementById("coordinator-dock");
  field?.focus();
  if (field instanceof HTMLTextAreaElement) field.setSelectionRange(field.value.length, field.value.length);
}

function tell(): void {
  if (!project) return;
  if (workspace.selected === "coordinator") {
    quickBox.close();
    focusDock();
    return;
  }
  sent = null;
  quickBox.show();
}

$effect(() => registerCommand({ id: "agents.new_session", title: "Tell the Coordinator", keys: "Mod+N", run: tell }));
$effect(() =>
  registerCommand({
    id: "coordinator.setup",
    title: "Set up the Coordinator",
    category: "Coordinator",
    keywords: ["pace", "agents", "templates", "decides"],
    run: () => {
      if (!project) return;
      workspace.openCoordinator();
      setupPage.open = true;
    },
  }),
);
$effect(() =>
  registerCommand({
    id: "coordinator.memory",
    title: "Plan and memory",
    category: "Coordinator",
    keywords: ["plan", "goal", "stops", "memory", "notes", "forget", "remembers"],
    run: () => {
      if (!project) return;
      setupPage.open = false;
      workspace.openCoordinator();
      memoryPage.show("plan");
    },
  }),
);

// A task hands over a text: the Coordinator page shows it in its box, or,
// to start again in place of a task, it starts at once.
$effect(() => {
  const what = handOffs.waiting;
  if (!what) return;
  untrack(() => {
    handOffs.waiting = null;
    void take(what);
  });
});

async function take(what: HandOff): Promise<void> {
  box.composer.take(what);
  if (what.replaces) {
    const id = await box.composer.start({ task: true });
    if (id) {
      workspace.openTask(id);
      await sessions.close(what.replaces).catch(() => {});
      return;
    }
  }
  workspace.openCoordinator();
  queueMicrotask(focusDock);
}

function close(): void {
  quickBox.close();
  sent = null;
}
</script>

{#if quickBox.open && project}
  <div class="quick">
    <Popover label="Tell the Coordinator" onclose={close}>
      <div class="inner">
        <div class="head">
          <h2>Tell the Coordinator</h2>
          <p>It answers quick questions itself and starts a task for real work. You stay where you are; its answer waits in the Coordinator.</p>
        </div>
        <Box
          {project}
          id="coordinator-quick"
          onstarted={(session, title) =>
            (sent = session ? `Started "${title}". Its answer waits in the Coordinator.` : "Sent. The answer waits in the Coordinator.")}
          onran={() => (sent = "Running. Its output waits in the Coordinator.")}
          onescape={close}
        />
        <p class="note" role="status">
          {sent ? `${sent} Esc closes this box.` : "Enter sends. Esc closes this box and keeps the draft."}
        </p>
      </div>
    </Popover>
  </div>
{/if}

<style>
  .quick {
    position: fixed;
    top: calc(var(--sp-16) + var(--sp-4));
    left: 50%;
    z-index: 20;
    width: min(calc(var(--sp-16) * 9), calc(100vw - var(--sp-8)));
    transform: translateX(-50%);
  }
  .inner {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    padding: var(--sp-2);
  }
  h2 {
    margin: 0;
    font: var(--t-headline);
  }
  .head p,
  .note {
    margin: var(--sp-1) 0 0;
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
