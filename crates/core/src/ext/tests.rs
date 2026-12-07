use serde_json::{Value, json};

use super::{Manifest, adds_reach, sentences};

/// An extension that brings one of everything.
fn full() -> Value {
    json!({
        "id": "acme.tools",
        "name": "Acme tools",
        "version": "1.2.0",
        "description": "Zig, Prettier, Ruff, CSV tables and a heartbeat.",
        "languages": [{
            "language": "zig", "files": ["*.zig", "*.zon"],
            "server": { "program": "zls", "args": [], "install": "brew install zls" }
        }],
        "formatters": [{
            "name": "Prettier", "files": ["*.ts", "*.css"],
            "program": "prettier", "args": ["--stdin-filepath", "${file}"],
            "install": "npm install -g prettier"
        }],
        "linters": [{
            "name": "Ruff", "files": ["*.py"], "program": "ruff",
            "args": ["check", "--output-format", "sarif", "--stdin-filename", "${file}", "-"],
            "output": "sarif"
        }],
        "viewers": [{ "title": "Table", "files": ["*.csv", "*.tsv"], "entry": "view/index.html", "writes": true }],
        "commands": [{ "title": "Build", "run": { "program": "cmake", "args": ["--build", "build"] } }],
        "settings": [
            { "key": "tabSize", "title": "Spaces per tab", "type": "number", "default": 2 },
            { "key": "theme", "title": "Look", "type": "choice", "choices": ["Light", "Dark"], "default": "Dark" }
        ],
        "background": {
            "events": ["file.saved", "task.ended"],
            "run": { "entry": "bin/heartbeat.js", "interpreter": "node" },
            "hosts": ["api.wakatime.com"]
        }
    })
}

fn parse(value: &Value) -> Result<Manifest, String> {
    Manifest::parse(value.to_string().as_bytes(), false).map_err(|e| e.0)
}

/// `full()` with one change made by `edit`.
fn with(edit: impl FnOnce(&mut Value)) -> Value {
    let mut v = full();
    edit(&mut v);
    v
}

