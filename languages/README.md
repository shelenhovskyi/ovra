# Languages

Each folder is one language, described by data only. The editor
(`ui/src/editor`) reads every `*/language.json` at build time; adding a
language needs no editor code beyond its grammar entry in
`ui/src/editor/grammars.ts`.

`<id>/language.json`, where `<id>` is the folder name:

| Field        | Meaning                                                                 |
| ------------ | ----------------------------------------------------------------------- |
| `name`       | Display name.                                                           |
| `extensions` | File extensions without the dot, matched case-insensitively.            |
| `filenames`  | Optional exact file names, e.g. `.babelrc`; they win over extensions.   |
| `grammar`    | The tree-sitter `.wasm` grammar, as `<npm package>/<file>`.             |
| `highlights` | Highlight queries, as paths relative to this folder. Earlier files win. |
| `tests`      | Optional query for the editor's test run marks (see below).             |

Highlight queries use the usual tree-sitter capture names (`keyword`,
`string`, `function.macro`, ...). The editor turns `a.b` into the CSS classes
`tok-a tok-a-b`, so themes can style a whole group or one sub-capture.
Captures starting with `_` are ignored.

A `tests` query (`docs/specs/editor-tests.md`) captures each test as `@test`
with its name as `@test.name`, and each block that names the tests inside
it (a `mod`, a `describe(`, a class) as `@scope` with `@scope.name`. A
string name is read without its quotes.

## Adding a language

1. Add the grammar package to `ui/package.json` (pinned version).
2. Import its `.wasm` in `ui/src/editor/grammars.ts` if it is under 1 MB;
   otherwise pin it in `downloads.json` (below).
3. Add `<id>/language.json` and `<id>/highlights.scm`.
4. `just test` checks that every query compiles against its grammar.

## Grammars fetched on first use

The large grammars are not built into Ovra: `downloads.json` pins each by
SHA-256, size and two HTTPS sources, and the core fetches it the first time a
file of that language opens (`docs/specs/grammars-on-demand.md`). The tests
read the same grammar from `ui/node_modules` or this folder and check that
it matches its pin; that is why the fetched grammars' packages stay in
`ui/package.json` (and in `ignoreDependencies` in `knip.json`).

## Sources

The `highlights*.scm` files are copied from the `queries/` folder of each
grammar's npm package (all MIT licensed): `tree-sitter-javascript` 0.25.0,
`tree-sitter-typescript` 0.23.2, `tree-sitter-rust` 0.24.0,
`tree-sitter-python` 0.25.0, `tree-sitter-json` 0.24.8, `tree-sitter-css`
0.25.0, `tree-sitter-go` 0.25.0, `tree-sitter-c` 0.24.1, `tree-sitter-cpp`
0.23.4, `tree-sitter-bash` 0.25.1, `tree-sitter-html` 0.23.2,
`tree-sitter-java` 0.23.5, `tree-sitter-ruby` 0.23.1, `tree-sitter-c-sharp`
0.24.0, `tree-sitter-php` 0.24.2, `@tree-sitter-grammars/tree-sitter-yaml`
0.7.1, `@tree-sitter-grammars/tree-sitter-toml` 0.7.0, `tree-sitter-swift`
0.7.1 and `tree-sitter-kotlin` 0.3.8.

## Grammars built here

`tree-sitter-swift` and `tree-sitter-kotlin` publish no `.wasm`, so theirs
are built from the npm package's sources and kept in the language folder
(fetched from this repository at a pinned commit, not built into Ovra),
with the grammar's license beside it (`LICENSE-grammar`, MIT). To build one
again, unpack the package and run, in its folder:

    npx tree-sitter-cli@0.26 build --wasm -o <language folder>/tree-sitter-<name>.wasm .

Its `language.json` names it as `<id>/<file>` instead of an npm path.
