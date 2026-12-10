// Mirrors crates/core/src/protocol/grammars.rs.

export type GrammarsRequest =
  /** A grammar named in `languages/downloads.json`: kept, or fetched now and checked against its pinned hash. */
  { method: "grammars.get"; params: { file: string } };

/** The grammar's bytes, base64. */
export type GrammarsResponse = { type: "grammars.grammar"; data: { base64: string } };
