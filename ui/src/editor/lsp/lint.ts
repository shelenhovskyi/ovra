// Linters' findings (`ext.lint`, docs/specs/extensions.md) beside the
// language server's diagnostics. Both reach @codemirror/lint, which keeps
// one set per editor; each set the server's client makes gets the
// linters' added, and each set of the linters' keeps the server's.

import { type Diagnostic, setDiagnostics, setDiagnosticsEffect } from "@codemirror/lint";
import {
  type ChangeDesc,
  EditorState,
  type Extension,
  StateEffect,
  StateField,
  type Text,
  type TransactionSpec,
} from "@codemirror/state";
import type { ExtDiagnostic } from "../../lib/protocol";

const linterSet = StateEffect.define<Diagnostic[]>();

/** Sets this module made, which are not the server's. */
const ours = new WeakSet<readonly Diagnostic[]>();

type Kept = { server: readonly Diagnostic[]; linted: readonly Diagnostic[] };

const mapped = (list: readonly Diagnostic[], changes: ChangeDesc) =>
  list.map((d) => ({ ...d, from: changes.mapPos(d.from), to: changes.mapPos(d.to) }));

const kept = StateField.define<Kept>({
  create: () => ({ server: [], linted: [] }),
  update(value, tr) {
    let { server, linted } = tr.docChanged
      ? { server: mapped(value.server, tr.changes), linted: mapped(value.linted, tr.changes) }
      : value;
    for (const effect of tr.effects) {
      if (effect.is(linterSet)) linted = effect.value;
      else if (effect.is(setDiagnosticsEffect) && !ours.has(effect.value)) server = effect.value;
    }
    return server === value.server && linted === value.linted ? value : { server, linted };
  },
});

/** Adds the linters' findings to a set the server's client makes; the last set in a transaction wins. */
const merge = EditorState.transactionExtender.of((tr) => {
  let server: readonly Diagnostic[] | null = null;
  for (const e of tr.effects) if (e.is(setDiagnosticsEffect) && !ours.has(e.value)) server = e.value;
  const linted = tr.startState.field(kept, false)?.linted ?? [];
  if (!server || linted.length === 0) return null;
  const all = [...server, ...(tr.docChanged ? mapped(linted, tr.changes) : linted)];
  ours.add(all);
  return { effects: setDiagnosticsEffect.of(all) };
});

/** The editor extension that keeps the linters' findings. */
export const linted: Extension = [kept, merge];

/** Shows `found` as the linters' findings in `state`, keeping the server's. */
export function setLinted(state: EditorState, found: Diagnostic[]): TransactionSpec {
  const all = [...(state.field(kept, false)?.server ?? []), ...found];
  ours.add(all);
  const effects = setDiagnostics(state, all).effects ?? [];
  return { effects: [linterSet.of(found), ...[effects].flat()] };
}

/** Whether `state` shows any linter findings. */
export function hasLinted(state: EditorState): boolean {
  return (state.field(kept, false)?.linted.length ?? 0) > 0;
}

/** A linter's findings in `doc`: lines and columns count from 1; no end means to the end of the line. */
export function diagnosticsIn(doc: Text, found: ExtDiagnostic[]): Diagnostic[] {
  const line = (n: number) => doc.line(Math.min(Math.max(n, 1), doc.lines));
  const at = (n: number, column: number | null, end: boolean) => {
    const l = line(n);
    return column === null ? (end ? l.to : l.from) : l.from + Math.min(Math.max(column - 1, 0), l.length);
  };
  return found.map((d) => {
    const from = at(d.line, d.column, false);
    const to = d.end_line === null ? line(d.line).to : at(d.end_line, d.end_column, true);
    return {
      from,
      to: Math.max(from, to),
      severity: d.severity,
      message: d.message,
      source: d.code ? `${d.source} ${d.code}` : d.source,
    };
  });
}
