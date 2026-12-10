// Messages between the editor and the highlight worker. Positions are
// UTF-16 offsets, as in CodeMirror and web-tree-sitter.

/** A grammar (URL or bytes), its highlight queries (earliest wins) and its tests query, if any. */
export type LanguageSource = { id: string; grammar: string | Uint8Array; queries: string[]; tests?: string };

/** A test the tests query found: its name, the names of the blocks around it (outermost first) and its 1-based line. */
export type FoundTest = { name: string; scopes: string[]; line: number };

/** One edit; a list of them applies in order, each against the previous result. */
export type TextChange = { from: number; to: number; insert: string };

/** A highlighted range and its CSS classes. */
export type Span = [from: number, to: number, classes: string];

export type ToWorker =
  | { type: "open"; doc: number; language: LanguageSource; text: string }
  | { type: "edit"; doc: number; changes: TextChange[] }
  | { type: "highlight"; id: number; doc: number; from: number; to: number }
  | { type: "tests"; id: number; doc: number }
  | { type: "close"; doc: number };

export type FromWorker =
  | { type: "spans"; id: number; spans: Span[] }
  | { type: "tests"; id: number; tests: FoundTest[] }
  | { type: "failed"; id: number; message: string };

/** The part of `Worker` / `DedicatedWorkerGlobalScope` / `MessagePort` we use. */
export type Port<In, Out> = {
  postMessage(message: Out): void;
  onmessage: ((event: MessageEvent<In>) => void) | null;
};
