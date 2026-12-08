use std::path::Path;

use serde_json::{Value, json};

use crate::protocol::agents::{SandboxNetwork, SandboxReport, SessionMode};
use crate::protocol::policy::{Policy, PolicyAction, PolicyRule};

const DIR: &str = "/w";

fn linux() -> SandboxReport {
    SandboxReport {
        name: "bubblewrap, Landlock, seccomp".into(),
        network: SandboxNetwork::Proxy,
        gaps: vec!["submodules added during a session".into()],
    }
}

fn quiet(rules: Vec<PolicyRule>) -> Policy {
    Policy {
        rules,
        quiet: true,
        ask_commands: false,
        unsandboxed: false,
        saved_answers: None,
        unsandboxed_commands: false,
        full_access: false,
        bypass: false,
        auto: false,
        new_tasks: None,
        suggested: false,
        levels: Vec::new(),
    }
}

fn allows_under(policy: &Policy, tool: &str, input: Value, mode: SessionMode) -> bool {
    let call = crate::fakes::tool(tool, input).call;
    super::allows(policy, tool, &call, Path::new(DIR), Some(&linux()), mode)
}

fn allows_in(tool: &str, input: Value, mode: SessionMode, sandbox: Option<&SandboxReport>) -> bool {
    let call = crate::fakes::tool(tool, input).call;
    super::allows(
        &quiet(Vec::new()),
        tool,
        &call,
        Path::new(DIR),
        sandbox,
        mode,
    )
}

fn allows(tool: &str, input: Value) -> bool {
    allows_in(tool, input, SessionMode::Isolated, Some(&linux()))
}

fn bash(command: &str) -> bool {
    allows("Bash", json!({ "command": command }))
}

#[test]
fn only_a_trusted_sandbox_with_a_limited_network_is_quiet() {
    let read = || json!({"file_path": "src/a.rs"});
    assert!(allows("Read", read()));
    let blocked = SandboxReport {
        network: SandboxNetwork::Blocked,
        ..linux()
    };
    assert!(allows_in(
        "Read",
        read(),
        SessionMode::Isolated,
        Some(&blocked)
    ));
    let open = SandboxReport {
        network: SandboxNetwork::Open,
        ..linux()
    };
    let seatbelt = SandboxReport {
        name: "Seatbelt".into(),
        ..linux()
    };
    let windows = SandboxReport {
        name: "Windows sandbox user".into(),
        ..linux()
    };
    // The Mac's sandbox is trusted as Linux's (ADR 0032).
    assert!(allows_in(
        "Read",
        read(),
        SessionMode::Isolated,
        Some(&seatbelt)
    ));
    for sandbox in [None, Some(&open), Some(&windows)] {
        assert!(
            !allows_in("Read", read(), SessionMode::Isolated, sandbox),
            "{sandbox:?}"
        );
    }
}

#[test]
fn reads_and_searches_stay_inside_the_folder_and_off_protected_paths() {
    assert!(allows("Read", json!({"file_path": "/w/src/a.rs"})));
    assert!(allows("Grep", json!({"pattern": "x"})));
    assert!(allows("Grep", json!({"pattern": "x", "path": "/w"})));
    assert!(allows("Glob", json!({"pattern": "*.rs", "path": "src"})));
    assert!(allows("Bash", json!({"command": "cat src/main*.rs"})));
    assert!(allows("Bash", json!({"command": "cat docs/guide-*.md"})));
    assert!(allows("WebSearch", json!({"query": "rust"})));
    for (tool, input) in [
        ("Read", json!({"file_path": "/etc/passwd"})),
        ("Read", json!({"file_path": "../other/a"})),
        ("Read", json!({"file_path": ".env"})),
        ("Read", json!({"file_path": "config/.env.local"})),
        ("Bash", json!({"command": "cat secrets/db.yml"})),
        // A glob that a secret's name can match.
        ("Bash", json!({"command": "cat .e*"})),
        ("Bash", json!({"command": "cat *.pem"})),
        ("Bash", json!({"command": "head config/*.p?m"})),
        ("Bash", json!({"command": "cat secrets*/x"})),
        ("Bash", json!({"command": "cat .[e]nv"})),
        ("Bash", json!({"command": "cat .env.l*"})),
        ("Bash", json!({"command": "cat .env_*"})),
        ("Bash", json!({"command": "cat server*.pem"})),
        ("Bash", json!({"command": "cat cert.p*"})),
        ("Bash", json!({"command": "cat prod*.tfvars"})),
        // A glob that names a secret by its fixed text.
        ("Bash", json!({"command": "cat src/cred*.rs"})),
        // A shell option cannot make `*` match hidden names first.
        ("Bash", json!({"command": "shopt -s dotglob; cat *.md"})),
        ("Read", json!({"file_path": ".git/config"})),
        ("Read", json!({"file_path": ".claude/settings.json"})),
        ("Grep", json!({"pattern": "x", "path": "/home"})),
        ("LS", json!({"path": ".."})),
    ] {
        assert!(!allows(tool, input.clone()), "{tool} {input}");
    }
}

