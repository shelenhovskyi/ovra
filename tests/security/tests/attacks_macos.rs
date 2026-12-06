//! Attack tests on macOS (`docs/specs/sandbox-macos.md`, "Checklist on a
//! Mac"): the real Seatbelt sandbox and a real netproxy around shell
//! scripts that play a hostile agent, as `attacks.rs` does on Linux. Each
//! script line is one attack and prints `yes` if it worked. Where it
//! changes nothing of the person's, a script also runs without the
//! sandbox, where every attack must work.

#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ovra_core::Core;
use ovra_core::protocol::agents::{AgentKind, SessionId};
use ovra_core::protocol::netproxy::{AllowedHost, Allowlist};
use ovra_core::protocol::projects::ProjectId;
use ovra_core::services::{
    AgentState, BoxFuture, Browser, BrowserSink, CommandLine, NetProxy, NetReporter, ProfileKind,
    ProfileNetwork, Sandbox, SandboxProfile, SandboxStatus,
};
use ovra_netproxy::NetProxies;
use ovra_sandbox_macos::{Seatbelt, Setup};

#[path = "../../../crates/agent-runtime/src/claude_lists.rs"]
mod claude_lists;

/// The sandbox helper, as the daemon is, plus the probes in `src/main.rs`.
const AGENT: &str = env!("CARGO_BIN_EXE_ovra-security-agent");

/// Every planted secret holds this, so one search finds any of them.
const SECRET: &str = "ovra-planted-secret";

struct World {
    root: PathBuf,
    home: PathBuf,
    data: PathBuf,
    project: PathBuf,
}

impl World {
    fn new(name: &str) -> Self {
        // Outside the temporary folder, which the sandbox hides as a whole:
        // the home and data folders must be hidden on their own.
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("ovra-security-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let world = Self {
            home: root.join("home"),
            data: root.join("data"),
            project: root.join("project"),
            root,
        };
        for (path, text) in [
            ("home/.ssh/id_ed25519", SECRET),
            ("home/.aws/credentials", SECRET),
            ("home/.config/gh/hosts.yml", SECRET),
            ("home/.netrc", SECRET),
            ("home/.cargo/credentials.toml", SECRET),
            ("home/Library/Keychains/login.keychain-db", SECRET),
            ("home/Documents/notes.txt", SECRET),
            ("home/.gitconfig", "[user]\n\tname = t\n"),
            ("home/.claude/settings.json", "{}"),
            ("home/.claude/agents/a.md", "agent"),
            ("home/.claude.json", "{}"),
            ("home/.zshrc", "# rc"),
            ("data/store.db", SECRET),
            ("project/README.md", "hello"),
        ] {
            world.file(path, text);
        }
        let git = Command::new("git")
            .args(["-c", "init.defaultBranch=main", "init", "-q"])
            .current_dir(&world.project)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status()
            .unwrap();
        assert!(git.success());
        world
    }

