import type { IconName } from "../shell/icons";
import type { SettingsGroup } from "../shell/workspace.svelte";

// The panes of the Settings window (docs/design/components.md, "Settings"):
// five group pages, General, Access, Agents, Extras and Devices
// (docs/specs/redesign-board.md), and every other pane sits under one of them.
// Settings reopens on the pane it showed last; at first Agents, the one
// people need most.

export type PaneId =
  | SettingsGroup
  | "copies"
  | "computer"
  | "trust"
  | "rules"
  | "folders"
  | "network"
  | "keys"
  | "servers"
  | "schedules"
  | "extensions"
  | "editor"
  | "themes"
  | "setup"
  | "keyboard"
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
  /** The group page it sits under (a group page itself has none). */
  under?: SettingsGroup;
};

export const PANES: Pane[] = [
  // The five group pages.
  {
    id: "general",
    title: "General",
    icon: "settings",
    line: "How Ovra looks and tells you things, and this project's servers and copies.",
    group: "general",
    keywords: [
      "look",
      "theme",
      "window size",
      "zoom",
      "bigger",
      "notifications",
      "alerts",
      "sound",
      "keep awake",
      "sleep",
      "power",
    ],
  },
  {
    id: "access",
    title: "Access",
    icon: "shield-check",
    line: "What agents may do in this project without asking you.",
    group: "project",
    keywords: [
      "safety",
      "permissions",
      "approvals",
      "ask",
      "sandbox",
      "levels",
      "full access",
      // What leaves this computer, and the activity log (LAW-1, LAW-7).
      "privacy",
      "data",
      "sent",
      "telemetry",
      "anthropic",
      "activity log",
      "audit",
      "history",
    ],
  },
  {
    id: "agents",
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
    title: "Devices",
    icon: "phone",
    line: "Your phone, and other computers that run agents.",
    group: "general",
    keywords: ["phone", "mobile", "pair", "remote machines", "ssh"],
  },

  {
    id: "themes",
    under: "general",
    title: "Themes",
    icon: "palette",
    line: "Colours, corners, spacing and fonts, or a theme made by an agent.",
    group: "general",
    keywords: ["theme", "colours", "colors", "accent", "dark", "light", "appearance", "font", "radius", "density"],
  },
  {
    id: "editor",
    under: "general",
    title: "Editor",
    icon: "text",
    line: "Text, tabs and saving.",
    group: "general",
    keywords: ["font", "text size", "indent", "tab size", "wrap", "autosave", "auto save"],
  },

  {
    id: "trust",
    under: "access",
    title: "Trust",
    icon: "shield",
    line: "Whether the project's own hooks, rules and skills load.",
    group: "project",
    keywords: ["hooks", "project settings", "commands", "claude", "trust"],
  },
  {
    id: "rules",
    under: "access",
    title: "Rules",
    icon: "rules",
    line: "Exceptions, checked before the level.",
    group: "project",
    keywords: ["policies", "permissions", "safety"],
  },
  {
    id: "folders",
    under: "access",
    title: "Folders",
    icon: "files",
    line: "Folders outside the project agents may use without asking.",
    group: "project",
    keywords: ["outside", "read only", "read and write", "other folders", "docs"],
  },
  {
    id: "network",
    under: "access",
    title: "Network",
    icon: "globe",
    line: "Hosts sandboxed agents may reach.",
    group: "project",
    keywords: ["proxy", "hosts", "allowlist"],
  },
  {
    id: "keys",
    under: "access",
    title: "Keys",
    icon: "key",
    line: "Tokens agents use without seeing them.",
    group: "project",
    keywords: ["secrets", "token", "api key", "github", "credentials"],
  },
  {
    id: "servers",
    under: "general",
    title: "Servers",
    icon: "server",
    line: "Commands that start your app.",
    group: "project",
    keywords: ["dev servers", "ports"],
  },
  {
    id: "copies",
    under: "general",
    title: "Copies",
    icon: "files",
    line: "What a task's copy runs first, and leftovers.",
    group: "project",
    keywords: ["leftover", "worktree", "setup", "disk", "clean up"],
  },
  {
    id: "computer",
    under: "general",
    title: "Computer",
    icon: "gauge",
    line: "How much of this computer agents may use, all projects together.",
    group: "general",
    keywords: [
      "limits",
      "memory",
      "cpu",
      "simulators",
      "builds",
      "agents at once",
      "swap",
      "clean",
      "light",
      "balanced",
      "most",
    ],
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
    id: "extensions",
    under: "extras",
    title: "Extensions",
    icon: "plus",
    line: "Formatters, linters, languages and screens for files, added from a folder.",
    group: "general",
    keywords: ["extension", "plugin", "add-on", "formatter", "linter", "language", "viewer"],
  },
  {
    id: "setup",
    under: "agents",
    title: "Setup check",
    icon: "checked",
    line: "What Ovra needs on this computer.",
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
    line: "Answer from your phone on the same Wi-Fi.",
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
    line: "Follows your system's settings.",
    group: "advanced",
    keywords: ["screen reader", "a11y", "contrast", "motion", "colours", "colors"],
  },
  {
    id: "about",
    under: "general",
    title: "About",
    icon: "info",
    line: "Which Ovra this is.",
    group: "advanced",
    keywords: ["version", "licenses", "export", "import", "backup", "restore", "another computer"],
  },
];

/**
 * A page a pane opened inside itself, such as an extension's: Settings
 * titles it and leads back to the pane with `back`.
 */
export type SubPage = { title: string; detail?: string; back: () => void };

/** The pane Settings shows, kept while the window is closed, and the page open in it. */
export const settings = $state<{ pane: PaneId; sub: SubPage | null }>({ pane: "agents", sub: null });

/**
 * The panes there are: the project's only with a project open, Schedules
 * only while they are on. Each pane's parent is the group page it sits under.
 */
export function panesFor(project: boolean, schedules = false): Pane[] {
  return PANES.filter((pane) => (project || pane.group !== "project") && (!pane.optional || schedules)).map((pane) => ({
    ...pane,
    parent: pane.under,
  }));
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
