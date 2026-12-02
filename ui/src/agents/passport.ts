// The session passport (what an agent's process really ran with) and the
// compaction line, from their transcript entries.

import type { AgentMessage, SessionPassport } from "../lib/protocol";

type Compacted = Extract<AgentMessage, { kind: "compacted" }>;

/** The divider's words and its tooltip. */
export function compactedText(message: Compacted, agent: string): { line: string; title: string } {
  const before =
    message.tokens_before === undefined ? "" : ` It held ${Math.round(message.tokens_before / 1000)}k tokens before.`;
  return {
    line: message.trigger === "manual" ? "Context compacted on request" : "Context compacted",
    title: `${agent} summarized the conversation to make room. Details from before may be lost.${before}`,
  };
}

/** What the passport shows: all but the commands. */
function shown({ commands: _, ...rest }: SessionPassport): Omit<SessionPassport, "commands"> {
  return rest;
}

/** The latest passport in a transcript, and whether an earlier start ran with another one. */
export function latestPassport(
  messages: readonly AgentMessage[],
): { passport: SessionPassport; changed: boolean } | null {
  let latest: SessionPassport | null = null;
  let changed = false;
  for (const message of messages) {
    if (message.kind !== "started") continue;
    // The commands it offers are not shown as a setting: a new one is no other run.
    if (latest && JSON.stringify(shown(latest)) !== JSON.stringify(shown(message.passport))) changed = true;
    latest = message.passport;
  }
  return latest ? { passport: latest, changed } : null;
}

/** One row per fact the agent reported, in a fixed order; nothing for what it did not say. */
export function passportRows(passport: SessionPassport, agent: string): { label: string; value: string }[] {
  const rows: { label: string; value: string }[] = [];
  if (passport.version) rows.push({ label: "Version", value: `${agent} ${passport.version}` });
  if (passport.model) rows.push({ label: "Model", value: passport.model });
  const rules = passport.rules ?? [];
  rows.push({ label: "Rule files", value: rules.length > 0 ? rules.join(", ") : "None" });
  const servers = passport.servers ?? [];
  if (servers.length > 0) {
    rows.push({
      label: "MCP servers",
      value: servers.map((s) => (s.status && s.status !== "connected" ? `${s.name} (${s.status})` : s.name)).join(", "),
    });
  }
  return rows;
}
