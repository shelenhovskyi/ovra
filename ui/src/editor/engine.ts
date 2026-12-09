// The editor's CodeMirror part: what the rest of the window reaches only
// through load-engine.ts, so CodeMirror stays out of the window's first script.

export { toggleComment } from "@codemirror/commands";
export { editorSuggestions } from "./agent-context";
export { Buffers } from "./buffers.svelte";
export { default as Editor } from "./Editor.svelte";
export { foldCommands } from "./folding";
export { editorReady, goToChange, readBlame, showChangeAtCursor, toggleBlame } from "./git/extension";
export { openEditBox } from "./inline-edit";
export { LanguageClients } from "./lsp/clients";
export { runSearch } from "./search";
export { symbolSource } from "./symbols";
