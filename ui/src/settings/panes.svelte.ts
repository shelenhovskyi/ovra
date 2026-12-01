import type { IconName } from "../shell/icons";

// The panes of the Settings window (docs/design/components.md, "Settings")
// in three groups: General, This project and Advanced (owner's UI/UX
// direction, 2026-11-29). Trust, Rules, Network and Keys sit under the
// project's one Safety page. Settings reopens on the pane it showed last; at
// first Agents, the one people need most.

export type PaneId =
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
};

export const PANES: Pane[] = [
  {
    id: "claude",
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
    title: "Notifications",
    icon: "bell",
    line: "How Ovra tells you a task needs you.",
    group: "general",
    keywords: ["alerts", "toasts", "sound"],
  },
  {
    id: "editor",
    title: "Editor",
    icon: "text",
    line: "How text looks and when files save while you edit.",
    group: "general",
    keywords: ["font", "text size", "indent", "tab size", "wrap", "autosave", "auto save"],
  },
  {
    id: "safety",
    title: "Safety",
    icon: "shield",
    line: "How freely Claude works here, and what it may reach.",
    group: "project",
    keywords: ["permissions", "approvals", "ask", "sandbox", "levels", "quiet mode"],
  },
  {
    id: "trust",
    title: "Trust",
    icon: "shield",
    line: "Whether Claude loads this project's own settings: its hooks, rules, commands and skills.",
    group: "project",
    parent: "safety",
    keywords: ["hooks", "project settings"],
  },
  {
    id: "rules",
    title: "Rules",
    icon: "rules",
    line: "Exceptions to the Safety level, checked before it.",
    group: "project",
    parent: "safety",
    keywords: ["policies", "permissions"],
  },
  {
    id: "folders",
    title: "Folders",
    icon: "files",
    line: "Folders outside the project agents may read, or write, without asking.",
    group: "project",
    parent: "safety",
    keywords: ["outside", "read only", "read and write", "other folders", "docs"],
  },
  {
    id: "network",
    title: "Network",
    icon: "globe",
    line: "Hosts sandboxed agents may reach; everything else is refused.",
    group: "project",
    parent: "safety",
    keywords: ["proxy", "hosts", "allowlist"],
  },
  {
    id: "keys",
    title: "Keys",
    icon: "key",
    line: "Tokens agents use without seeing them. Ovra asks you before an agent uses one.",
    group: "project",
    parent: "safety",
    keywords: ["secrets", "token", "api key", "github", "credentials"],
  },
  {
    id: "servers",
    title: "Servers",
    icon: "server",
    line: "Commands that start your app, so you and agents can open it.",
    group: "project",
    keywords: ["dev servers", "ports"],
  },
  {
    id: "schedules",
    title: "Schedules",
    icon: "clock",
    line: "Tasks that start by themselves at times you set.",
    group: "project",
    keywords: ["scheduled tasks", "cron", "nightly", "timer", "recurring"],
    optional: true,
  },
  {
    id: "setup",
    title: "Setup check",
    icon: "checked",
    line: "What Ovra needs on this computer, and how to fix it.",
    group: "advanced",
    keywords: ["check setup", "doctor", "troubleshoot", "install", "git", "gh", "github", "sandbox", "bubblewrap"],
  },
  {
    id: "keyboard",
    title: "Keyboard",
    icon: "keyboard",
    line: "Every shortcut, by where it works.",
    group: "advanced",
    keywords: ["shortcuts", "keybindings", "hotkeys"],
  },
  {
    id: "phone",
    title: "Phone",
    icon: "phone",
    line: "Answer Claude from your phone on the same Wi-Fi.",
    group: "advanced",
    keywords: ["mobile", "remote", "pair", "qr", "companion"],
  },
  {
    id: "machines",
    title: "Remote machines",
    icon: "monitor",
    line: "Run tasks on another Linux computer over SSH.",
    group: "advanced",
    keywords: ["ssh", "server", "remote", "connect to remote machine", "host key", "fingerprint"],
  },
  {
    id: "accessibility",
    title: "Accessibility",
    icon: "person",
    line: "Motion, contrast and colours follow your system's settings.",
    group: "advanced",
    keywords: ["screen reader", "a11y"],
  },
  {
    id: "about",
    title: "About",
    icon: "info",
    line: "Which Ovra this is.",
    group: "advanced",
    keywords: ["version", "licenses"],
  },
];

/** The pane Settings shows, and whether Agents' extra features are unfolded; kept while the window is closed. */
export const settings = $state<{ pane: PaneId; extra: boolean }>({ pane: "claude", extra: false });

/** The panes there are: the project's only with a project open, Schedules only while they are on. */
export function panesFor(project: boolean, schedules = false): Pane[] {
  return PANES.filter((pane) => (project || pane.group !== "project") && (!pane.optional || schedules));
}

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
