use super::*;

const FILE: Checked<'static> = Checked {
    rel: "src/app.py",
    abs: "/work/a/src/app.py",
    uri: "file:///work/a/src/app.py",
};

#[test]
fn ovra_s_own_extension_reads_and_serves_the_common_languages() {
    let m = builtin();
    assert_eq!(m.id, BUILTIN);
    let languages: Vec<&str> = m.languages.iter().map(|l| l.language.as_str()).collect();
    assert_eq!(
        languages,
        [
            "rust",
            "typescript",
            "python",
            "python",
            "json",
            "css",
            "go",
            "swift",
            "kotlin",
            "ruby",
            "bash",
            "yaml",
            "html",
            "toml",
            "c",
            "cpp"
        ]
    );
    let formatters: Vec<&str> = m.formatters.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        formatters,
        [
            "Prettier",
            "Ruff",
            "Black",
            "rustfmt",
            "gofmt",
            "clang-format",
            "shfmt"
        ]
    );
    assert_eq!(m.linters.len(), 1);
    assert_eq!(m.linters[0].output, LintOutput::Sarif);
}

#[test]
fn patterns_match_an_extension_or_an_exact_name() {
    let patterns = vec!["*.py".to_owned(), "Makefile".to_owned()];
    for name in ["app.py", ".py", "Makefile"] {
        assert!(files_match(&patterns, name), "{name}");
    }
    for name in ["app.pyc", "app.PY", "makefile", "py"] {
        assert!(!files_match(&patterns, name), "{name}");
    }
}

#[test]
fn the_file_placeholder_becomes_the_absolute_path() {
    let args = ["--stdin-filepath", "${file}", "--x=${file}", "-"].map(String::from);
    assert_eq!(
        substitute(&args, "/work/a/b c.ts"),
        [
            "--stdin-filepath",
            "/work/a/b c.ts",
            "--x=/work/a/b c.ts",
            "-"
        ]
    );
}

#[test]
fn sarif_results_for_the_file_are_kept() {
    let sarif = serde_json::json!({
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": { "name": "ruff" } },
            "results": [
                {
                    "ruleId": "F401",
                    "level": "error",
                    "message": { "text": "`os` imported but unused" },
                    "locations": [{ "physicalLocation": {
                        "artifactLocation": { "uri": "file:///work/a/src/app.py" },
                        "region": { "startLine": 1, "startColumn": 8, "endLine": 1, "endColumn": 10 }
                    }}]
                },
                {
                    "ruleId": "E501",
                    "message": { "text": "Line too long" },
                    "locations": [{ "physicalLocation": {
                        "artifactLocation": { "uri": "src/app.py" },
                        "region": { "startLine": 3 }
                    }}]
                },
                {
                    "level": "note",
                    "message": { "text": "about the input" }
                },
                {
                    "ruleId": "F401",
                    "message": { "text": "another file" },
                    "locations": [{ "physicalLocation": {
                        "artifactLocation": { "uri": "file:///work/a/src/other.py" },
                        "region": { "startLine": 1 }
                    }}]
                },
                { "message": { "text": " " } }
            ]
        }]
    });
    let bytes = sarif.to_string().into_bytes();
    let found = parse(LintOutput::Sarif, &bytes, false, FILE, "Ruff");
    insta::assert_json_snapshot!(found);
    assert!(parse(LintOutput::Sarif, &bytes, true, FILE, "Ruff").is_empty());
    assert!(parse(LintOutput::Sarif, b"not json", false, FILE, "Ruff").is_empty());
}

#[test]
fn lines_for_the_file_are_kept() {
    let out = "\
src/app.py:3:5: error: undefined name 'x'
/work/a/src/app.py:7:1: warning: unused variable
-:9: note: from stdin, no column
./src/app.py:2:1: a message with no severity
src/other.py:1:1: error: another file
not a finding
src/app.py:x:1: error: no line
C:\\work\\a\\src\\app.py:4:2: error: a Windows path elsewhere
src/app.py:11:3: error: cut in the mid";
    let found = parse(LintOutput::Lines, out.as_bytes(), true, FILE, "Lint");
    insta::assert_json_snapshot!(found);
    let whole = parse(LintOutput::Lines, out.as_bytes(), false, FILE, "Lint");
    assert_eq!(whole.len(), found.len() + 1);
}

#[test]
fn a_windows_path_keeps_its_drive_colon() {
    let file = Checked {
        rel: "src/app.py",
        abs: "C:\\work\\a\\src\\app.py",
        uri: "file:///C:/work/a/src/app.py",
    };
    let found = parse(
        LintOutput::Lines,
        b"C:\\work\\a\\src\\app.py:4:2: error: here",
        false,
        file,
        "Lint",
    );
    assert_eq!(
        found.iter().map(|d| (d.line, d.column)).collect::<Vec<_>>(),
        [(4, Some(2))]
    );
}

#[test]
fn findings_are_bounded_and_show_no_hidden_characters() {
    let many = "src/app.py:1: x\n".repeat(MAX_FINDINGS + 5);
    let found = parse(LintOutput::Lines, many.as_bytes(), false, FILE, "Lint");
    assert_eq!(found.len(), MAX_FINDINGS);
    let results: Vec<_> = (0..MAX_FINDINGS + 5)
        .map(|_| serde_json::json!({"message": {"text": "x"}}))
        .collect();
    let sarif = serde_json::json!({"runs": [{"results": results}]}).to_string();
    let found = parse(LintOutput::Sarif, sarif.as_bytes(), false, FILE, "Lint");
    assert_eq!(found.len(), MAX_FINDINGS);

    // A message past 1 KiB is cut on a character's edge.
    let long = "\u{e9}".repeat(MAX_TEXT);
    let sarif = serde_json::json!({"runs": [{"results": [
        {"ruleId": format!("R\u{202E}1{}", "9".repeat(2 * MAX_TEXT)), "message": {"text": long}},
        {"ruleId": "\u{200B}", "message": {"text": "a\u{202E}b\nc\u{1b}[2Jd\u{FEFF}"}},
        {"message": {"text": "\u{200B}\u{2028}"}},
    ]}]})
    .to_string();
    let found = parse(LintOutput::Sarif, sarif.as_bytes(), false, FILE, "Lint");
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].message, "\u{e9}".repeat(MAX_TEXT / 2));
    let code = found[0].code.as_deref().unwrap_or_default();
    assert_eq!((code.len(), &code[..3]), (MAX_TEXT, "R19"));
    assert_eq!(found[1].message, "ab c[2Jd");
    assert_eq!(found[1].code, None);
    let line = "src/app.py:2: error: a\u{2066}b\tc";
    let found = parse(LintOutput::Lines, line.as_bytes(), false, FILE, "Lint");
    assert_eq!(found[0].message, "ab c");
}