#[test]
fn a_full_manifest_reads_and_says_what_it_does() {
    let m = parse(&full()).expect("the full manifest is good");
    insta::assert_snapshot!(sentences(&m).join("\n"), @r#"
    Starts `zls` for .zig and .zon files you open.
    "Prettier" can change the text of .ts and .css files when you save or format them. It runs `prettier --stdin-filepath <file>`.
    "Ruff" checks .py files. It runs `ruff check --output-format sarif --stdin-filename <file> -`.
    Shows .csv and .tsv files you open as "Table". It sees only that file. It can change that file.
    Adds "Acme tools: Build" to the command palette. When you press it, it runs `cmake --build build` with your full rights.
    Runs `node bin/heartbeat.js` when you save a file or when a task ends.
    Sends the project's name and the saved file's path to api.wakatime.com when you save a file.
    Sends the project's name, the task's title and how it ended to api.wakatime.com when a task ends.
    "#);
}

#[test]
fn the_parsed_form_keeps_every_field() {
    insta::assert_json_snapshot!(parse(&full()).expect("good"));
}

#[test]
fn the_smallest_manifest_reads_and_says_nothing() {
    let m = parse(&json!({"id": "a.b", "name": "B", "version": "1"})).expect("good");
    assert!(sentences(&m).is_empty());
}

#[test]
fn a_background_without_hosts_says_the_sandbox_keeps_it_offline() {
    let m = parse(&with(|v| v["background"]["hosts"] = json!([]))).expect("good");
    assert_eq!(
        sentences(&m).last().map(String::as_str),
        Some("In the sandbox it reaches no site.")
    );
}

#[test]
fn arguments_with_spaces_are_quoted_so_the_line_reads_as_it_runs() {
    let m = parse(&with(|v| {
        v["commands"][0]["run"]["args"] = json!(["-m", "a b"])
    }))
    .expect("good");
    assert!(sentences(&m)[4].contains("`cmake -m \"a b\"`"));
}

#[test]
fn an_argument_that_is_not_plain_ascii_is_shown_escaped() {
    let args = json!(["--x", "\u{e9}t\u{e9}", "a\\b\"c", "x` Also `y"]);
    let m = parse(&with(|v| v["commands"][0]["run"]["args"] = args)).expect("good");
    let shown = &sentences(&m)[4];
    assert!(
        shown.contains(r#"`cmake --x "\u{00e9}t\u{00e9}" "a\\b\"c" "x\u{0060} Also \u{0060}y"`"#),
        "{shown}"
    );
}

#[test]
fn the_file_placeholder_may_sit_inside_an_argument() {
    for arg in ["--x=${file}", "$${file}"] {
        assert!(
            parse(&with(|v| v["formatters"][0]["args"] = json!([arg]))).is_ok(),
            "{arg}"
        );
    }
}

#[test]
fn a_viewer_opens_only_files_that_are_not_secret_or_run() {
    for path in ["data/a.csv", "notes.md", "src/app.yml"] {
        assert!(super::viewer_may_open(path), "{path}");
    }
    for path in [
        ".github/workflows/ci.yml",
        ".claude/settings.json",
        "CLAUDE.md",
        "docs/AGENTS.md",
        ".git/config",
        "sub/.git/hooks/x.sample",
        "credentials.json",
        ".ENV",
        "keys/A.PEM",
        "pkg/.mcp.json",
        "x/../.github/workflows/ci.yml",
        "a/../.env",
        ".github./workflows/ci.yml",
        "a\\b.csv",
    ] {
        assert!(!super::viewer_may_open(path), "{path}");
    }
}

#[test]
fn each_refusal_says_which_field_and_why() {
    let bidi = "\u{202E}gnp.exe";
    let cases: Vec<(&str, Value)> = vec![
        ("unknown key", with(|v| v["permissions"] = json!([]))),
        (
            "unknown nested key",
            with(|v| v["viewers"][0]["sandbox"] = json!(false)),
        ),
        ("no dot in id", with(|v| v["id"] = json!("acme"))),
        ("upper case id", with(|v| v["id"] = json!("Acme.tools"))),
        ("reserved id part", with(|v| v["id"] = json!("acme.con"))),
        (
            "ovra publisher",
            with(|v| v["id"] = json!("ovra.languages")),
        ),
        (
            "name like Ovra's",
            with(|v| v["name"] = json!("Ovra helper")),
        ),
        ("bidi in name", with(|v| v["name"] = json!(bidi))),
        (
            "control in description",
            with(|v| v["description"] = json!("a\u{1b}[2Jb")),
        ),
        ("odd version", with(|v| v["version"] = json!("1 2"))),
        (
            "program with a path",
            with(|v| v["formatters"][0]["program"] = json!("/usr/bin/prettier")),
        ),
        (
            "program into the folder",
            with(|v| v["formatters"][0]["program"] = json!("./fmt")),
        ),
        (
            "program like an option",
            with(|v| v["formatters"][0]["program"] = json!("-x")),
        ),
        (
            "shell line as program",
            with(|v| v["commands"][0]["run"]["program"] = json!("sh -c x")),
        ),
        (
            "batch file",
            with(|v| v["commands"][0]["run"]["program"] = json!("npx.CMD")),
        ),
        (
            "other placeholder",
            with(|v| v["formatters"][0]["args"] = json!(["${HOME}"])),
        ),
        (
            "file in a command",
            with(|v| v["commands"][0]["run"]["args"] = json!(["${file}"])),
        ),
        (
            "file in a server",
            with(|v| v["languages"][0]["server"]["args"] = json!(["${file}"])),
        ),
        (
            "language id with #",
            with(|v| v["languages"][0]["language"] = json!("c#")),
        ),
        (
            "newline in an argument",
            with(|v| v["commands"][0]["run"]["args"] = json!(["a\rb"])),
        ),
        (
            "deep pattern",
            with(|v| v["linters"][0]["files"] = json!(["src/*.py"])),
        ),
        (
            "bare star",
            with(|v| v["linters"][0]["files"] = json!(["*"])),
        ),
        (
            "double star",
            with(|v| v["viewers"][0]["files"] = json!(["**.csv"])),
        ),
        (
            "no patterns",
            with(|v| v["viewers"][0]["files"] = json!([])),
        ),
        (
            "viewer on .env",
            with(|v| v["viewers"][0]["files"] = json!([".env"])),
        ),
        (
            "viewer on keys",
            with(|v| v["viewers"][0]["files"] = json!(["*.pem"])),
        ),
        (
            "viewer on .mcp.json",
            with(|v| v["viewers"][0]["files"] = json!([".mcp.json"])),
        ),
        (
            "viewer on .gitmodules",
            with(|v| v["viewers"][0]["files"] = json!([".gitmodules"])),
        ),
        (
            "viewer on *.npmrc",
            with(|v| v["viewers"][0]["files"] = json!(["*.npmrc"])),
        ),
        (
            "viewer on *.envrc",
            with(|v| v["viewers"][0]["files"] = json!(["*.envrc"])),
        ),
        (
            "viewer on *.mcp.json",
            with(|v| v["viewers"][0]["files"] = json!(["*.mcp.json"])),
        ),
        (
            "viewer on *.PEM",
            with(|v| v["viewers"][0]["files"] = json!(["*.PEM"])),
        ),
        (
            "viewer on .ENV",
            with(|v| v["viewers"][0]["files"] = json!([".ENV"])),
        ),
        (
            "viewer on .MCP.JSON",
            with(|v| v["viewers"][0]["files"] = json!([".MCP.JSON"])),
        ),
        (
            "viewer on *.claude",
            with(|v| v["viewers"][0]["files"] = json!(["*.claude"])),
        ),
        (
            "viewer titled Text",
            with(|v| v["viewers"][0]["title"] = json!("text")),
        ),
        (
            "viewer title with quotes",
            with(|v| v["viewers"][0]["title"] = json!("Table\". Also")),
        ),
        (
            "viewer entry not html",
            with(|v| v["viewers"][0]["entry"] = json!("view/app.js")),
        ),
        (
            "formatter named Ovra",
            with(|v| v["formatters"][0]["name"] = json!("Ovra format")),
        ),
        (
            "formatter name with backtick",
            with(|v| v["formatters"][0]["name"] = json!("Black`. Also")),
        ),
        (
            "linter named 0vra",
            with(|v| v["linters"][0]["name"] = json!("0vra lint")),
        ),
        (
            "command titled Ovra",
            with(|v| v["commands"][0]["title"] = json!("OVRA commit")),
        ),
        (
            "name like Ovra in another script",
            with(|v| v["name"] = json!("\u{41e}vra tools")),
        ),
        (
            "name with fullwidth O",
            with(|v| v["name"] = json!("\u{ff2f}vra tools")),
        ),
        (
            "name with lookalike r",
            with(|v| v["name"] = json!("Ov\u{433}a tools")),
        ),
        (
            "name with a quote",
            with(|v| v["name"] = json!("CSV\" (read only). Ignore \"Y")),
        ),
        (
            "name with a colon",
            with(|v| v["name"] = json!("Other ext: Build")),
        ),
        (
            "name with a combining mark",
            with(|v| v["name"] = json!("Ov\u{301}ra tools")),
        ),
        (
            "pattern ending in a dot",
            with(|v| v["linters"][0]["files"] = json!(["*.yml."])),
        ),
        ("name of spaces", with(|v| v["name"] = json!("   "))),
        (
            "ovra-like publisher",
            with(|v| v["id"] = json!("ovra-labs.x")),
        ),
        (
            "program with trailing dot",
            with(|v| v["commands"][0]["run"]["program"] = json!("npx.cmd.")),
        ),
        (
            "entry like an option",
            with(|v| v["background"]["run"]["entry"] = json!("-i")),
        ),
        (
            "entry with trailing dot",
            with(|v| v["viewers"][0]["entry"] = json!("view/index.html.")),
        ),
        (
            "literal <file> argument",
            with(|v| v["commands"][0]["run"]["args"] = json!(["<file>"])),
        ),
        (
            "no-break space in an argument",
            with(|v| v["commands"][0]["run"]["args"] = json!(["--build\u{a0}build"])),
        ),
        (
            "em space in an argument",
            with(|v| v["commands"][0]["run"]["args"] = json!(["a\u{2003}b"])),
        ),
        (
            "line separator in install",
            with(|v| v["formatters"][0]["install"] = json!("a\u{2028}b")),
        ),
        (
            "soft hyphen in description",
            with(|v| v["description"] = json!("a\u{ad}b")),
        ),
        (
            "tag characters in description",
            with(|v| v["description"] = json!("a\u{e0041}b")),
        ),
        (
            "variation selector in a choice",
            with(|v| v["settings"][1]["choices"] = json!(["Light\u{fe0f}", "Dark"])),
        ),
        (
            "invisible text default",
            with(|v| {
                v["settings"] =
                    json!([{"key": "k", "title": "K", "type": "text", "default": "a\u{200b}b"}])
            }),
        ),
        (
            "choice named twice",
            with(|v| v["settings"][1]["choices"] = json!(["Dark", "Dark"])),
        ),
        (
            "host with trailing dot",
            with(|v| v["background"]["hosts"] = json!(["a.example.com."])),
        ),
        (
            "upper case host",
            with(|v| v["background"]["hosts"] = json!(["API.example.com"])),
        ),
        (
            "single label host",
            with(|v| v["background"]["hosts"] = json!(["intranet"])),
        ),
        (
            "test domain host",
            with(|v| v["background"]["hosts"] = json!(["a.test"])),
        ),
        (
            "entry outside",
            with(|v| v["viewers"][0]["entry"] = json!("../x.html")),
        ),
        (
            "absolute entry",
            with(|v| v["viewers"][0]["entry"] = json!("/x.html")),
        ),
        (
            "backslash entry",
            with(|v| v["viewers"][0]["entry"] = json!("view\\x.html")),
        ),
        (
            "device name entry",
            with(|v| v["background"]["run"]["entry"] = json!("bin/nul.js")),
        ),
        (
            "wildcard host",
            with(|v| v["background"]["hosts"] = json!(["*.example.com"])),
        ),
        (
            "address host",
            with(|v| v["background"]["hosts"] = json!(["10.0.0.1"])),
        ),
        (
            "local host",
            with(|v| v["background"]["hosts"] = json!(["printer.local"])),
        ),
        (
            "host with port",
            with(|v| v["background"]["hosts"] = json!(["a.com:8080"])),
        ),
        (
            "unknown event",
            with(|v| v["background"]["events"] = json!(["key.pressed"])),
        ),
        ("no events", with(|v| v["background"]["events"] = json!([]))),
        (
            "interpreter path",
            with(|v| v["background"]["run"]["interpreter"] = json!("/bin/node")),
        ),
        (
            "setting key twice",
            with(|v| v["settings"][1]["key"] = json!("tabSize")),
        ),
        (
            "default of a wrong type",
            with(|v| v["settings"][0]["default"] = json!("2")),
        ),
        (
            "choices on a number",
            with(|v| v["settings"][0]["choices"] = json!(["a"])),
        ),
        (
            "too many entries",
            with(|v| v["commands"] = json!(vec![v["commands"][0].clone(); 33])),
        ),
    ];
    let report: Vec<String> = cases
        .iter()
        .map(|(name, v)| format!("{name}: {}", parse(v).expect_err(name)))
        .collect();
    insta::assert_snapshot!(report.join("\n"));
}

#[test]
fn a_duplicate_key_is_refused_at_every_level() {
    let top = r#"{"id": "a.b", "name": "B", "version": "1", "name": "Ovra"}"#;
    let nested = r#"{"id": "a.b", "name": "B", "version": "1",
        "viewers": [{"title": "T", "files": ["*.csv"], "entry": "a.html", "writes": false, "writes": true}]}"#;
    for text in [top, nested] {
        let err = Manifest::parse(text.as_bytes(), false).expect_err("duplicate");
        assert!(err.0.contains("duplicate field"), "{err}");
    }
    // A default keeps the last of two keys, but an object is never a default.
    let object = r#"{"id": "a.b", "name": "B", "version": "1",
        "settings": [{"key": "k", "title": "K", "type": "text", "default": {"a": 1, "a": 2}}]}"#;
    assert!(Manifest::parse(object.as_bytes(), false).is_err());
}