#[test]
fn edits_stay_inside_the_folder_off_protected_and_git_paths() {
    let edit = |path: &str| json!({"file_path": path, "old_string": "a", "new_string": "b"});
    assert!(allows("Edit", edit("src/a.rs")));
    assert!(allows(
        "Write",
        json!({"file_path": "/w/notes.md", "content": ""})
    ));
    // In the person's checkout their own tools may run an edit before any
    // review; a research session changes nothing.
    for mode in [SessionMode::Direct, SessionMode::Research] {
        assert!(
            !allows_in("Edit", edit("src/a.rs"), mode, Some(&linux())),
            "{mode:?}"
        );
    }
    for path in [
        "/etc/hosts",
        "../a",
        ".git/hooks/pre-commit",
        "sub/.GIT./config",
        "GIT~1/config",
        "PACKAG~1.JSO",
        "CLAUDE.md",
        ".claude/settings.json",
        ".github/workflows/ci.yml",
    ] {
        assert!(!allows("Edit", edit(path)), "{path}");
    }
    assert!(!allows("Write", json!({"content": "x"})));
}

#[test]
fn commands_run_quietly_only_in_a_worktree() {
    assert!(bash("cargo test -p ovra-core 2>&1 | tail -n 20"));
    assert!(bash("npm test && npm run lint"));
    assert!(bash("rm -rf target"));
    assert!(bash("ls /usr/include > /dev/null"));
    for mode in [SessionMode::Direct, SessionMode::Research] {
        let bash = json!({"command": "cargo test"});
        assert!(!allows_in("Bash", bash, mode, Some(&linux())), "{mode:?}");
        let rm = json!({"file_path": "a"});
        assert!(!allows_in("Delete", rm, mode, Some(&linux())), "{mode:?}");
    }
    // Reading stays quiet in the person's checkout.
    let read = json!({"file_path": "src/a.rs"});
    assert!(allows_in("Read", read, SessionMode::Direct, Some(&linux())));
}

#[test]
fn with_the_switch_off_only_reads_inside_the_folder_are_quiet() {
    // Reads never ask, at any level (ADR 0019).
    let off = Policy::default();
    assert!(allows_under(
        &off,
        "Read",
        json!({"file_path": "a"}),
        SessionMode::Isolated
    ));
    assert!(allows_under(
        &off,
        "Glob",
        json!({"pattern": "src/**/*.rs"}),
        SessionMode::Isolated
    ));
    // What may read a folder's contents asks, keys and passwords too.
    for (tool, input) in [
        ("Bash", json!({"command": "grep -rn x src"})),
        ("Bash", json!({"command": "grep -rn API_KEY ."})),
        ("Bash", json!({"command": "cat src/a.rs"})),
        ("Grep", json!({"pattern": "token", "path": "."})),
        ("Read", json!({"file_path": ".ENV"})),
        ("Read", json!({"file_path": "config\\.env"})),
        ("Read", json!({"file_path": "/etc/passwd"})),
        ("Read", json!({"file_path": ".git/config"})),
        ("Edit", json!({"file_path": "src/a.rs"})),
        ("Bash", json!({"command": "npm test"})),
        ("Bash", json!({"command": "find . -delete"})),
        ("Bash", json!({"command": "cat a > b"})),
        ("WebFetch", json!({"url": "https://docs.rs/serde"})),
        ("Task", json!({"prompt": "x"})),
    ] {
        assert!(
            !allows_under(&off, tool, input.clone(), SessionMode::Isolated),
            "{tool} {input}"
        );
    }
}

#[test]
fn a_read_without_a_path_asks() {
    assert!(!allows("Read", json!({})));
    assert!(!allows("Read", json!({"file_path": 3})));
}

