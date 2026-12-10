<script lang="ts">
// Ovra outside its window, in the desktop app: keeps the menu-bar icon and
// the Dock badge on what waits and what runs, hands the app the person's
// shortcut, opens the folders and files Ovra was opened with
// (`./launch.ts`), opens what the person picks in the icon's menu or panel
// and sends the answers picked there (Allow or Deny, a question's option) and
// what the panel's box tells a Coordinator, and opens `ovra://` links
// (`./links.ts`). On the page only what a link needs the person for.
import { taskMark } from "../access/levels";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { runsAway } from "../approvals/runs-in";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import type { ProjectId } from "../lib/protocol";
import { liveNeeds } from "../needs/live.svelte";
import { intoProjectOf } from "../needs/project";
import type { Need } from "../needs/queue";
import { showNeed } from "../needs/walk.svelte";
import { useOvra } from "../shell/context";
import { openProjects } from "../shell/open-projects.svelte";
import { attentionOf, workingKey } from "./attention";
import LinkDialog from "./LinkDialog.svelte";
import { openFromOutside } from "./launch";
import { type LinkAsk, openLink } from "./links";
import { outsidePrefs } from "./prefs.svelte";

const { transport, workspace } = useOvra();
const needs = liveNeeds(transport);
const sessions = agentSessions(transport);
const approvals = approvalQueue(transport);
const browsers = sessionBrowsers(transport);
const boards = taskBoards(transport);
const projects = openProjects();

/** Whether the system draws dark, as the menu bar does. */
let dark = $state(true);
$effect(() => {
  if (typeof matchMedia !== "function") return;
  const query = matchMedia("(prefers-color-scheme: light)");
  const follow = () => (dark = !query.matches);
  follow();
  query.addEventListener("change", follow);
  return () => query.removeEventListener("change", follow);
});

/** The clock a working task's minutes are read against: a tick a minute while the icon is on. */
let now = $state(Date.now());
$effect(() => {
  if (!outsidePrefs.icon) return;
  now = Date.now();
  const tick = setInterval(() => (now = Date.now()), 60_000);
  return () => clearInterval(tick);
});

function projectName(id: ProjectId | undefined): string {
  if (projects.list.length < 2) return "";
  return projects.list.find((p) => p.id === id)?.name ?? "";
}

/** What the Needs you row says beside Allow (`NeedsButton.svelte`): the menu leaves such requests to the window. */
function warning(need: Need): string {
  if (need.kind !== "approval") return "";
  const info = sessions.byId.get(need.session);
  const mark = info ? taskMark(info) : null;
  if (mark) return mark;
  return need.what === "tool" ? runsAway(need.request, info?.mode, workspace.project) : "";
}

const attention = $derived(
  attentionOf(
    {
      needs: needs.list,
      sessions: [...sessions.byId.values()],
      hidden: sessions.closed,
      roles: sessions.roles,
      projectName,
      warning,
      now,
      projects: projects.list.map((p) => ({ id: p.id, name: p.name })),
      current: workspace.project?.id ?? "",
    },
    { icon: outsidePrefs.icon, badge: outsidePrefs.badge, dark },
  ),
);

/** What the app shows now, so an unchanged list is not sent again. */
let sent = "";
$effect(() => {
  const text = JSON.stringify(attention);
  if (!transport.setAttention || text === sent) return;
  sent = text;
  transport.setAttention(attention).catch(() => {
    // The icon keeps its last state; the window still counts in its title.
    sent = "";
  });
});

/** The keys the app took last: the earlier ones keep working when it refuses new ones. */
let applied: string | null = null;
$effect(() => {
  const keys = outsidePrefs.shortcut;
  transport.setGlobalShortcut?.(keys).then(
    () => {
      if (outsidePrefs.shortcut === keys) applied = keys;
    },
    (err: unknown) => {
      // The person chose again meanwhile: that answer counts, not this one.
      if (outsidePrefs.shortcut !== keys) return;
      // Back to the keys that work, so the next start does not try the refused ones again.
      outsidePrefs.shortcut = applied;
      outsidePrefs.shortcutError = err instanceof Error ? err.message : String(err);
    },
  );
});

$effect(() =>
  transport.onOpenNeed?.((key) => {
    const need = needs.list.find((n) => n.key === key);
    if (need) {
      void showNeed(transport, workspace, need);
      return;
    }
    const lead = [...sessions.byId.keys()].find((id) => workingKey(id) === key);
    if (lead)
      void intoProjectOf(transport, workspace, lead).then(() =>
        workspace.openSheet({ kind: "task", session: lead, tab: "conversation" }),
      );
  }),
);

// Folders and files Ovra was opened with from outside (`ovra ~/code/app`, the Dock).
$effect(() => transport.onOpenPaths?.((targets) => void openFromOutside(transport, workspace, targets)));

/** What the last `ovra://` link needs the person for; a new link takes its place. */
let linkAsk = $state<LinkAsk | null>(null);
$effect(() =>
  transport.onOpenLink?.((link) => {
    void openLink(transport, workspace, link).then((ask) => {
      // A clone form stays until the person closes it: a new link never takes its place.
      if (ask && linkAsk?.kind !== "clone") linkAsk = ask;
    });
  }),
);

// Allow or Deny from the icon's menu answers as the row's buttons in Needs
// you do, and only a task's one approval: the menu offers no more than that.
// A failed answer says nothing here on purpose: the row stays in the menu and
// in Needs you, where it can be answered again.
$effect(() =>
  transport.onAnswerNeed?.((key, allow) => {
    // Only what the menu offers now: a warning that came since the menu was drawn takes the offer back.
    if (!attention.tasks.some((t) => t.key === key && t.ask !== null)) return;
    const need = needs.list.find((n) => n.key === key);
    if (!need) return;
    if (need.what === "tool") void approvals.answer(need.request.id, allow ? "allow" : "deny");
    else if (need.what === "site") void browsers.answer(need.ask, allow).catch(() => {});
  }),
);

// One of a question's answers picked in the panel, sent as Needs you sends it;
// only an answer the panel was offered.
$effect(() =>
  transport.onReplyNeed?.((key, text) => {
    const offered = attention.tasks.find((t) => t.key === key)?.question?.options.includes(text);
    const need = needs.list.find((n) => n.key === key);
    if (!offered || need?.what !== "question" || need.task === null) return;
    void boards.answer(need.task, need.entry.id, text).catch(() => {});
  }),
);

// What the panel's box tells a project's Coordinator, as the Coordinator's own box does.
$effect(() =>
  transport.onTell?.((project, text) => {
    if (!text.trim() || !projects.list.some((p) => p.id === project)) return;
    void sessions.tellCoordinator(project, text).catch(() => {});
  }),
);
</script>

{#if linkAsk}
  {#key linkAsk}
    <LinkDialog {transport} {workspace} ask={linkAsk} onclose={() => (linkAsk = null)} />
  {/key}
{/if}
