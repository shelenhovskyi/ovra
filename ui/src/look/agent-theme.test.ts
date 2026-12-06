import { flushSync } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { CoreEvent } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { ThemeAgent } from "./agent-theme.svelte";
import { look } from "./look.svelte";

type Sent = { method: string; params: Record<string, unknown> };

function fake(): { transport: Transport; sent: Sent[]; emit: (e: CoreEvent) => void } {
  const listeners = new Set<(e: CoreEvent) => void>();
  const sent: Sent[] = [];
  const transport = {
    call: async (request: Sent) => {
      sent.push(request);
      if (request.method === "agents.start") return { type: "agents.started", data: { id: "s1" } };
      return { type: "ok", data: null };
    },
    onEvent: (f: (e: CoreEvent) => void) => {
      listeners.add(f);
      return () => listeners.delete(f);
    },
  } as unknown as Transport;
  return {
    transport,
    sent,
    emit: (e) => {
      for (const f of listeners) f(e);
    },
  };
}

const say = (text: string) =>
  ({
    type: "agents.message",
    data: { session: "s1", message: { kind: "assistant_text", text } },
  }) as unknown as CoreEvent;
const end = {
  type: "agents.message",
  data: { session: "s1", message: { kind: "turn_end", usage: {} } },
} as unknown as CoreEvent;
const tick = () => new Promise((r) => setTimeout(r, 0));

afterEach(() => {
  for (const t of look.themes) look.remove(t.id);
  look.preview = null;
  look.choose("paper");
});

it("starts a read-only agent without web search and shows its theme on the window until Keep", async () => {
  const { transport, sent, emit } = fake();
  const agent = new ThemeAgent(transport, "p1");
  await agent.send("Warm sand, rounded");
  const start = sent.find((s) => s.method === "agents.start");
  expect(start?.params).toMatchObject({ project: "p1", mode: "research", no_web: true });
  expect(String(start?.params.prompt)).toContain("Warm sand, rounded");
  emit(
    say(
      '```json\n{"name":"Sand","dark":{"accent":"#a0b4ff"},"light":{"accent":"#2a3fb0"},"radius":14}\n```\nSoft and warm.',
    ),
  );
  emit(end);
  flushSync();
  expect(agent.phase).toBe("ready");
  expect(look.preview?.name).toBe("Sand");
  expect(agent.lines.at(-1)).toEqual({ who: "agent", text: "Soft and warm." });
  const kept = agent.keep();
  expect(look.preview).toBeNull();
  expect(look.chosen.id).toBe(kept?.id);
  expect(look.chosen.radius).toBe(14);
  agent.dispose();
});

it("asks the agent once to fix a theme that fails the checks, then fixes the rest itself", async () => {
  const { transport, sent, emit } = fake();
  const agent = new ThemeAgent(transport, "p1");
  await agent.send("Pale yellow on white");
  const bad = '```json\n{"name":"Pale","dark":{},"light":{"accent":"#ffee88"}}\n```';
  emit(say(bad));
  emit(end);
  await tick();
  const fix = sent.find((s) => s.method === "agents.send");
  expect(String(fix?.params.text)).toContain("light: Accent on the surfaces");
  expect(agent.phase).toBe("working");
  emit(say(bad));
  emit(end);
  flushSync();
  expect(agent.phase).toBe("ready");
  expect(agent.fixed).toBeGreaterThan(0);
  expect(look.preview?.light.accent).not.toBe("#ffee88");
  agent.discard();
  expect(look.preview).toBeNull();
  agent.dispose();
});

it("ends the draft once another theme is chosen, so Keep keeps nothing", async () => {
  const { transport, emit } = fake();
  const agent = new ThemeAgent(transport, "p1");
  await agent.send("Blue");
  emit(say('```json\n{"name":"Blue","dark":{"accent":"#a0b4ff"},"light":{"accent":"#2a3fb0"}}\n```'));
  emit(end);
  expect(agent.shown).toBe(true);
  look.choose("dusk");
  expect(agent.shown).toBe(false);
  expect(agent.keep()).toBeNull();
  expect(look.chosen.id).toBe("dusk");
  agent.dispose();
});

it("says so when the answer holds no theme", async () => {
  const { transport, emit } = fake();
  const agent = new ThemeAgent(transport, "p1");
  await agent.send("Something");
  emit(say("I could not open the image."));
  emit(end);
  expect(agent.error).toBe("The agent's answer held no theme.");
  expect(agent.phase).toBe("idle");
  agent.dispose();
});
