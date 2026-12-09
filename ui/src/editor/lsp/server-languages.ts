// Which language server serves a file, without the editor's CodeMirror part:
// the viewer and Settings ask it too (load-engine.ts).

import { languageFor } from "../languages";

/** Editor language (folder in `languages/`) to server language and LSP `languageId`. */
export const LANGUAGES: Record<string, { server: string; languageId: string }> = {
  bash: { server: "bash", languageId: "shellscript" },
  c: { server: "c", languageId: "c" },
  cpp: { server: "cpp", languageId: "cpp" },
  css: { server: "css", languageId: "css" },
  go: { server: "go", languageId: "go" },
  html: { server: "html", languageId: "html" },
  javascript: { server: "typescript", languageId: "javascript" },
  json: { server: "json", languageId: "json" },
  kotlin: { server: "kotlin", languageId: "kotlin" },
  python: { server: "python", languageId: "python" },
  ruby: { server: "ruby", languageId: "ruby" },
  rust: { server: "rust", languageId: "rust" },
  swift: { server: "swift", languageId: "swift" },
  toml: { server: "toml", languageId: "toml" },
  tsx: { server: "typescript", languageId: "typescriptreact" },
  typescript: { server: "typescript", languageId: "typescript" },
  yaml: { server: "yaml", languageId: "yaml" },
};

/** The server language for `path` (`typescript` for a `.tsx` file), or null. */
export function serverLanguageFor(path: string): string | null {
  const language = languageFor(path);
  return (language && LANGUAGES[language.id]?.server) ?? null;
}