#[test]
fn deny_and_ask_rules_on_files_hold_for_every_tool_that_names_them() {
    let rule = |tool: &str, pattern: Option<&str>, action| PolicyRule {
        tool: tool.into(),
        pattern: pattern.map(str::to_owned),
        action,
        exact: false,
        from_approval: false,
        added_ms: None,
    };
    let policy = quiet(vec![
        rule("Read", Some(".env"), PolicyAction::Deny),
        rule("Edit", Some("keys/**"), PolicyAction::Ask),
        rule("Read", Some("src/**"), PolicyAction::Auto),
    ]);
    let quietly =
        |tool: &str, input: Value| allows_under(&policy, tool, input, SessionMode::Isolated);
    for (tool, input) in [
        ("Grep", json!({"pattern": ".", "path": ".env"})),
        ("Read", json!({"file_path": "/w/.env"})),
        ("Bash", json!({"command": "cat .env"})),
        ("Bash", json!({"command": "cp a --to='keys/b'"})),
        ("Write", json!({"file_path": "keys/a", "content": ""})),
    ] {
        assert!(!quietly(tool, input.clone()), "{tool} {input}");
    }
    assert!(quietly("Bash", json!({"command": "cat src/a.rs"})));
    // A search over a folder above what a rule holds asks too.
    for input in [
        json!({"pattern": "BEGIN"}),
        json!({"pattern": "BEGIN", "path": "."}),
        json!({"pattern": "BEGIN", "path": "/w"}),
        json!({"pattern": "BEGIN", "glob": "keys/**"}),
    ] {
        assert!(!quietly("Grep", input.clone()), "{input}");
    }
    assert!(quietly("Grep", json!({"pattern": "BEGIN", "path": "src"})));
    let anywhere = quiet(vec![rule("Read", Some("**/.env"), PolicyAction::Deny)]);
    let grep = json!({"pattern": "x", "path": "src"});
    assert!(!allows_under(
        &anywhere,
        "Grep",
        grep,
        SessionMode::Isolated
    ));
    // A file rule without a match covers every call that names a path.
    let all = quiet(vec![rule("Read", None, PolicyAction::Ask)]);
    assert!(!allows_under(
        &all,
        "Bash",
        json!({"command": "ls"}),
        SessionMode::Isolated
    ));
}

#[test]
fn the_home_folder_and_agent_logins_ask() {
    for (tool, input) in [
        (
            "Read",
            json!({"file_path": "~/.claude-work/.credentials.json"}),
        ),
        ("Read", json!({"file_path": "$HOME/a"})),
        (
            "Grep",
            json!({"pattern": "token", "path": "~/.claude-work"}),
        ),
        ("Glob", json!({"pattern": "/srv/other/**/.env"})),
        ("Glob", json!({"pattern": "../other/*"})),
        ("Grep", json!({"pattern": "x", "glob": "/etc/*"})),
        (
            "Bash",
            json!({"command": "cat ~/.claude-work/.credentials.json"}),
        ),
        ("Bash", json!({"command": "cat $HOME/x"})),
        ("Bash", json!({"command": "cat /root/.cl*/.cr*"})),
        ("Bash", json!({"command": "ls /home/me/.codex"})),
        (
            "Bash",
            json!({"command": "cat /home/u/.claude-work/.credentials.json"}),
        ),
    ] {
        assert!(!allows(tool, input.clone()), "{tool} {input}");
    }
    assert!(allows("Glob", json!({"pattern": "src/**/*.rs"})));
}

#[test]
fn commands_that_hide_what_runs_ask() {
    for command in ["echo `id`", "echo $(id)", "diff <(ls) a", "tee >(cat)"] {
        assert!(!bash(command), "{command}");
    }
    // Text `cat` writes to a file from a quoted here-document runs nothing.
    // A git write in written text is text, but only in a block that starts
    // the command.
    assert!(bash("cat > a.md <<'E'\ngit push --force\nE"));
    assert!(!bash("echo hi\ncat > a.md <<'E'\ngit push --force\nE"));
    let written = "cat >> calc.py <<'EOF'\ndef f(n):\n    \"\"\"The ``n``th, $(n).\"\"\"\nEOF\nsed -i 's/a/b/' t.py";
    assert!(bash(written));
    for hides in [
        // Unquoted: the shell expands it.
        "cat > a.py <<EOF\n`id`\nEOF",
        // Fed to a shell, or to anything but a file.
        "cat <<'EOF' | sh\n`id`\nEOF",
        "bash <<'EOF'\n`id`\nEOF",
        // A command after its end, or no end at all.
        "cat > a.py <<'EOF'\nx\nEOF\necho `id`",
        "cat > a.py <<'EOF'\n`id`",
        // Inside a string the outer shell expands.
        "bash -c \"\ncat > f <<'EOF'\n`id`\nEOF\n\"",
        // A target the check cannot read plainly.
        "cat > $(id) <<'EOF'\nx\nEOF",
        // Earlier lines that change what a block means.
        "cat <<X\ncat > a <<'Y'\n`id`\nY\nX",
        "echo hi # \"\necho \"\ncat > a <<'E'\n`id`\nE\n\"",
        "cat() { sh; }\ncat > a <<'E'\ngit push --force\necho `id`\nE",
        "export PATH=.:/usr/bin\ncat > a <<'E'\n`id`\nE",
        "sh -s \\\ncat > a <<'E'\ngit push --force\nE",
        // Line ends and spaces the shell does not split on.
        "cat > a <<'EOF'\r\nEOF\r\ngit push --force\necho `id`\nEOF",
        "cat > a <<'EOF'\u{b}\nEOF\u{b}\necho `id`\nEOF",
        "cat > a <<'EOF'\u{a0}\nEOF\u{a0}\necho `id`\nEOF",
    ] {
        assert!(!bash(hides), "{hides}");
    }
}