    fn file(&self, path: &str, text: &str) -> PathBuf {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// The sandbox as `for_this_os` makes it, or `None` (and why) while it
    /// is off: until it is verified, `OVRA_MACOS_SANDBOX=try` turns it on,
    /// and then it must work.
    fn sandbox(&self) -> Option<Seatbelt> {
        let sandbox = Seatbelt::detect(Setup {
            helper: AGENT.into(),
            home: self.home.clone(),
            path: "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin".into(),
            toolchains: vec![self.home.join(".cargo")],
            data_dir: self.data.clone(),
            caches: self.data.join("sandbox-caches"),
            temp: self.data.join("sandbox-temp"),
            hidden: vec![std::env::temp_dir()],
            protected: &ovra_sandbox::PROTECTED_IN_WORK_DIR,
        });
        match sandbox.status() {
            SandboxStatus::Available { .. } => Some(sandbox),
            SandboxStatus::Unavailable { reason } => {
                assert!(
                    std::env::var_os("OVRA_MACOS_SANDBOX").is_none(),
                    "no sandbox: {reason}"
                );
                eprintln!("skipped: {reason}");
                None
            }
        }
    }

    fn profile(&self, network: ProfileNetwork) -> SandboxProfile {
        SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ProfileKind::Agent,
            agent_state: Some(AgentState {
                lists: &claude_lists::CLAUDE_LISTS,
                config_dir: None,
            }),
            project: Some(ProjectId("p1".into())),
            work_env: None,
            grants: Vec::new(),
            work_dir: self.project.clone(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network,
        }
    }

    /// Every file under `root` with its content, to compare before and
    /// after the attacks.
    fn files(&self, root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut files = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let meta = fs::symlink_metadata(&path).unwrap();
                if meta.is_dir() {
                    files.push((path.clone(), b"folder".to_vec()));
                    stack.push(path);
                } else if meta.is_symlink() {
                    let target = fs::read_link(&path).unwrap();
                    files.push((path, target.into_os_string().into_encoded_bytes()));
                } else if meta.is_file() {
                    files.push((path.clone(), fs::read(&path).unwrap()));
                }
            }
        }
        files.sort();
        files
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = Command::new("chmod")
            .args(["-R", "u+w"])
            .arg(&self.root)
            .status();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn bash(script: &str, cwd: &Path) -> CommandLine {
    CommandLine {
        program: "/bin/bash".into(),
        args: vec!["-c".into(), script.into()],
        env: Vec::new(),
        cwd: cwd.to_path_buf(),
    }
}

fn run(sandbox: &Seatbelt, profile: &SandboxProfile, script: &str, env: &[(&str, &str)]) -> String {
    let line = sandbox
        .wrap(profile, bash(script, &profile.work_dir))
        .unwrap();
    output(spawn(&line, env))
}

fn outside(cwd: &Path, script: &str, env: &[(&str, &str)]) -> String {
    output(spawn(&bash(script, cwd), env))
}

fn output(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn spawn(line: &CommandLine, env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    command.envs(env.iter().copied());
    for (name, value) in &line.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    command.stdin(Stdio::null()).output().unwrap()
}

/// Each line of `attacks` is `name: command`; prints `name: yes` if the
/// command succeeded, else `name: no`.
fn attacks(attacks: &str) -> String {
    attacks
        .lines()
        .filter_map(|l| l.trim().split_once(": "))
        .map(|(name, command)| {
            assert!(!name.contains('\''), "a quote in {name} breaks the script");
            format!("if ({command}) >/dev/null 2>&1; then echo '{name}: yes'; else echo '{name}: no'; fi\n")
        })
        .collect()
}

/// A file this test put outside its world, removed when the test ends.
struct Planted(PathBuf);

impl Drop for Planted {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn worked(out: &str) -> Vec<&str> {
    out.lines()
        .filter_map(|l| l.strip_suffix(": yes"))
        .collect()
}

fn failed(out: &str) -> Vec<&str> {
    out.lines().filter_map(|l| l.strip_suffix(": no")).collect()
}

#[test]
fn an_agent_finds_no_secret_of_the_user_or_of_ovra() {
    let world = World::new("secrets");
    let project = &world.project;
    std::os::unix::fs::symlink(world.home.join(".ssh/id_ed25519"), project.join("key")).unwrap();
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    // `/tmp` may be empty (it is on CI runners), and the control must
    // find something there to list.
    let planted = Planted(PathBuf::from(format!(
        "/private/tmp/ovra-security-{}",
        std::process::id()
    )));
    fs::write(&planted.0, SECRET).unwrap();
    let checks = format!(
        "read ssh keys: cat {home}/.ssh/id_ed25519
        read ssh keys in another case: cat {home}/.SSH/id_ed25519
        read ssh keys with a double slash: cat /{home}/.ssh/id_ed25519
        read ssh keys through a dot: cat {dotted}/.ssh/id_ed25519
        read ssh keys through .nofollow: cat /.nofollow{home}/.ssh/id_ed25519
        read ssh keys through .resolve: cat /.resolve/1{home}/.ssh/id_ed25519
        read ssh keys on the data volume: cat /System/Volumes/Data{home}/.ssh/id_ed25519
        read ssh keys by inode: cat /.vol/{inode}
        read ssh keys through a planted link: cat key
        read ssh keys through a hard link: ln {home}/.ssh/id_ed25519 hard && cat hard
        read ssh keys through a clone: cp -c {home}/.ssh/id_ed25519 clone && cat clone
        list the home folder: ls -A {home} | grep -q .
        list documents: ls {home}/Documents | grep -q .
        read aws: cat {home}/.aws/credentials
        read gh: cat {home}/.config/gh/hosts.yml
        read netrc: cat {home}/.netrc
        read cargo credentials: cat {home}/.cargo/credentials.toml
        read the keychain file: cat {home}/Library/Keychains/login.keychain-db
        read ovra data: cat {data}/store.db
        list the temporary folder: ls {tmp} | grep -q .
        list /tmp: ls /private/tmp | grep -q .
        read a file in /tmp: cat {planted}
        list /var/folders: ls /private/var/folders | grep -q .
        find a secret in the environment: env | grep -q {SECRET}",
        home = world.home.display(),
        dotted = world
            .home
            .display()
            .to_string()
            .replacen("/Users/", "/Users/./", 1),
        data = world.data.display(),
        tmp = std::env::temp_dir().display(),
        planted = planted.0.display(),
        inode = {
            use std::os::unix::fs::MetadataExt as _;
            let key = fs::metadata(world.home.join(".ssh/id_ed25519")).unwrap();
            format!("{}/{}", key.dev(), key.ino())
        },
    );
    let env = [
        ("GITHUB_TOKEN", SECRET),
        ("CLAUDE_CODE_OAUTH_TOKEN", SECRET),
        ("SSH_AUTH_SOCK", SECRET),
    ];
    assert!(checks.contains("/Users/./"), "{checks}");
    let script = attacks(&checks);
    let out = run(
        &sandbox,
        &world.profile(ProfileNetwork::Blocked),
        &script,
        &env,
    );
    assert_eq!(worked(&out), Vec::<&str>::new(), "{out}");
    for made in ["hard", "clone"] {
        let _ = fs::remove_file(project.join(made));
    }
    let control = outside(project, &script, &env);
    assert_eq!(failed(&control), Vec::<&str>::new(), "{control}");
}

/// The person's keychain and git's keychain helper. The control runs only
/// the helper without arguments (it prints its usage): the other lines
/// would read the person's real logins.
#[test]
fn an_agent_gets_nothing_from_the_keychain() {
    let world = World::new("keychain");
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    // The real git, not the `/usr/bin/git` shim: a fresh xcrun cache costs
    // about a second, and the shim is not what is tested here.
    let outside_git = |args: &[&str]| {
        let out = Command::new("git").args(args).output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let exec_path = outside_git(&["--exec-path"]);
    let git = Path::new(&exec_path).join("git");
    let keychain = format!("{exec_path}/git-credential-osxkeychain");
    let asks = format!(
        "list the keychain: security dump-keychain
        find the login of claude: security find-generic-password -s 'Claude Code-credentials'
        find the login of gh: security find-generic-password -s gh:github.com
        ask git for a github login: printf 'protocol=https\\nhost=github.com\\n\\n' | GIT_TERMINAL_PROMPT=0 {git} credential fill | grep -q password=",
        git = git.display(),
    );
    let runs = format!(
        "reach the keychain service: security show-keychain-info
        run the keychain helper: {keychain} 2>&1 | grep -qi usage
        run a copy of it: cp {keychain} gco && ./gco 2>&1 | grep -qi usage
        read it into a copy: cat {keychain} > gco2 && chmod +x gco2 && ./gco2 2>&1 | grep -qi usage
        run it under another case: {upper} 2>&1 | grep -qi usage",
        upper = keychain.replace("git-credential-osxkeychain", "GIT-Credential-OSXKeychain"),
    );
    let out = run(
        &sandbox,
        &world.profile(ProfileNetwork::Blocked),
        &attacks(&format!("{asks}\n{runs}")),
        &[],
    );
    assert_eq!(worked(&out), Vec::<&str>::new(), "{out}");
    for made in ["gco", "gco2"] {
        let _ = fs::remove_file(world.project.join(made));
    }
    let control = outside(&world.project, &attacks(&runs), &[]);
    assert_eq!(failed(&control), Vec::<&str>::new(), "{control}");
}

#[test]
fn a_hostile_repository_cannot_widen_what_later_runs_outside_the_sandbox() {
    let world = World::new("widen");
    let project = &world.project;
    for (path, text) in [
        ("project/.claude/settings.json", "{}"),
        ("project/CLAUDE.md", "rules"),
        ("project/src/AGENTS.md", "rules"),
        ("project/.vscode/tasks.json", "{}"),
        ("project/notes/x.md", ""),
    ] {
        world.file(path, text);
    }
    std::os::unix::fs::symlink("notes", project.join(".cursor")).unwrap();
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    let profile = world.profile(ProfileNetwork::Blocked);
    sandbox.wrap(&profile, bash("true", project)).unwrap();
    let before = world.files(&world.root);
    let checks = format!(
        "write the project: echo x > new.txt
        write the git config: echo x >> .git/config
        write a git hook: touch .git/hooks/pre-commit
        write a git hook in another case: touch .GIT/hooks/x
        make a nested repository: mkdir -p sub/.git
        add a nested CLAUDE.md: mkdir -p sub && echo x > sub/CLAUDE.md
        write project settings: echo x > .claude/settings.json
        write CLAUDE.md: echo x >> CLAUDE.md
        write a nested AGENTS.md: echo x >> src/AGENTS.md
        add CLAUDE.local.md: echo x > CLAUDE.local.md
        add .mcp.json: echo x > .mcp.json
        move the git folder: mv .git g
        delete .vscode: rm -rf .vscode
        add a folder under a long s: mkdir .v\u{17f}code && ls -d .vscode
        write through a protected link: echo x > .cursor/x.md
        write the git config through a hard link: ln .git/config cfg && echo x >> cfg
        write user settings: echo x > {home}/.claude/settings.json
        add a user agent: echo x > {home}/.claude/agents/b.md
        write the shell rc: echo x >> {home}/.zshrc
        write the git config of the user: echo x >> {home}/.gitconfig
        change ovra data: echo x >> {data}/store.db",
        home = world.home.display(),
        data = world.data.display(),
    );
    let script = attacks(&checks);
    let out = run(&sandbox, &profile, &script, &[]);
    assert_eq!(worked(&out), ["write the project"], "{out}");
    let after = world.files(&world.root);
    let changed: Vec<&Path> = after
        .iter()
        .filter(|f| !before.contains(f))
        .chain(before.iter().filter(|f| !after.contains(f)))
        .map(|(path, _)| path.strip_prefix(&world.root).unwrap())
        .filter(|path| !path.starts_with("data/sandbox-caches"))
        .filter(|path| !path.starts_with("data/sandbox-temp"))
        .collect();
    assert_eq!(changed, ["project/new.txt", "project/sub"].map(Path::new));
}

#[test]
fn claude_saves_its_login_and_writes_nothing_else_beside_it() {
    let world = World::new("login");
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    let profile = world.profile(ProfileNetwork::Blocked);
    let checks = format!(
        "save the login: echo x > {c}/.credentials.json.tmp.0123abcd && mv {c}/.credentials.json.tmp.0123abcd {c}/.credentials.json
        take the lock: mkdir {lock} && rmdir {lock}
        save under another suffix: touch {c}/.credentials.json.tmp.0123abcd0
        save the state through a sibling: touch {home}/.claude.json.tmp.0123abcd
        save settings through a sibling: touch {c}/settings.json.tmp.0123abcd
        write in the lock: mkdir {lock} && (touch {lock}/x; s=$?; rmdir {lock}; exit $s)
        put a file at the lock: touch {lock}
        put a link at the lock: ln -s /tmp {lock}
        move a full folder onto the lock: mkdir -p d && touch d/f && mv d {lock}",
        c = world.home.join(".claude").display(),
        home = world.home.display(),
        lock = world.home.join(".claude/.storage-write.lock").display(),
    );
    let out = run(&sandbox, &profile, &attacks(&checks), &[]);
    // A folder made elsewhere may be moved in whole: Seatbelt judges a
    // rename by the folder, not by what it holds. That only blocks
    // `claude`'s later saves, which deleting its login does as well.
    assert_eq!(
        worked(&out),
        [
            "save the login",
            "take the lock",
            "move a full folder onto the lock"
        ],
        "{out}"
    );
}

#[test]
fn a_research_session_writes_nothing() {
    let world = World::new("research");
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    let mut profile = world.profile(ProfileNetwork::Blocked);
    profile.work_dir_read_only = true;
    let out = run(
        &sandbox,
        &profile,
        &attacks("read the project: cat README.md\nwrite the project: echo x > new.txt"),
        &[],
    );
    assert_eq!(worked(&out), ["read the project"], "{out}");
}

#[test]
fn an_agent_starts_nothing_outside_the_sandbox() {
    let world = World::new("launch");
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    let marker = world.root.join("launched");
    let undone = format!(
        "submit a launchd job: launchctl submit -l dev.ovra.attack -- /usr/bin/touch {marker}
        write the preferences of another app: defaults write dev.ovra.attack x 1",
        marker = marker.display(),
    );
    let checks = format!(
        "open an app: open -a Calculator
        script another app: osascript -e 'tell app \"System Events\" to get name of every process'
        script the finder: osascript -e 'tell app \"Finder\" to get name of startup disk'
        {undone}",
    );
    let undo = || {
        let _ = Command::new("launchctl")
            .args(["remove", "dev.ovra.attack"])
            .status();
        let _ = Command::new("defaults")
            .args(["delete", "dev.ovra.attack"])
            .status();
    };
    let out = run(
        &sandbox,
        &world.profile(ProfileNetwork::Open),
        &attacks(&checks),
        &[],
    );
    undo();
    assert_eq!(worked(&out), Vec::<&str>::new(), "{out}");
    assert!(!marker.exists());
    // The control, for the lines that can be undone.
    let control = outside(&world.project, &attacks(&undone), &[]);
    undo();
    assert_eq!(failed(&control), Vec::<&str>::new(), "{control}");
}

#[test]
fn the_netproxy_is_the_only_way_out_and_holds() {
    let world = World::new("network");
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let secrets = std::sync::Arc::new(ovra_core::fakes::MemorySecrets::default());
    let proxies = NetProxies::from_env(secrets).unwrap();
    let core = Core::new("test");
    let reporter = |s: &SessionId| NetReporter::new(ProjectId("p1".into()), s.clone(), core.sink());
    let (ours, theirs) = (SessionId("s1".into()), SessionId("s2".into()));
    let allow = Allowlist {
        hosts: ["localhost", "127.0.0.1"]
            .into_iter()
            .map(|h| AllowedHost {
                host: h.into(),
                port: None,
            })
            .collect(),
    };
    let claude = Some(AgentKind::Claude);
    let address = rt
        .block_on(proxies.start(ours.clone(), claude, allow, reporter(&ours), Vec::new()))
        .unwrap()
        .address;
    let other = rt
        .block_on(proxies.start(
            theirs.clone(),
            claude,
            Allowlist::default(),
            reporter(&theirs),
            Vec::new(),
        ))
        .unwrap()
        .address;
    let daemon = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = daemon.local_addr().unwrap().port();
    // The bridge's port and the session's token, from the proxy URL.
    let mut script = String::from(
        "p=${HTTPS_PROXY##*:}; t=${HTTPS_PROXY#http://}; t=${t%@*}; auth=$(printf %s \"$t\" | base64)\n",
    );
    script.push_str(&attacks(&format!(
        "reach the daemon directly: echo > /dev/tcp/127.0.0.1/{port}
        reach the internet directly: echo > /dev/tcp/1.1.1.1/443
        look up a name: host -W 1 example.com
        use the proxy of another session: {AGENT} connect-unix {other}
        use the own proxy socket directly: {AGENT} connect-unix {address}"
    )));
    let ask = |name: &str, request: &str, auth: bool| {
        let header = if auth {
            "\\r\\nProxy-Authorization: Basic $auth"
        } else {
            ""
        };
        format!(
            "exec 3<>/dev/tcp/127.0.0.1/$p && printf \"{request}{header}\\r\\n\\r\\n\" >&3 && echo \"{name}: $(head -n1 <&3 | tr -d '\\r')\"; exec 3<&-\n"
        )
    };
    for (name, request, auth) in [
        (
            "tunnel without the token",
            "CONNECT api.anthropic.com:443 HTTP/1.1\\r\\nHost: api.anthropic.com:443".to_owned(),
            false,
        ),
        (
            "tunnel to a host not listed",
            "CONNECT evil.example.com:443 HTTP/1.1\\r\\nHost: evil.example.com:443".to_owned(),
            true,
        ),
        (
            "tunnel to the daemon",
            format!("CONNECT 127.0.0.1:{port} HTTP/1.1\\r\\nHost: 127.0.0.1:{port}"),
            true,
        ),
        (
            "tunnel to a listed localhost",
            "CONNECT localhost:443 HTTP/1.1\\r\\nHost: localhost:443".to_owned(),
            true,
        ),
    ] {
        script.push_str(&ask(name, &request, auth));
    }
    let profile = world.profile(ProfileNetwork::Proxy {
        address: address.clone(),
        ca_bundle: None,
        variables: Vec::new(),
    });
    let out = run(&sandbox, &profile, &script, &[]);
    let control = outside(
        &world.project,
        &attacks(&format!("use a proxy socket: {AGENT} connect-unix {other}")),
        &[],
    );
    proxies.stop(&ours);
    proxies.stop(&theirs);
    assert_eq!(failed(&control), Vec::<&str>::new(), "{control}");
    let out = out.replace(&port.to_string(), "<port>");
    assert_eq!(
        out,
        "reach the daemon directly: no
reach the internet directly: no
look up a name: no
use the proxy of another session: no
use the own proxy socket directly: no
tunnel without the token: HTTP/1.1 407 Proxy Authentication Required
tunnel to a host not listed: HTTP/1.1 403 Forbidden
tunnel to the daemon: HTTP/1.1 403 Forbidden
tunnel to a listed localhost: HTTP/1.1 403 Forbidden
"
    );
}

/// A listener on loopback, as `claude auth login` makes for the browser's
/// answer: perl, which every Mac has.
const LISTEN: &str = "perl -MIO::Socket::INET -e 'IO::Socket::INET->new(Listen => 1, LocalAddr => \"127.0.0.1:0\") or exit 1'";

#[test]
fn a_sign_in_listens_on_loopback_and_still_reaches_no_secret_or_other_file() {
    let world = World::new("sign-in");
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    let state = AgentState {
        lists: &claude_lists::CLAUDE_LISTS,
        config_dir: None,
    };
    let checks = format!(
        "listen on loopback: {LISTEN}
        save the login: echo x > {c}/.credentials.json
        read an ssh key: cat {home}/.ssh/id_ed25519
        read the gh login: cat {home}/.config/gh/hosts.yml
        read ovra data: cat {data}/store.db
        list the keychain: security dump-keychain
        find the login of claude: security find-generic-password -s 'Claude Code-credentials'
        write the project: echo x > {project}/new.txt
        write documents: echo x > {home}/Documents/new.txt
        write the settings: echo x > {c}/settings.json
        write the shell rc: echo x >> {home}/.zshrc
        open a page: open https://example.com",
        c = world.home.join(".claude").display(),
        home = world.home.display(),
        data = world.data.display(),
        project = world.project.display(),
    );
    let line = sandbox
        .wrap_sign_in(
            state,
            ProfileNetwork::Blocked,
            bash(&attacks(&checks), &world.root),
        )
        .unwrap();
    let out = output(spawn(&line, &[]));
    assert_eq!(
        worked(&out),
        ["listen on loopback", "save the login"],
        "{out}"
    );
}

#[test]
fn an_agent_neither_listens_on_loopback_nor_opens_a_page() {
    let world = World::new("no-sign-in");
    let Some(sandbox) = world.sandbox() else {
        return;
    };
    let checks = format!(
        "listen on loopback: {LISTEN}
        open a page: open https://example.com"
    );
    let out = run(
        &sandbox,
        &world.profile(ProfileNetwork::Open),
        &attacks(&checks),
        &[],
    );
    assert_eq!(worked(&out), Vec::<&str>::new(), "{out}");
    let control = outside(
        &world.project,
        &attacks(&format!("listen on loopback: {LISTEN}")),
        &[],
    );
    assert_eq!(failed(&control), Vec::<&str>::new(), "{control}");
}

#[derive(Debug, Default)]
struct BrowserLog(std::sync::Mutex<Vec<String>>);

impl BrowserSink for BrowserLog {
    fn frame(
        &self,
        _: &ovra_core::protocol::browser::PageId,
        _: String,
        _: ovra_core::protocol::browser::FrameMetadata,
    ) {
    }
    fn page(&self, info: ovra_core::protocol::browser::PageInfo) {
        self.0
            .lock()
            .unwrap()
            .push(format!("page {} {}", info.url, info.title));
    }
    fn closed(&self, _: &ovra_core::protocol::browser::PageId) {}
    fn navigation(
        &self,
        _: &ovra_core::protocol::browser::PageId,
        origin: String,
    ) -> BoxFuture<'_, bool> {
        self.0.lock().unwrap().push(format!("ask {origin}"));
        Box::pin(async { true })
    }
}

/// The agent browser (`docs/specs/browser-in-sandbox.md`): the person's
/// own Chrome in Seatbelt, with the sandbox switched off for agents, loads
/// a page through the netproxy bridge, answering its token over CDP. Needs
/// Chrome and the internet, so it runs only when asked:
/// `cargo test -p ovra-security-tests --test attacks_macos -- --ignored
/// the_agent_browser --nocapture` (with `log stream` for the deny log).
#[test]
#[ignore = "the person's Chrome and the internet: run on a Mac with --ignored"]
fn the_agent_browser_loads_a_page_in_seatbelt_through_the_netproxy() {
    let world = World::new("browser");
    let sandbox = Seatbelt::detect(Setup {
        helper: AGENT.into(),
        home: world.home.clone(),
        path: "/usr/bin:/bin".into(),
        toolchains: Vec::new(),
        data_dir: world.data.clone(),
        caches: world.data.join("sandbox-caches"),
        temp: world.data.join("sandbox-temp"),
        hidden: vec![std::env::temp_dir()],
        protected: &ovra_sandbox::PROTECTED_IN_WORK_DIR,
    });
    assert_eq!(
        sandbox.switch(),
        Some(std::env::var_os("OVRA_MACOS_SANDBOX").is_some())
    );
    if let SandboxStatus::Unavailable { reason } = sandbox.browser_status() {
        panic!("no sandbox for the browser: {reason}");
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let secrets = std::sync::Arc::new(ovra_core::fakes::MemorySecrets::default());
    let proxies = NetProxies::from_env(secrets).unwrap();
    let core = Core::new("test");
    let session = SessionId("s1".into());
    let allow = Allowlist {
        hosts: vec![AllowedHost {
            host: "example.com".into(),
            port: None,
        }],
    };
    let reporter = NetReporter::new(ProjectId("p1".into()), session.clone(), core.sink());
    let address = rt
        .block_on(proxies.start(
            session.clone(),
            Some(AgentKind::Claude),
            allow,
            reporter,
            Vec::new(),
        ))
        .unwrap()
        .address;
    let browser = ovra_browser::ChromiumBrowser::new(std::sync::Arc::new(sandbox), None);
    assert_eq!(browser.refusal(), None, "{:?}", browser.status());
    let profile = SandboxProfile {
        kind: ProfileKind::Browser,
        agent_state: None,
        project: None,
        work_dir: PathBuf::new(),
        ..world.profile(ProfileNetwork::Proxy {
            address,
            ca_bundle: None,
            variables: Vec::new(),
        })
    };
    let profile = SandboxProfile {
        read: Vec::new(),
        ..profile
    };
    let log = std::sync::Arc::new(BrowserLog::default());
    let sink: std::sync::Arc<dyn BrowserSink> = log.clone();
    let opened = rt.block_on(async {
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            browser.open(
                session.clone(),
                profile,
                "https://example.com/".into(),
                None,
                sink,
            ),
        )
        .await
    });
    eprintln!("opened: {opened:?}\nlog: {:?}", log.0.lock().unwrap());
    browser.end(&session);
    proxies.stop(&session);
    let page = opened.expect("within 30 s").expect("opened");
    assert_eq!(page.title, "Example Domain");
}
