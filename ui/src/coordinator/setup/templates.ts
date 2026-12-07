// Agent templates on the setup page (spec docs/specs/coordinator-setup.md,
// section 2): what a row says, which templates each step offers, the sheet's
// checks before the core's, and templates made from Claude subagents.

import { providerName } from "../../agents/providers.svelte";
import type { Does, Listed, Template } from "../../lib/protocol";
import { DOES, labelOf } from "./words";

const NAME = /^[a-z0-9][a-z0-9-]{0,39}$/;
export const MAX_WHEN = 200;
export const MAX_INSTRUCTIONS = 20_000;

const MODELS: Record<string, string> = {
  fable: "Fable",
  opus: "Opus",
  sonnet: "Sonnet",
  haiku: "Haiku",
};

/** The row's line under a template's name: "Codex · Builds", "Claude Opus · Plans". */
export function summary(template: Template): string {
  const agent = providerName(template.agent ?? "claude");
  const model = template.model && (template.agent ?? "claude") === "claude" ? ` ${MODELS[template.model]}` : "";
  return [`${agent}${model}`, template.does ? labelOf(DOES, template.does) : null].filter(Boolean).join(" · ");
}

/** Why the sheet cannot save `template` yet, in words; null when it can. */
export function problemOf(template: Template, taken: readonly string[]): string | null {
  if (!NAME.test(template.name)) return "Name: 1 to 40 of a–z, 0–9 and -, starting with a letter or digit.";
  if (taken.includes(template.name)) return `There is a template named ${template.name} already.`;
  if ((template.when ?? "").length > MAX_WHEN) return `When to use: at most ${MAX_WHEN} characters.`;
  if ((template.instructions ?? "").length > MAX_INSTRUCTIONS)
    return `Instructions: at most ${MAX_INSTRUCTIONS.toLocaleString("en")} characters.`;
  return null;
}

/** The templates a step may use: in use (no problem) and doing one of `does`. */
export function usable(templates: readonly Listed[], does: readonly Does[]): Template[] {
  const seen = new Set<string>();
  return templates.flatMap((t) => {
    if (t.problem || seen.has(t.template.name) || !does.includes(t.template.does ?? "builds")) return [];
    seen.add(t.template.name);
    return [t.template];
  });
}

/** A name a template may have, made from a subagent's name: "Code Reviewer" -> "code-reviewer". */
export function nameFrom(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40)
    .replace(/-+$/, "");
}

/** The file's text after its frontmatter. */
export function bodyOf(text: string): string {
  const m = /^---\r?\n[\s\S]*?\r?\n---\r?\n?/.exec(text);
  return (m ? text.slice(m[0].length) : text).trim();
}

/** A Claude template that builds, made from a Claude subagent: its description says when, its body is the instructions. */
export function fromSubagent(name: string, description: string | null, text: string): Template | null {
  const made = nameFrom(name);
  if (!NAME.test(made)) return null;
  const when = (description ?? "").replace(/\s+/g, " ").trim();
  return {
    name: made,
    agent: "claude",
    does: "builds",
    ...(when
      ? {
          when: when.length > MAX_WHEN ? `${when.slice(0, MAX_WHEN - 1)}…` : when,
        }
      : {}),
    instructions: bodyOf(text).slice(0, MAX_INSTRUCTIONS),
  };
}
