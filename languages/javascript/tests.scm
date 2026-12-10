; Tests for the editor's run marks (docs/specs/editor-tests.md): Vitest's
; and Jest's `test(` and `it(` (`.only`, `.skip`, ...) with a plain name,
; inside `describe(` blocks.
(call_expression
  function: [(identifier) @_fn (member_expression object: (identifier) @_fn)]
  arguments: (arguments . [(string) (template_string)] @test.name)
  (#match? @_fn "^(test|it)$")) @test

(call_expression
  function: [(identifier) @_fn (member_expression object: (identifier) @_fn)]
  arguments: (arguments . [(string) (template_string)] @scope.name)
  (#eq? @_fn "describe")) @scope
