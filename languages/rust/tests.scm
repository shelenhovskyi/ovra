; Tests for the editor's run marks (docs/specs/editor-tests.md): a fn with
; `#[test]` or `#[<path>::test]` among the attributes above it.
((attribute_item (attribute [(identifier) (scoped_identifier)] @_attr))
  .
  [(attribute_item) (line_comment) (block_comment)]*
  .
  (function_item name: (identifier) @test.name) @test
  (#match? @_attr "(^|::)test$"))

(mod_item name: (identifier) @scope.name) @scope
