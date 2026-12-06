// Mirrors crates/core/src/protocol/catalog.rs.

import type { AgentKind } from "./agents";
import type { FileContent } from "./fs";

export type CatalogRequest =
  /**
   * Everything the project's files give its agents, or with `personal` what
   * the folder of the project's Claude account (`~/.claude`) gives every
   * session; paths relative to that folder.
   */
  | { method: "catalog.list"; params: { project: string; personal?: boolean } }
  /** One file of the account's folder: `CLAUDE.md`, `settings.json`, `skills/**`, `agents/**.md`, `commands/**.md`. */
  | { method: "catalog.read_personal"; params: { project: string; path: string } }
  /** Writes one such file; `create` refuses one that is there, else `expected_mtime_ms` one that changed. */
  | {
      method: "catalog.write_personal";
      params: { project: string; path: string; text: string; expected_mtime_ms: number | null; create?: boolean };
    }
  /** Turns a server of `.mcp.json` on or off for Ovra's agents; on pins it as written now. */
  /** With `personal`, a server of the person's own account (`~/.claude.json`), on until turned off here. */
  | { method: "catalog.set_server"; params: { project: string; name: string; on: boolean; personal?: boolean } }
  /** Turns one tool of a server that is on off or on again. */
  | { method: "catalog.set_tool"; params: { project: string; server: string; tool: string; on: boolean } }
  /** Turns an installed Claude plugin on or off for Ovra's agents here (docs/specs/plugins.md). */
  | { method: "catalog.set_plugin"; params: { project: string; id: string; on: boolean } }
  /** Plugins of the marketplaces Ovra installs from whose name or description holds `query`. */
  | { method: "catalog.market"; params: { project: string; query: string } }
  /**
   * Installs a plugin of the market with the person's own `claude`, off in their settings and on here.
   * `command` is the `MarketPlugin.command` the person saw; another one is refused (`conflict`).
   */
  | { method: "catalog.install"; params: { project: string; id: string; command?: string } }
  /** Adds a marketplace the trusted project names to the person's `claude`. */
  | { method: "catalog.add_marketplace"; params: { project: string; name: string; source: string } };

export type CatalogResponse =
  | { type: "catalog.items"; data: Catalog }
  | { type: "catalog.file"; data: FileContent }
  | { type: "catalog.written"; data: { mtime_ms: number } }
  | { type: "catalog.market"; data: Market };

export type Catalog = {
  /** By kind, then by path and name. */
  items: CatalogItem[];
  /** The plugins the agents' own accounts have installed, by agent and name. */
  plugins: Plugin[];
};

/** One installed plugin (Claude, Codex) or extension (Gemini). */
export type Plugin = {
  agent: AgentKind;
  /** `name@marketplace` (Claude, Codex) or the extension's name (Gemini). */
  id: string;
  name: string;
  marketplace: string | null;
  version: string | null;
  description: string | null;
  /** On in the person's own settings for the agent. */
  yours: boolean;
  /** It runs something by itself (hooks, language servers, monitors), or Ovra could not tell. */
  runs_code: boolean;
  brings: PluginBrings;
  problem: string | null;
  /** What Ovra's agents get of it here; null where Ovra cannot switch it. */
  here: PluginHere | null;
};

export type PluginBrings = {
  skills: string[];
  /** With their `/`. */
  commands: string[];
  subagents: string[];
  hooks: PluginHook[];
  servers: PluginServer[];
  /** The rest in words. */
  other: string[];
};

export type PluginHook = { event: string; matcher: string | null; command: string };

export type PluginServer = { name: string; description: string; host: string | null };

export type PluginHere = {
  /** Ovra's task sessions of this project get it. */
  on: boolean;
};

export type Market = {
  plugins: MarketPlugin[];
  /** How many matched, of which `plugins` holds the first page. */
  total: number;
  /** Marketplaces the trusted project names that `claude` does not know yet. */
  named: NamedMarketplace[];
};

export type MarketPlugin = {
  /** `name@marketplace`. */
  id: string;
  name: string;
  marketplace: string;
  description: string | null;
  version: string | null;
  /** Where its files come from, as written. */
  source: string | null;
  /** The command its install runs on this computer, as its marketplace declares it. */
  command?: string;
  installed: boolean;
  /** Why Ovra does not install it, in words. */
  blocked: string | null;
};

export type NamedMarketplace = {
  name: string;
  /** `owner/repo` or the URL. */
  source: string;
  blocked: string | null;
};

/** One rules file, skill, subagent, command, hook or server. */
export type CatalogItem = {
  kind: CatalogKind;
  /** What the agent calls it: `review`, `/ship`, `PreToolUse`, `CLAUDE.md`. */
  name: string;
  /** The frontmatter's description, a rules file's first line, a hook's or server's command. */
  description: string | null;
  /** The file it is written in, relative to the project root. */
  path: string;
  /** The agents that read it. */
  agents: AgentKind[];
  loads: Loads;
  /** Its other settings as written: `tools`, `model`, a hook's `matcher`, a server's `env` names. */
  fields: CatalogField[];
  /** A skill's other files, relative to the project root. */
  files: string[];
  /** Why it may not work as written. */
  problem: string | null;
  /** For a server of `.mcp.json`: whether Ovra's agents get it. */
  server?: ServerUse;
};

/** Whether Ovra's agents get one server of `.mcp.json` (docs/specs/project-mcp.md). */
export type ServerUse = {
  /** The person turned it on, and it is as it was then. */
  on: boolean;
  /** Turned on, but `.mcp.json` changed it since: off until turned on again. */
  changed: boolean;
  /** Why Ovra cannot give it to agents yet, in words. */
  blocked: string | null;
  /** The host it reaches, added to the project's netproxy allowlist while on. */
  host: string | null;
  /** Its tools, as the last session that had it listed them. */
  tools: ServerTool[];
};

export type ServerTool = { name: string; on: boolean };

export type CatalogKind = "rules" | "skill" | "subagent" | "command" | "hook" | "mcp_server";

/** When Claude sessions in Ovra load it; `agent` when the agent decides. */
export type Loads = "always" | "when_trusted" | "not_in_ovra" | "agent";

export type CatalogField = { name: string; value: string };
