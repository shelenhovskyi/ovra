use std::path::Path;

use serde_json::json;

use super::*;
use crate::protocol::agents::SandboxNetwork;

const WORK: &str = crate::test_path!("/work/a");

fn proxy() -> SandboxReport {
    SandboxReport {
        name: "bubblewrap".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    }
}

/// What an approval of `command` offers, in a trusted sandbox: the exact
/// rule, the prefix rule, or why none.
fn offered(command: &str) -> String {
    let call = crate::fakes::tool("Bash", json!({"command": command})).call;
    let offer = offer(
        &Policy::default(),
        "Bash",
        &call,
        Path::new(WORK),
        Some(&proxy()),
    );
    let rule = |r: Option<PolicyRule>| r.map_or("-".to_owned(), |r| super::super::text(&r));
    match offer.refused {
        Some(why) => format!("{command}: refused {}", json!(why)),
        None => format!("{command}: {} / {}", rule(offer.exact), rule(offer.prefix)),
    }
}

#[test]
fn always_allow_offers_exact_and_prefix_rules_and_never_the_excluded_kinds() {
    let commands = [
        "cargo test -p core",
        "cargo test",
        "npm run build",
        "ls -la src",
        "make",
        "npm install left-pad",
        "pnpm add -D vitest",
        "cargo add serde",
        "pip install requests",
        "npx prisma migrate dev",
        "rails db:migrate",
        "psql -c select",
        "docker compose up",
        "curl https://example.com",
        "wget example.com",
        "cat https://example.com/x",
        "python3 manage.py test",
        "node scripts/build.js",
        "bash -c ls",
        "git push origin main",
        "git commit -m wip",
        "git status",
        "rm -rf target",
        "find . -name x -delete",
        "mytool --password hunter2",
        "deploy --token abc",
        "cat .env",
        "head -n 3 config/id_rsa.pub",
        "cargo -q test",
        "npm --silent run build",
        "npm --prefix lib install",
        "npm exec cowsay",
        "pnpm dlx create-app",
        "cargo publish --dry-run",
        "bundle install",
        "mvn install",
        "git log --output=out.txt",
        "git -c core.pager=x log",
        "cargo test tokenizer",
        "deploy --db-password x",
        "npm x cowsay",
        "npm create vite app",
        "npm init react-app x",
        "go run github.com/x/y@latest",
        "go run ./cmd/tool -v",
        "uv run --with pkg x.py",
        "npm isntall left-pad",
        "npm test -- --reporter x",
        "npm audit fix --force",
        "mytool --api-key abc",
        "mytool --access_key abc",
        "git cat-file --filters HEAD:a",
        "npm -- install left-pad",
    ];
    let table: Vec<String> = commands.iter().map(|c| offered(c)).collect();
    insta::assert_snapshot!(table.join("\n"), @r#"
    cargo test -p core: Bash(cargo test -p core) / Bash(cargo test)
    cargo test: Bash(cargo test) / -
    npm run build: Bash(npm run build) / Bash(npm run)
    ls -la src: Bash(ls -la src) / -
    make: Bash(make) / -
    npm install left-pad: refused "installs"
    pnpm add -D vitest: refused "installs"
    cargo add serde: refused "installs"
    pip install requests: refused "installs"
    npx prisma migrate dev: refused "interpreter"
    rails db:migrate: refused "changes_data"
    psql -c select: refused "changes_data"
    docker compose up: refused "changes_data"
    curl https://example.com: refused "network"
    wget example.com: refused "network"
    cat https://example.com/x: refused "network"
    python3 manage.py test: refused "interpreter"
    node scripts/build.js: refused "interpreter"
    bash -c ls: refused "interpreter"
    git push origin main: refused "git_write"
    git commit -m wip: refused "git_write"
    git status: Bash(git status) / -
    rm -rf target: refused "deletes"
    find . -name x -delete: refused "deletes"
    mytool --password hunter2: refused "secret"
    deploy --token abc: refused "secret"
    cat .env: refused "secret"
    head -n 3 config/id_rsa.pub: refused "secret"
    cargo -q test: Bash(cargo -q test) / -
    npm --silent run build: Bash(npm --silent run build) / -
    npm --prefix lib install: refused "installs"
    npm exec cowsay: refused "interpreter"
    pnpm dlx create-app: refused "interpreter"
    cargo publish --dry-run: refused "network"
    bundle install: refused "installs"
    mvn install: refused "installs"
    git log --output=out.txt: refused "git_write"
    git -c core.pager=x log: refused "git_write"
    cargo test tokenizer: Bash(cargo test tokenizer) / Bash(cargo test)
    deploy --db-password x: refused "secret"
    npm x cowsay: refused "interpreter"
    npm create vite app: refused "interpreter"
    npm init react-app x: refused "interpreter"
    go run github.com/x/y@latest: refused "interpreter"
    go run ./cmd/tool -v: Bash(go run ./cmd/tool -v) / Bash(go run)
    uv run --with pkg x.py: refused "interpreter"
    npm isntall left-pad: refused "installs"
    npm test -- --reporter x: Bash(npm test -- --reporter x) / Bash(npm test)
    npm audit fix --force: refused "installs"
    mytool --api-key abc: refused "secret"
    mytool --access_key abc: refused "secret"
    git cat-file --filters HEAD:a: refused "git_write"
    npm -- install left-pad: refused "installs"
    "#);
}

#[test]
fn a_prefix_rule_allows_only_commands_as_narrow_as_an_exact_one() {
    let rule = PolicyRule {
        tool: "Bash".into(),
        pattern: Some("cat".into()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    };
    let policy = Policy {
        rules: vec![rule],
        ..Policy::default()
    };
    let decide = |command: &str| {
        let call = crate::fakes::tool("Bash", json!({"command": command})).call;
        super::super::decide(&policy, "Bash", &call, Path::new(WORK), Some(&proxy())).is_some()
    };
    assert!(decide("cat src/a.rs"));
    // Nor a kind never offered, written after a prefix rule.
    let wide = |pattern: &str, command: &str| {
        let policy = Policy {
            rules: vec![PolicyRule {
                pattern: Some(pattern.into()),
                ..policy.rules[0].clone()
            }],
            ..Policy::default()
        };
        let call = crate::fakes::tool("Bash", json!({"command": command})).call;
        super::super::decide(&policy, "Bash", &call, Path::new(WORK), Some(&proxy())).is_some()
    };
    assert!(wide("cargo", "cargo test -p core"));
    for (pattern, command) in [
        ("cargo", "cargo install ripgrep"),
        ("cargo", "cargo publish"),
        ("npm", "npm install left-pad"),
        ("npm", "npm exec cowsay"),
        ("pnpm", "pnpm dlx create-app"),
        ("npm run", "npm run build --token=x"),
        ("git log", "git log --output=out.txt"),
        ("go run", "go run github.com/x/y@latest"),
        ("npm x", "npm x cowsay"),
    ] {
        assert!(!wide(pattern, command), "{pattern}: {command}");
    }
    for outside in [
        "cat /home/me/.ssh/id_rsa",
        "cat ~/.aws/credentials",
        "cat ../other/.env",
        "cat .env",
        "cat $HOME/x",
        "cat src/*.rs",
    ] {
        assert!(!decide(outside), "{outside}");
    }
}

#[test]
fn where_saved_answers_do_not_count_the_offer_needs_them_turned_on() {
    let call = crate::fakes::tool("Bash", json!({"command": "cargo test -p core"})).call;
    let off = offer(&Policy::default(), "Bash", &call, Path::new(WORK), None);
    assert!(off.needs_saved_answers && off.exact.is_some() && off.prefix.is_some());
    let on = Policy {
        saved_answers: Some(true),
        ..Policy::default()
    };
    let counted = offer(&on, "Bash", &call, Path::new(WORK), None);
    assert_eq!(
        counted,
        Offer {
            needs_saved_answers: false,
            ..off
        }
    );
    // Never offered stays never offered.
    let install = crate::fakes::tool("Bash", json!({"command": "npm install x"})).call;
    let refused = offer(&Policy::default(), "Bash", &install, Path::new(WORK), None);
    assert!(!refused.needs_saved_answers && refused.exact.is_none());
}

#[test]
fn an_mcp_tool_offers_itself_and_its_server_but_never_ovras_own() {
    let offered = |tool: &str| {
        let call = crate::fakes::tool(tool, json!({"x": 1})).call;
        let offer = offer(
            &Policy::default(),
            tool,
            &call,
            Path::new(WORK),
            Some(&proxy()),
        );
        let rule = |r: Option<PolicyRule>| r.map_or("-".to_owned(), |r| super::super::text(&r));
        format!("{} / {}", rule(offer.exact), rule(offer.prefix))
    };
    assert_eq!(
        offered("mcp__xcode__DeviceInteractionStartSession"),
        "mcp__xcode__DeviceInteractionStartSession / mcp__xcode"
    );
    assert_eq!(offered("mcp__ovra__spawn_agent"), "- / -");
    assert_eq!(offered("SomeNewTool"), "- / -");
}