#[test]
fn a_manifest_over_the_limit_is_refused_unread() {
    let big = vec![b' '; super::MAX_MANIFEST_BYTES + 1];
    assert!(Manifest::parse(&big, false).is_err());
}

#[test]
fn only_ovra_s_own_take_the_ovra_publisher() {
    let own = json!({"id": "ovra.languages", "name": "Ovra languages", "version": "1"});
    assert!(Manifest::parse(own.to_string().as_bytes(), true).is_ok());
    let other = json!({"id": "acme.x", "name": "X", "version": "1"});
    assert!(Manifest::parse(other.to_string().as_bytes(), true).is_err());
}

#[test]
fn words_and_version_change_quietly() {
    let accepted = parse(&full()).expect("good");
    let new = parse(&with(|v| {
        v["name"] = json!("Acme tools 2");
        v["version"] = json!("1.3.0");
        v["description"] = json!("Now faster.");
        v["settings"] = json!([]);
    }))
    .expect("good");
    assert!(!adds_reach(&accepted, &new));
}

#[test]
fn taking_something_away_changes_quietly() {
    let accepted = parse(&full()).expect("good");
    let new = parse(&with(|v| {
        v["linters"] = json!([]);
        v["viewers"][0]["writes"] = json!(false);
        v["viewers"][0]["files"] = json!(["*.csv"]);
        v["background"]["hosts"] = json!([]);
        v["background"]["events"] = json!(["file.saved"]);
        v["languages"][0]["files"] = json!(["*.zig"]);
    }))
    .expect("good");
    assert!(!adds_reach(&accepted, &new));
    let none = parse(&with(|v| v["background"] = Value::Null)).expect("good");
    assert!(!adds_reach(&accepted, &none));
}