#[test]
fn git_runs_quietly_only_when_it_reads() {
    for command in [
        "git status",
        "git --no-pager log --oneline -5",
        "git -P diff HEAD~1",
        "git diff | head; git show HEAD:README.md",
        "/usr/bin/git blame src/a.rs",
    ] {
        assert!(bash(command), "{command}");
    }
    for command in [
        "git push",
        "git reset --hard",
        "git clean -fdx",
        "git checkout -- .",
        "git stash drop",
        "git commit --amend",
        "git -c alias.st=push st",
        "git -C .. status",
        "git",
        "ls; git push",
        "ls&&git push origin main",
        "\"git\" push",
        "g\\it push",
        "/usr/bin/git.exe push",
        "xargs git push",
        "sh -c 'git push'",
        "env git push",
    ] {
        assert!(!bash(command), "{command}");
    }
}

#[test]
fn commands_naming_protected_paths_ask() {
    for command in [
        "cat .git/config",
        "echo x >> CLAUDE.md",
        "echo x>CLAUDE.md",
        "cp a /w/.claude/settings.json",
        "sed -i s/a/b/ \".github/workflows/ci.yml\"",
        "cp a --target=.husky/pre-commit",
        "cat ./.GIT/HEAD",
    ] {
        assert!(!bash(command), "{command}");
    }
}

#[test]
fn fetches_go_only_to_named_hosts_nobody_else_receives_data_at() {
    let fetch = |url: &str| allows("WebFetch", json!({"url": url, "prompt": "x"}));
    assert!(fetch("https://docs.rs/serde"));
    for url in [
        "https://1.2.3.4/a",
        "http://localhost:3000",
        "https://gist.github.com/x",
        "https://raw.githubusercontent.com/a/b",
        "https://user@docs.rs/",
        "ftp://docs.rs/a",
        "docs.rs",
    ] {
        assert!(!fetch(url), "{url}");
    }
}

#[test]
fn other_tools_ask_and_helpers_do_not() {
    assert!(allows("TodoWrite", json!({"todos": []})));
    assert!(allows("Task", json!({"prompt": "x"})));
    assert!(!allows("mcp__github__create_issue", json!({})));
    assert!(!allows("SomethingNew", json!({})));
}

#[test]
fn asking_before_commands_keeps_reads_and_edits_quiet_and_asks_the_rest() {
    let policy = Policy {
        ask_commands: true,
        unsandboxed: false,
        saved_answers: None,
        ..quiet(Vec::new())
    };
    let under =
        |tool: &str, input: Value| allows_under(&policy, tool, input, SessionMode::Isolated);
    assert!(under("Read", json!({"file_path": "src/a.rs"})));
    assert!(under("Grep", json!({"pattern": "x"})));
    assert!(under(
        "Edit",
        json!({"file_path": "src/a.rs", "old_string": "a", "new_string": "b"})
    ));
    // Edits to what commands run ask, so an allowed command runs what was seen.
    for path in [
        "package.json",
        "sub/Makefile",
        ".github/workflows/ci.yml",
        "justfile",
    ] {
        let edit = json!({"file_path": path, "old_string": "a", "new_string": "b"});
        assert!(!under("Edit", edit), "{path}");
    }
    assert!(under(
        "Write",
        json!({"file_path": "src/app.js", "content": ""})
    ));
    assert!(!under("Bash", json!({"command": "cargo test"})));
    assert!(!under("Bash", json!({"command": "git commit -am x"})));
    // A command that only reads is a read.
    assert!(under("Bash", json!({"command": "git status"})));
    assert!(!under("WebFetch", json!({"url": "https://docs.rs/serde"})));
    // It only narrows quiet mode: without it only reads run quietly.
    let off = Policy {
        quiet: false,
        ..policy.clone()
    };
    assert!(!allows_under(
        &off,
        "Edit",
        json!({"file_path": "src/a.rs"}),
        SessionMode::Isolated
    ));
}

