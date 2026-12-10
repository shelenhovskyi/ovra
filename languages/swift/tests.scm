; Tests for the editor's run marks (docs/specs/editor-tests.md): XCTest's
; `func test…` in a class.
(class_body
  (function_declaration name: (simple_identifier) @test.name (#match? @test.name "^test")) @test)

(class_declaration name: (type_identifier) @scope.name) @scope
