// What the UI says about agents other than Claude, per vendor: how to get
// one and how to sign in, in the vendor's own words. Ovra never installs an
// agent or signs in for the person (ADR 0006, ADR 0011).

import type { AgentKind, AgentSetup } from "../../lib/protocol";

type Texts = { program: string; install: string; signIn: string; rules: string };

const TEXTS: Partial<Record<AgentKind, Texts>> = {
  gemini: {
    program: "gemini",
    install: "Install Gemini CLI: npm install -g @google/gemini-cli",
    signIn: "Run gemini in a terminal once and sign in with Google, or set GEMINI_API_KEY.",
    rules: "GEMINI.md",
  },
  codex: {
    program: "codex-acp",
    install: "Install Codex for editors: npm install -g @zed-industries/codex-acp",
    signIn: "Run codex login in a terminal (from npm install -g @openai/codex), or set OPENAI_API_KEY.",
    rules: "AGENTS.md",
  },
};

/** The program Ovra runs for `id`. */
export function programOf(id: AgentKind): string {
  return TEXTS[id]?.program ?? id;
}

/** Which rules file of a project the agent reads, in one line. Ovra never writes one. */
export function rulesLine(id: AgentKind, name: string): string | undefined {
  const file = TEXTS[id]?.rules;
  return file ? `In a project, ${name} follows the rules in ${file}.` : undefined;
}

/** The core's "runs only inside the sandbox, which is not available here" (acp-client). */
const SANDBOX_ONLY = /runs only inside the sandbox/;

/** One line on `setup`, and what to do about it when something is wrong. */
export function providerState(
  id: AgentKind,
  name: string,
  setup: AgentSetup | undefined,
): { line: string; fix?: string; detail?: string } {
  const texts = TEXTS[id];
  switch (setup?.state.state) {
    case undefined:
      return { line: `Checking ${name}…` };
    case "ready":
      return {
        line: `${name} is ready${setup.version ? ` (${setup.version})` : ""}. It works only on a separate copy.`,
      };
    case "signed_out":
      return { line: `${name} is not signed in.`, ...(texts ? { fix: texts.signIn } : {}) };
    case "not_found":
      return { line: `${name} is not installed.`, ...(texts ? { fix: texts.install } : {}) };
    case "broken":
      // The core's reason is for Setup check; here one short line says it.
      return SANDBOX_ONLY.test(setup.state.message)
        ? { line: `${name} needs the sandbox, which is not available here yet.` }
        : { line: `${name} could not be checked.`, detail: setup.state.message };
    default:
      return { line: `${name} needs an update.` };
  }
}
