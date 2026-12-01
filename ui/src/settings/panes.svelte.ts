import type { IconName } from "../shell/icons";
import type { SettingsGroup } from "../shell/workspace.svelte";

// The panes of the Settings window (docs/design/components.md, "Settings").
// The old UI lists them in three groups: General, This project and Advanced
// (owner's UI/UX direction, 2026-11-29), with Trust, Rules, Network and Keys
// under the project's one Safety page. The board's UI (docs/specs/
// redesign-board.md) lists five group pages instead, General, Access,
// Agents, Extras and Devices, and every other pane sits under one of them.
// Settings reopens on the pane it showed last; at first Agents, the one
// people need most.

export type PaneId =
  | SettingsGroup
  | "copies"
  | "safety"
  | "trust"
  | "rules"
  | "folders"
  | "network"
  | "keys"
  | "servers"
  | "schedules"
  | "editor"
  | "claude"
  | "setup"
  | "keyboard"
  | "notifications"
  | "phone"
  | "machines"
  | "accessibility"
  | "about";

export type Pane = {
  id: PaneId;
  /** A noun: the pane's title and its name in the list. */
  title: string;
  /** One line on what the pane does. */
  line: string;
  group: "general" | "project" | "advanced";
  /** A page under another: not in the list, reached from it and from search. */
  parent?: PaneId;
  /** Its icon in the list, in one quiet colour for every pane. */
  icon: IconName;
  /** Other words the palette matches. */
  keywords: string[];
  /** Shown only while scheduled tasks are on (Settings > Agents). */
  optional?: boolean;
  /** Only in one of the two UIs; in both when not set. */
  only?: "old" | "board";
  /** In the board's UI: the group page it sits under (a group page itself has none). */
  under?: SettingsGroup;
};