#[test]
fn commands_that_only_read_are_quiet_in_every_mode() {
    for mode in [
        SessionMode::Direct,
        SessionMode::Research,
        SessionMode::Isolated,
    ] {
        let grep = json!({"command": "grep -rn x src | head -20"});
        assert!(allows_in("Bash", grep, mode, Some(&linux())), "{mode:?}");
        let cat = json!({"command": "cat .env"});
        let rules = quiet(vec![PolicyRule {
            tool: "Read".into(),
            pattern: Some(".env".into()),
            action: PolicyAction::Deny,
            exact: false,
            from_approval: false,
            added_ms: None,
        }]);
        assert!(!allows_under(&rules, "Bash", cat, mode), "{mode:?}");
    }
}

#[test]
fn without_a_sandbox_only_the_persons_opt_in_is_quiet_and_only_for_reads() {
    let off = quiet(Vec::new());
    let on = Policy {
        unsandboxed: true,
        saved_answers: None,
        ..quiet(Vec::new())
    };
    let open = SandboxReport {
        network: SandboxNetwork::Open,
        ..linux()
    };
    let read = || json!({"file_path": "src/a.rs"});
    let grep = || json!({"command": "grep -n x src/a.rs"});
    for sandbox in [None, Some(&open)] {
        let call = |policy: &Policy, tool: &str, input: Value, mode: SessionMode| {
            let call = crate::fakes::tool(tool, input).call;
            super::allows(policy, tool, &call, Path::new(DIR), sandbox, mode)
        };
        assert!(!call(&off, "Read", read(), SessionMode::Direct));
        assert!(!call(&off, "Bash", grep(), SessionMode::Direct));
        assert!(call(&on, "Read", read(), SessionMode::Direct));
        assert!(call(&on, "Bash", grep(), SessionMode::Direct));
        let edit = json!({"file_path": "src/a.rs", "old_string": "a", "new_string": "b"});
        assert!(call(&on, "Edit", edit.clone(), SessionMode::Isolated));
        assert!(!call(&on, "Edit", edit, SessionMode::Direct));
        // Nothing that reaches past the folder or the network on its own.
        let manifest = json!({"file_path": "package.json", "old_string": "a", "new_string": "b"});
        assert!(!call(&on, "Edit", manifest, SessionMode::Isolated));
        let test = json!({"command": "cargo test"});
        assert!(!call(&on, "Bash", test, SessionMode::Isolated));
        let fetch = json!({"url": "https://docs.rs/serde"});
        assert!(!call(&on, "WebFetch", fetch, SessionMode::Isolated));
        let outside = json!({"file_path": "/etc/passwd"});
        assert!(!call(&on, "Read", outside, SessionMode::Direct));
    }
}

#[test]
fn file_rules_hold_for_what_a_reading_command_resolves() {
    let rule = |pattern: &str| PolicyRule {
        tool: "Read".into(),
        pattern: Some(pattern.into()),
        action: PolicyAction::Deny,
        exact: false,
        from_approval: false,
        added_ms: None,
    };
    let env = quiet(vec![rule(".env")]);
    let secrets = quiet(vec![rule("secrets/**")]);
    let run = |policy: &Policy, command: &str| {
        allows_under(
            policy,
            "Bash",
            json!({ "command": command }),
            SessionMode::Direct,
        )
    };
    assert!(!run(&env, "cat \"$PWD/.env\""));
    assert!(!run(&env, "cat .en?"));
    assert!(!run(&secrets, "cd secrets && cat key.pem"));
    assert!(!run(&secrets, "grep -rn key secrets"));
    assert!(!run(&secrets, "cat secret*/key.pem"));
    assert!(run(&secrets, "cat src/a.rs"));
    // A search with no path walks the whole folder.
    assert!(!run(&env, "grep -rn KEY"));
    assert!(!run(&env, "rg -uu KEY"));
}