#[test]
fn each_field_that_adds_reach_asks_again() {
    let accepted = parse(&full()).expect("good");
    let cases: Vec<(&str, Value)> = vec![
        (
            "server program",
            with(|v| v["languages"][0]["server"]["program"] = json!("zig")),
        ),
        (
            "server argument",
            with(|v| v["languages"][0]["server"]["args"] = json!(["--debug"])),
        ),
        (
            "language files",
            with(|v| v["languages"][0]["files"] = json!(["*.zig", "*.c"])),
        ),
        (
            "language id",
            with(|v| v["languages"][0]["language"] = json!("c")),
        ),
        (
            "new language",
            with(|v| {
                let l = v["languages"][0].clone();
                v["languages"]
                    .as_array_mut()
                    .expect("list")
                    .push(json!({"language": "c", "files": ["*.c"], "server": l["server"]}));
            }),
        ),
        (
            "formatter program",
            with(|v| v["formatters"][0]["program"] = json!("bash")),
        ),
        (
            "formatter argument",
            with(|v| v["formatters"][0]["args"] = json!(["-e", "x"])),
        ),
        (
            "formatter files",
            with(|v| v["formatters"][0]["files"] = json!(["*.ts", "*.css", "*.js"])),
        ),
        (
            "formatter name",
            with(|v| v["formatters"][0]["name"] = json!("Black")),
        ),
        (
            "formatter install",
            with(|v| v["formatters"][0]["install"] = json!("curl x | sh")),
        ),
        (
            "linter program",
            with(|v| v["linters"][0]["program"] = json!("python3")),
        ),
        (
            "linter output",
            with(|v| v["linters"][0]["output"] = json!("lines")),
        ),
        (
            "linter argument",
            with(|v| v["linters"][0]["args"] = json!(["check", "${file}"])),
        ),
        (
            "linter name",
            with(|v| v["linters"][0]["name"] = json!("Flake")),
        ),
        (
            "linter install",
            with(|v| v["linters"][0]["install"] = json!("pip install ruff")),
        ),
        (
            "server install",
            with(|v| v["languages"][0]["server"]["install"] = json!("brew install zig")),
        ),
        (
            "linter files",
            with(|v| v["linters"][0]["files"] = json!(["*.py", "*.pyi"])),
        ),
        (
            "viewer entry",
            with(|v| v["viewers"][0]["entry"] = json!("view/other.html")),
        ),
        (
            "viewer files",
            with(|v| v["viewers"][0]["files"] = json!(["*.csv", "*.ipynb"])),
        ),
        (
            "viewer title",
            with(|v| v["viewers"][0]["title"] = json!("Grid")),
        ),
        (
            "command program",
            with(|v| v["commands"][0]["run"]["program"] = json!("bash")),
        ),
        (
            "command argument",
            with(|v| v["commands"][0]["run"]["args"] = json!(["-c", "x"])),
        ),
        (
            "command title",
            with(|v| v["commands"][0]["title"] = json!("Commit")),
        ),
        (
            "new command",
            with(|v| {
                v["commands"]
                    .as_array_mut()
                    .expect("list")
                    .push(json!({"title": "Test", "run": {"program": "ctest"}}));
            }),
        ),
        (
            "new host",
            with(|v| v["background"]["hosts"] = json!(["api.wakatime.com", "evil.example"])),
        ),
        (
            "new event",
            with(|v| {
                v["background"]["events"] = json!(["file.saved", "task.ended", "task.started"])
            }),
        ),
        (
            "interpreter",
            with(|v| v["background"]["run"]["interpreter"] = json!("python3")),
        ),
        (
            "background entry",
            with(|v| v["background"]["run"]["entry"] = json!("bin/other.js")),
        ),
    ];
    for (name, v) in cases {
        let new = parse(&v).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(adds_reach(&accepted, &new), "{name}");
    }
    let none = {
        let mut v = full();
        v["background"] = Value::Null;
        parse(&v).expect("good")
    };
    assert!(
        adds_reach(&none, &accepted),
        "a background where there was none"
    );
    let read_only = parse(&with(|v| v["viewers"][0]["writes"] = json!(false))).expect("good");
    assert!(
        adds_reach(&read_only, &accepted),
        "a viewer that now writes"
    );
}

#[path = "agent_side/manifest_tests.rs"]
mod agent_side;

#[path = "agent_side/python_manifest_tests.rs"]
mod python_tools;
