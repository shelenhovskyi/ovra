; Tests for the editor's run marks (docs/specs/editor-tests.md): `func TestX(`.
(function_declaration
  name: (identifier) @test.name
  (#match? @test.name "^Test([A-Z0-9_]|$)")
  (#not-eq? @test.name "TestMain")) @test