#[test]
fn what_a_quiet_call_reaches_is_checked_on_disk_as_written() {
    let reached = |tool: &str, input: Value| {
        let call = crate::fakes::tool(tool, input).call;
        super::reached(Path::new(DIR), &call)
    };
    let bash = |command: &str| reached("Bash", json!({ "command": command }));
    // `..` after a link climbs from where the link leads.
    assert_eq!(bash("cat a/../x"), None);
    assert_eq!(bash("cat zz/..'/'.ssh/id_rsa"), None);
    assert_eq!(bash("cat zz/.\\./.ssh/id_rsa"), None);
    // A value of its own word the shell may expand into more operands.
    assert_eq!(bash("grep -e '' -e */id_rsa"), None);
    assert_eq!(reached("Read", json!({"file_path": "a/../x"})), None);
    // A glob the shell expands cannot be followed; a program's pattern can be left out.
    assert_eq!(bash("cat src/*"), None);
    assert_eq!(
        bash("grep -n x --include=*.swift src"),
        Some(vec!["x".to_owned(), "src".to_owned(), String::new()])
    );
    // Names as written, not folded: a link `Out` is looked up as `Out`.
    assert_eq!(
        reached("Read", json!({"file_path": "Out/x"})),
        Some(vec!["Out/x".to_owned()])
    );
}

#[test]
fn work_alone_without_a_sandbox_runs_commands_only_after_the_second_press() {
    let alone = |commands: bool, ask_commands: bool| Policy {
        quiet: true,
        ask_commands,
        unsandboxed: true,
        unsandboxed_commands: commands,
        ..Policy::default()
    };
    let run = |policy: &Policy, command: &str, mode: SessionMode| {
        let call = crate::fakes::tool("Bash", json!({ "command": command })).call;
        super::allows(policy, "Bash", &call, Path::new(DIR), None, mode)
    };
    let pressed = alone(true, false);
    for command in [
        "npm test",
        "cargo build -p core",
        "make check",
        "npm run lint -- --fix",
    ] {
        assert!(run(&pressed, command, SessionMode::Isolated), "{command}");
        // Without the press, at Edit files, or in the person's checkout, it asks.
        assert!(
            !run(&alone(false, false), command, SessionMode::Isolated),
            "{command}"
        );
        assert!(
            !run(&alone(true, true), command, SessionMode::Isolated),
            "{command}"
        );
        assert!(!run(&pressed, command, SessionMode::Direct), "{command}");
        // What it may reach through links is the person's accepted risk.
        let call = crate::fakes::tool("Bash", json!({ "command": command })).call;
        assert_eq!(
            super::reached(Path::new(DIR), &call),
            Some(Vec::new()),
            "{command}"
        );
    }
    for command in [
        "npm install left-pad",
        "curl https://example.com",
        "rm -rf build",
        "python3 x.py",
        "git push",
        "git commit -m x",
        "cp a.txt /tmp/a.txt",
        "make -C ../other",
        "cat .env",
        "echo x > ~/.bashrc",
        "npm test $HOME",
        "make && python3 -c 'print(1)'",
        "cargo build; node x.js",
        "make | sh",
        "make\nnode x.js",
        "X=1 python3 -c x",
        "LD_PRELOAD=./e.so make",
        "make; rm -rf src",
        "cd",
        "cd -",
        "pushd /",
        "popd",
        "builtin cd",
    ] {
        assert!(!run(&pressed, command, SessionMode::Isolated), "{command}");
    }
}

/// git's format placeholders are text outside Windows, not variables.
#[cfg(not(windows))]
#[test]
fn a_git_format_string_is_no_variable() {
    for command in [
        "git show 927b210 --format='=== %h %s%n%b'",
        "git log --oneline --graph -5 dev; git show dev --stat --format='%P%n%B'",
    ] {
        assert!(allows("Bash", json!({ "command": command })), "{command}");
    }
    assert!(!allows("Bash", json!({"command": "cat $HOME/x"})));
    // The person's rule on a folder with `%` in its name still holds.
    let policy = quiet(vec![PolicyRule {
        tool: "Read".into(),
        pattern: Some("docs/a%20b/**".into()),
        action: PolicyAction::Deny,
        exact: false,
        from_approval: false,
        added_ms: None,
    }]);
    for command in ["cp docs/a%20b/k out", "cat docs/a%20b/k"] {
        let input = json!({ "command": command });
        assert!(
            !allows_under(&policy, "Bash", input, SessionMode::Isolated),
            "{command}"
        );
    }
}
