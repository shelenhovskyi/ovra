// Languages are data packages in `languages/<id>/` (see languages/README.md).

import { fetchedGrammar } from "./grammar-fetch";
import { grammarUrls } from "./grammars";
import type { LanguageSource } from "./highlight/protocol";

type Manifest = {
  name: string;
  extensions: string[];
  filenames?: string[];
  grammar: string;
  highlights: string[];
  /** The query that finds tests (languages/README.md), if any. */
  tests?: string;
};

export type Language = Manifest & { id: string };

const ROOT = "../../../languages/";

const manifests = import.meta.glob<Manifest>("../../../languages/*/language.json", {
  eager: true,
  import: "default",
});
const queries = import.meta.glob<string>("../../../languages/*/*.scm", { query: "?raw", import: "default" });

export const languages: readonly Language[] = Object.entries(manifests).map(([file, manifest]) => ({
  id: file.slice(ROOT.length).split("/")[0] ?? file,
  ...manifest,
}));

/** The language for a project-relative path, or null for plain text. */
export function languageFor(path: string): Language | null {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const byName = languages.find((l) => l.filenames?.includes(name));
  if (byName) return byName;
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return null;
  const ext = name.slice(dot + 1).toLowerCase();
  return languages.find((l) => l.extensions.includes(ext)) ?? null;
}

/** Comment markers, as CodeMirror's comment commands take them. */
type CommentTokens = { line?: string; block?: { open: string; close: string } };

const C_STYLE: CommentTokens = { line: "//", block: { open: "/*", close: "*/" } };

/** By language id; JSON has no comments. */
const HASH: CommentTokens = { line: "#" };

const COMMENTS: Record<string, CommentTokens> = {
  bash: HASH,
  c: C_STYLE,
  cpp: C_STYLE,
  csharp: C_STYLE,
  css: { block: { open: "/*", close: "*/" } },
  go: C_STYLE,
  html: { block: { open: "<!--", close: "-->" } },
  java: C_STYLE,
  javascript: C_STYLE,
  kotlin: C_STYLE,
  php: C_STYLE,
  python: HASH,
  ruby: HASH,
  rust: C_STYLE,
  swift: C_STYLE,
  toml: HASH,
  tsx: C_STYLE,
  typescript: C_STYLE,
  yaml: HASH,
};

/** The comment markers of `language`, for Mod+/ (line comment) and block comments; null when it has none. */
export function commentTokens(language: Language | null): CommentTokens | null {
  return (language && COMMENTS[language.id]) ?? null;
}

/** Whether `language`'s grammar ships with Ovra; the rest are fetched on first use. */
export function builtIn(language: Language): boolean {
  return language.grammar in grammarUrls;
}

/** What the highlight worker needs: the grammar (built-in URL or fetched bytes) and the query texts. */
export async function languageSource(language: Language): Promise<LanguageSource> {
  const grammar = grammarUrls[language.grammar] ?? (await fetchedGrammar(language.grammar));
  const texts = await Promise.all(
    language.highlights.map((path) => {
      const load = queries[ROOT + path];
      if (!load) throw new Error(`missing highlight query ${path}`);
      return load();
    }),
  );
  const tests = language.tests ? await queries[ROOT + language.tests]?.() : undefined;
  return { id: language.id, grammar, queries: texts, ...(tests ? { tests } : {}) };
}
