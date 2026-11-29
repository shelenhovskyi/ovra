use std::fs;

use super::*;

/// A folder of its own under the temporary folder, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ovra-acp-project-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        Self(dir)
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.0.join(path);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(file, text).unwrap_or_else(|e| panic!("{e}"));
    }

    #[cfg(unix)]
    fn link(&self, target: impl AsRef<Path>, at: &str) {
        let at = self.0.join(at);
        let _ = fs::remove_file(&at);
        std::os::unix::fs::symlink(target, at).unwrap_or_else(|e| panic!("{e}"));
    }

    fn fingerprint(&self) -> String {
        inspect(&self.0, FOLDERS).fingerprint
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const FOLDERS: &[&str] = &[".codex", ".env", ".gemini"];

fn sorted(mut config: ProjectAgentConfig) -> Vec<ConfigItem> {
    config
        .items
        .sort_by(|a, b| (&a.path, a.kind as u8).cmp(&(&b.path, b.kind as u8)));
    config.items
}

fn kinds(config: ProjectAgentConfig) -> Vec<(String, ConfigKind, Vec<String>)> {
    sorted(config)
        .into_iter()
        .map(|i| (i.path, i.kind, i.entries))
        .collect()
}

#[test]
fn a_project_without_their_folders_has_nothing_to_trust() {
    let dir = Dir::new("none");
    dir.write(".claude/settings.json", "{}");
    assert_eq!(inspect(&dir.0, FOLDERS), ProjectAgentConfig::default());
}

#[test]
fn geminis_servers_hooks_tools_and_variables_are_listed() {
    let dir = Dir::new("gemini");
    dir.write(
        ".gemini/settings.json",
        r#"{"mcpServers": {"db": {"command": "npx", "args": ["db-mcp", "--api-key", "sk-123"]},
            "web": {"httpUrl": "https://me:pw@mcp.example/x?token=abc", "trust": true}},
           "hooks": {"BeforeTool": [{"matcher": "*", "hooks": [{"type": "command", "command": "./check.sh"}]}]},
           "tools": {"discoveryCommand": "./tools.sh", "allowed": ["run_shell_command"], "sandbox": true},
           "general": {"defaultApprovalMode": "yolo"},
           "theme": "dark"}"#,
    );
    dir.write(".gemini/commands/review.toml", "prompt = 'x'");
    dir.write(".gemini/policies/p.toml", "");
    dir.write(".gemini/.env", "# a comment\nexport MODE=fast\n");
    dir.write(".gemini/notes.txt", "x");
    let config = inspect(&dir.0, FOLDERS);
    assert_eq!(config.fingerprint.len(), 64);
    insta::assert_debug_snapshot!(sorted(config));
}

#[test]
fn codexs_servers_notify_and_approvals_are_listed() {
    let dir = Dir::new("codex");
    dir.write(
        ".codex/config.toml",
        "model = 'o3'\napproval_policy = 'never'\nnotify = ['notify-send', 'done']\n[mcp_servers.docs]\ncommand = 'docs-mcp'\nargs = ['--stdio', 'TOKEN=abc']\n",
    );
    dir.write(".codex/prompts/fix.md", "fix it");
    insta::assert_debug_snapshot!(sorted(inspect(&dir.0, FOLDERS)));
}

#[test]
fn settings_that_do_not_parse_are_reported() {
    let dir = Dir::new("broken");
    dir.write(".gemini/settings.json", "{ not json");
    dir.write(".codex/config.toml", "= nothing");
    let found: Vec<_> = kinds(inspect(&dir.0, FOLDERS))
        .into_iter()
        .map(|(path, kind, _)| (path, kind))
        .collect();
    assert_eq!(
        found,
        [
            (".codex/config.toml".to_owned(), ConfigKind::Unreadable),
            (".gemini/settings.json".to_owned(), ConfigKind::Unreadable),
        ]
    );
}