export const PANES: Pane[] = [
  // The board's five group pages.
  {
    id: "general",
    only: "board",
    title: "General",
    icon: "settings",
    line: "How Ovra looks and tells you things, and this project's servers and copies.",
    group: "general",
    keywords: ["look", "theme", "notifications", "alerts", "sound", "keep awake", "sleep", "power"],
  },
  {
    id: "access",
    only: "board",
    title: "Access",
    icon: "shield-check",
    line: "What agents may do in this project without asking you.",
    group: "project",
    keywords: ["safety", "permissions", "approvals", "ask", "sandbox", "levels", "full access"],
  },
  {
    id: "agents",
    only: "board",
    title: "Agents",
    icon: "agent",
    line: "Who does your tasks, and how many at once.",
    group: "general",
    keywords: [
      "claude",
      "gemini",
      "codex",
      "account",
      "billing",
      "path",
      "sign in",
      "agents at once",
      "limit",
      "skills",
    ],
  },
  {
    id: "extras",
    only: "board",
    title: "Extras",
    icon: "sparkles",
    line: "Everything here is off until you want it. Each one adds one thing where you use it.",
    group: "general",
    keywords: [
      "attempts",
      "second opinion",
      "schedules",
      "templates",
      "model",
      "plan first",
      "research",
      "usage",
      "resources",
      "passport",
      "repositories",
      "terminal",
    ],
  },
  {
    id: "devices",
    only: "board",
    title: "Devices",
    icon: "phone",
    line: "Your phone, and other computers that run agents.",
    group: "general",
    keywords: ["phone", "mobile", "pair", "remote machines", "ssh"],
  },
  {
    id: "claude",
    only: "old",
    title: "Agents",
    icon: "sparkles",
    line: "Who does your tasks, and how many at once.",
    group: "general",
    keywords: [
      "account",
      "billing",
      "path",
      "sign in",
      "agents at once",
      "parallel",
      "limit",
      "templates",
      "model",
      "passport",
      "version",
      "rule files",
    ],
  },
  {
    id: "notifications",
    only: "old",
    title: "Notifications",
    icon: "bell",
    line: "How Ovra tells you a task needs you.",
    group: "general",
    keywords: ["alerts", "toasts", "sound"],
  },
  {
    id: "editor",
    under: "general",
    title: "Editor",
    icon: "text",
    line: "How text looks and when files save while you edit.",
    group: "general",
    keywords: ["font", "text size", "indent", "tab size", "wrap", "autosave", "auto save"],
  },
  {
    id: "safety",
    only: "old",
    title: "Safety",
    icon: "shield",
    line: "How freely Claude works here, and what it may reach.",
    group: "project",
    keywords: ["permissions", "approvals", "ask", "sandbox", "levels", "quiet mode"],
  },
  {
    id: "trust",
    under: "access",
    title: "Trust",
    icon: "shield",
    line: "Whether Claude loads this project's own settings: its hooks, rules, commands and skills.",
    group: "project",
    parent: "safety",
    keywords: ["hooks", "project settings"],
  },
  {
    id: "rules",
    under: "access",
    title: "Rules",
    icon: "rules",
    line: "Exceptions to the Safety level, checked before it.",
    group: "project",
    parent: "safety",
    keywords: ["policies", "permissions"],
  },
  {
    id: "folders",
    under: "access",
    title: "Folders",
    icon: "files",
    line: "Folders outside the project agents may read, or write, without asking.",
    group: "project",
    parent: "safety",
    keywords: ["outside", "read only", "read and write", "other folders", "docs"],
  },
  {
    id: "network",
    under: "access",
    title: "Network",
    icon: "globe",
    line: "Hosts sandboxed agents may reach; everything else is refused.",
    group: "project",
    parent: "safety",
    keywords: ["proxy", "hosts", "allowlist"],
  },
  {
    id: "keys",
    under: "access",
    title: "Keys",
    icon: "key",
    line: "Tokens agents use without seeing them. Ovra asks you before an agent uses one.",
    group: "project",
    parent: "safety",
    keywords: ["secrets", "token", "api key", "github", "credentials"],
  },
  {
    id: "servers",
    under: "general",
    title: "Servers",
    icon: "server",
    line: "Commands that start your app, so you and agents can open it.",
    group: "project",
    keywords: ["dev servers", "ports"],
  },
  {
    id: "copies",
    only: "board",
    under: "general",
    title: "Copies",
    icon: "files",
    line: "Each task works in its own copy of the project: what a new copy runs first, and copies left behind.",
    group: "project",
    keywords: ["leftover", "worktree", "setup", "disk", "clean up"],
  },
  {
    id: "schedules",
    under: "extras",
    title: "Schedules",
    icon: "clock",
    line: "Tasks that start by themselves at times you set.",
    group: "project",
    keywords: ["scheduled tasks", "cron", "nightly", "timer", "recurring"],
    optional: true,
  },
  {
    id: "setup",
    under: "agents",
    title: "Setup check",
    icon: "checked",
    line: "What Ovra needs on this computer, and how to fix it.",
    group: "advanced",
    keywords: ["check setup", "doctor", "troubleshoot", "install", "git", "gh", "github", "sandbox", "bubblewrap"],
  },
  {
    id: "keyboard",
    under: "general",
    title: "Keyboard",
    icon: "keyboard",
    line: "Every shortcut, by where it works.",
    group: "advanced",
    keywords: ["shortcuts", "keybindings", "hotkeys"],
  },
  {
    id: "phone",
    under: "devices",
    title: "Phone",
    icon: "phone",
    line: "Answer Claude from your phone on the same Wi-Fi.",
    group: "advanced",
    keywords: ["mobile", "remote", "pair", "qr", "companion"],
  },
  {
    id: "machines",
    under: "devices",
    title: "Remote machines",
    icon: "monitor",
    line: "Run tasks on another Linux computer over SSH.",
    group: "advanced",
    keywords: ["ssh", "server", "remote", "connect to remote machine", "host key", "fingerprint"],
  },
  {
    id: "accessibility",
    under: "general",
    title: "Accessibility",
    icon: "person",
    line: "Motion, contrast and colours follow your system's settings.",
    group: "advanced",
    keywords: ["screen reader", "a11y"],
  },
  {
    id: "about",
    under: "general",
    title: "About",
    icon: "info",
    line: "Which Ovra this is.",
    group: "advanced",
    keywords: ["version", "licenses"],
  },
];

/** The pane Settings shows, and whether Agents' extra features are unfolded; kept while the window is closed. */
export const settings = $state<{ pane: PaneId; extra: boolean }>({ pane: "claude", extra: false });

/**
 * The panes there are: the project's only with a project open, Schedules
 * only while they are on. With `board`, the board's: each pane's parent is
 * the group page it sits under.
 */
export function panesFor(project: boolean, schedules = false, board = false): Pane[] {
  return PANES.filter(
    (pane) =>
      (project || pane.group !== "project") && (!pane.optional || schedules) && pane.only !== (board ? "old" : "board"),
  ).map((pane) => (board ? { ...pane, parent: pane.under } : pane));
}

/** The board's group page that shows `id`'s settings, for a pane the board has none of. */
export const BOARD_HOME: Partial<Record<PaneId, SettingsGroup>> = {
  claude: "agents",
  safety: "access",
  notifications: "general",
};

/** The panes whose title, line or keywords hold every word of `query`, titles that start with it first. */
export function findPanes(panes: Pane[], query: string): Pane[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return panes;
  const text = (pane: Pane) => [pane.title, pane.line, ...pane.keywords].join(" ").toLowerCase();
  const found = panes.filter((pane) => words.every((word) => text(pane).includes(word)));
  const first = words.join(" ");
  return [
    ...found.filter((pane) => pane.title.toLowerCase().startsWith(first)),
    ...found.filter((pane) => !pane.title.toLowerCase().startsWith(first)),
  ];
}
