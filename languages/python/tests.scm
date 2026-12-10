; Tests for the editor's run marks (docs/specs/editor-tests.md): pytest's
; `def test…`, in `class Test…`.
(function_definition name: (identifier) @test.name (#match? @test.name "^test")) @test

(class_definition name: (identifier) @scope.name (#match? @scope.name "^Test")) @scope
