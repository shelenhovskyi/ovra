// URLs of the tree-sitter grammars named by `languages/*/language.json`.
// Imports must be static so Vite bundles each `.wasm` as an asset. Grammars
// whose npm package ships no `.wasm` are built once and kept in their
// language folder (languages/README.md, "Grammars built here").

import toml from "@tree-sitter-grammars/tree-sitter-toml/tree-sitter-toml.wasm?url";
import yaml from "@tree-sitter-grammars/tree-sitter-yaml/tree-sitter-yaml.wasm?url";
import bash from "tree-sitter-bash/tree-sitter-bash.wasm?url";
import c from "tree-sitter-c/tree-sitter-c.wasm?url";
import csharp from "tree-sitter-c-sharp/tree-sitter-c_sharp.wasm?url";
import cpp from "tree-sitter-cpp/tree-sitter-cpp.wasm?url";
import css from "tree-sitter-css/tree-sitter-css.wasm?url";
import go from "tree-sitter-go/tree-sitter-go.wasm?url";
import html from "tree-sitter-html/tree-sitter-html.wasm?url";
import java from "tree-sitter-java/tree-sitter-java.wasm?url";
import javascript from "tree-sitter-javascript/tree-sitter-javascript.wasm?url";
import json from "tree-sitter-json/tree-sitter-json.wasm?url";
import php from "tree-sitter-php/tree-sitter-php.wasm?url";
import python from "tree-sitter-python/tree-sitter-python.wasm?url";
import ruby from "tree-sitter-ruby/tree-sitter-ruby.wasm?url";
import rust from "tree-sitter-rust/tree-sitter-rust.wasm?url";
import tsx from "tree-sitter-typescript/tree-sitter-tsx.wasm?url";
import typescript from "tree-sitter-typescript/tree-sitter-typescript.wasm?url";
import kotlin from "../../../languages/kotlin/tree-sitter-kotlin.wasm?url";
import swift from "../../../languages/swift/tree-sitter-swift.wasm?url";

export const grammarUrls: Readonly<Record<string, string>> = {
  "@tree-sitter-grammars/tree-sitter-toml/tree-sitter-toml.wasm": toml,
  "@tree-sitter-grammars/tree-sitter-yaml/tree-sitter-yaml.wasm": yaml,
  "kotlin/tree-sitter-kotlin.wasm": kotlin,
  "swift/tree-sitter-swift.wasm": swift,
  "tree-sitter-bash/tree-sitter-bash.wasm": bash,
  "tree-sitter-c-sharp/tree-sitter-c_sharp.wasm": csharp,
  "tree-sitter-c/tree-sitter-c.wasm": c,
  "tree-sitter-cpp/tree-sitter-cpp.wasm": cpp,
  "tree-sitter-css/tree-sitter-css.wasm": css,
  "tree-sitter-go/tree-sitter-go.wasm": go,
  "tree-sitter-html/tree-sitter-html.wasm": html,
  "tree-sitter-java/tree-sitter-java.wasm": java,
  "tree-sitter-javascript/tree-sitter-javascript.wasm": javascript,
  "tree-sitter-json/tree-sitter-json.wasm": json,
  "tree-sitter-php/tree-sitter-php.wasm": php,
  "tree-sitter-python/tree-sitter-python.wasm": python,
  "tree-sitter-ruby/tree-sitter-ruby.wasm": ruby,
  "tree-sitter-rust/tree-sitter-rust.wasm": rust,
  "tree-sitter-typescript/tree-sitter-tsx.wasm": tsx,
  "tree-sitter-typescript/tree-sitter-typescript.wasm": typescript,
};
