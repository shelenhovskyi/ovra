// URLs of the tree-sitter grammars built into Ovra. Imports must be static so
// Vite bundles each `.wasm` as an asset. The large grammars are not here:
// they are fetched on first use (`languages/downloads.json`, grammar-fetch.ts).

import toml from "@tree-sitter-grammars/tree-sitter-toml/tree-sitter-toml.wasm?url";
import yaml from "@tree-sitter-grammars/tree-sitter-yaml/tree-sitter-yaml.wasm?url";
import c from "tree-sitter-c/tree-sitter-c.wasm?url";
import css from "tree-sitter-css/tree-sitter-css.wasm?url";
import go from "tree-sitter-go/tree-sitter-go.wasm?url";
import html from "tree-sitter-html/tree-sitter-html.wasm?url";
import java from "tree-sitter-java/tree-sitter-java.wasm?url";
import javascript from "tree-sitter-javascript/tree-sitter-javascript.wasm?url";
import json from "tree-sitter-json/tree-sitter-json.wasm?url";
import python from "tree-sitter-python/tree-sitter-python.wasm?url";
import rust from "tree-sitter-rust/tree-sitter-rust.wasm?url";
import tsx from "tree-sitter-typescript/tree-sitter-tsx.wasm?url";
import typescript from "tree-sitter-typescript/tree-sitter-typescript.wasm?url";

export const grammarUrls: Readonly<Record<string, string>> = {
  "@tree-sitter-grammars/tree-sitter-toml/tree-sitter-toml.wasm": toml,
  "@tree-sitter-grammars/tree-sitter-yaml/tree-sitter-yaml.wasm": yaml,
  "tree-sitter-c/tree-sitter-c.wasm": c,
  "tree-sitter-css/tree-sitter-css.wasm": css,
  "tree-sitter-go/tree-sitter-go.wasm": go,
  "tree-sitter-html/tree-sitter-html.wasm": html,
  "tree-sitter-java/tree-sitter-java.wasm": java,
  "tree-sitter-javascript/tree-sitter-javascript.wasm": javascript,
  "tree-sitter-json/tree-sitter-json.wasm": json,
  "tree-sitter-python/tree-sitter-python.wasm": python,
  "tree-sitter-rust/tree-sitter-rust.wasm": rust,
  "tree-sitter-typescript/tree-sitter-tsx.wasm": tsx,
  "tree-sitter-typescript/tree-sitter-typescript.wasm": typescript,
};