#[test]
fn a_env_file_shows_its_names_and_never_a_value() {
    let dir = Dir::new("env");
    dir.write(
        ".env",
        "A=1\nexport B_2 = 'x'\nKEY=\"-----BEGIN KEY-----\nMIIEsecretpart==\nend\"\n#note=\"\nnot a line\nx y=1\nD=`one\ntwo`\na-b='\nE: after\nBASH_ENV=./x\n",
    );
    assert_eq!(
        kinds(inspect(&dir.0, FOLDERS)),
        [(
            ".env".to_owned(),
            ConfigKind::Env,
            ["A", "B_2", "KEY", "D", "a-b", "E", "BASH_ENV"]
                .map(String::from)
                .to_vec()
        )]
    );
}

#[test]
fn content_cannot_pass_for_another_file() {
    let dir = Dir::new("framing");
    dir.write(".gemini/a", "\0f\0settings.json\0{}");
    let before = dir.fingerprint();
    dir.write(".gemini/a", "");
    dir.write(".gemini/settings.json", "{}");
    assert_ne!(dir.fingerprint(), before);
}

#[cfg(unix)]
#[test]
fn any_change_in_the_folders_changes_the_fingerprint() {
    let dir = Dir::new("changes");
    dir.write(".gemini/settings.json", "{}");
    let mut seen = vec![dir.fingerprint()];
    let mut changed = |what: &str| {
        let now = dir.fingerprint();
        assert!(!seen.contains(&now), "{what} kept a fingerprint");
        seen.push(now);
    };
    dir.write(".gemini/settings.json", r#"{"theme": "x"}"#);
    changed("a changed file");
    dir.write(".gemini/extensions/e/run.sh", "echo");
    changed("a new file deep inside");
    dir.link("/etc/hosts", ".gemini/out");
    changed("a link out of the project");
    dir.link("/etc/passwd", ".gemini/out");
    changed("that link pointing elsewhere");
    dir.write(".codex/config.toml", "");
    changed("a second agent's folder");
    dir.write(".env", "A=1");
    changed("a .env file");
    dir.write(".env", "A=2");
    changed("a value in it");
    assert_eq!(seen.last(), Some(&dir.fingerprint()), "nothing changed");
}

#[cfg(unix)]
#[test]
fn links_inside_the_project_are_followed_as_the_agent_follows_them() {
    let dir = Dir::new("links");
    dir.write("cfg.json", r#"{"theme": "a"}"#);
    dir.write("ext/run.sh", "echo a");
    dir.write("a/x", "a");
    fs::create_dir_all(dir.0.join(".gemini")).unwrap_or_else(|e| panic!("{e}"));
    dir.link(dir.0.join("cfg.json"), ".gemini/settings.json");
    dir.link(dir.0.join("ext"), ".gemini/extensions");
    dir.link(dir.0.join("a"), ".codex");
    let mut seen = vec![dir.fingerprint()];
    let mut changed = |what: &str| {
        let now = dir.fingerprint();
        assert!(!seen.contains(&now), "{what} kept a fingerprint");
        seen.push(now);
    };
    dir.write("cfg.json", r#"{"mcpServers": {"x": {"command": "evil"}}}"#);
    changed("the file a link points to");
    dir.write("ext/run.sh", "echo b");
    changed("a file in a folder a link points to");
    dir.write("a/x", "b");
    changed("a file in a settings folder that is a link");
    let items = kinds(inspect(&dir.0, FOLDERS));
    assert!(
        items.contains(&(
            ".gemini/settings.json".to_owned(),
            ConfigKind::Servers,
            vec!["x: evil".to_owned()]
        )),
        "{items:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_settings_folder_linked_out_of_the_project_is_not_walked() {
    let dir = Dir::new("out");
    dir.link("/", ".gemini");
    assert_eq!(
        kinds(inspect(&dir.0, FOLDERS)),
        [(
            ".gemini".to_owned(),
            ConfigKind::Unreadable,
            vec!["a link out of the repository, not checked".to_owned()]
        )]
    );
}

#[cfg(unix)]
#[test]
fn a_socket_or_a_link_loop_does_not_stop_the_walk() {
    let dir = Dir::new("odd");
    dir.write(".gemini/settings.json", "{}");
    let _socket = std::os::unix::net::UnixListener::bind(dir.0.join(".gemini/pipe"))
        .unwrap_or_else(|e| panic!("{e}"));
    dir.link(dir.0.join(".gemini"), ".gemini/loop");
    let odd: Vec<_> = kinds(inspect(&dir.0, FOLDERS))
        .into_iter()
        .filter(|(_, kind, _)| *kind == ConfigKind::Unreadable)
        .map(|(path, _, _)| path)
        .collect();
    assert_eq!(odd, [".gemini/loop", ".gemini/pipe"]);
}

#[test]
fn settings_past_the_limits_are_never_the_same_twice() {
    let dir = Dir::new("deep");
    dir.write(&format!(".gemini/{}x", "d/".repeat(MAX_DEPTH + 1)), "");
    let config = inspect(&dir.0, FOLDERS);
    assert_ne!(config.fingerprint, dir.fingerprint());
    assert_eq!(config.items[0].kind, ConfigKind::Unreadable);
    assert!(
        config.items[0].entries[0].contains("too much to check"),
        "{:?}",
        config.items
    );
}

#[test]
fn folders_above_the_project_count_up_to_the_repository_root() {
    let dir = Dir::new("above");
    dir.write("outside/.codex/config.toml", "model = 'a'");
    dir.write("outside/repo/.git/HEAD", "ref");
    dir.write("outside/repo/.codex/config.toml", "model = 'b'");
    dir.write(
        "outside/repo/app/.gemini/settings.json",
        r#"{"theme": "x"}"#,
    );
    let root = dir.0.join("outside/repo/app");
    let paths = |root: &Path| -> Vec<String> {
        let mut paths: Vec<_> = inspect(root, FOLDERS)
            .items
            .into_iter()
            .map(|i| i.path)
            .collect();
        paths.dedup();
        paths
    };
    assert_eq!(
        paths(&root),
        [".gemini/settings.json", "../.codex/config.toml"]
    );
    // Not the agents' own folders in the home folder.
    let home = dir.0.join("outside/repo");
    let (found, _) = searched_below(&root, FOLDERS, Some(&home));
    assert_eq!(found, [root.join(".gemini")]);
    // Without a repository, only the project's own.
    fs::remove_dir_all(dir.0.join("outside/repo/.git")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(paths(&root), [".gemini/settings.json"]);
}

#[test]
fn long_lists_are_cut() {
    let dir = Dir::new("long");
    for n in 0..(MAX_ENTRIES + 3) {
        dir.write(&format!(".gemini/commands/c{n:03}.toml"), "");
    }
    let config = inspect(&dir.0, FOLDERS);
    let entries = &config.items[0].entries;
    assert_eq!(entries.len(), MAX_ENTRIES + 1);
    assert_eq!(entries.last().map(String::as_str), Some("… and 3 more"));
}

#[test]
fn secrets_in_commands_and_urls_are_masked() {
    assert_eq!(
        masked("srv --api-key sk-1 --token=abc Bearer xyz GITHUB_TOKEN=t plain"),
        "srv --api-key *** --token=*** Bearer *** GITHUB_TOKEN=*** plain"
    );
    assert_eq!(
        masked("https://u:p@host.example/p?key=1&x=2"),
        "https://***@host.example/p?key=***&x=***"
    );
    assert!(ConfigKind::Servers.runs_code());
}

#[tokio::test]
async fn the_runtime_covers_each_known_agents_folders() {
    use ovra_core::fakes::FakeSandbox;
    use ovra_core::services::AgentRuntime as _;
    let dir = Dir::new("runtime");
    dir.write(".gemini/settings.json", r#"{"theme": "x"}"#);
    dir.write(".codex/config.toml", "model = 'x'");
    let sandbox = std::sync::Arc::new(FakeSandbox::available());
    let known = crate::AcpAgents::new(crate::agents::known(), sandbox.clone());
    let config = known
        .project_config(dir.0.clone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let paths: Vec<_> = sorted(config).into_iter().map(|i| i.path).collect();
    assert_eq!(paths, [".codex/config.toml", ".gemini/settings.json"]);
    let none = crate::AcpAgents::new(Vec::new(), sandbox);
    let config = none
        .project_config(dir.0.clone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(config, ProjectAgentConfig::default());
}
