use ovra_core::services::ExtProfile;

use super::*;

fn ext(root: &Root) -> ExtProfile {
    ExtProfile {
        folder: root.dir("data/extensions/acme.time"),
        read: Vec::new(),
        data_dir: root.dir("data/ext-data/acme.time"),
        hide: Vec::new(),
        network: ProfileNetwork::Blocked,
    }
}

fn proxied(socket: &Path) -> ProfileNetwork {
    ProfileNetwork::Proxy {
        address: socket.display().to_string(),
        ca_bundle: None,
        variables: Vec::new(),
    }
}

/// What `ovra-lsp` passes for `node bin/beat.js`.
fn ext_line(program: &Path, data: &Path) -> CommandLine {
    let set = |name: &str, value: &Path| (name.into(), Some(value.as_os_str().to_owned()));
    CommandLine {
        program: program.to_path_buf(),
        args: vec!["bin/beat.js".into()],
        env: vec![set("HOME", data), set("TMPDIR", &data.join("tmp"))],
        cwd: data.to_path_buf(),
    }
}

#[test]
fn a_background_run_reads_its_folder_and_writes_only_its_data() {
    let root = Root::new("ext");
    root.file("home/.ssh/id_rsa");
    root.file("home/projects/app/.env");
    let elsewhere = root.dir("srv/work/site");
    let node = root.dir("home/.nvm/versions/node/v22");
    let program = root.file("home/.nvm/versions/node/v22/bin/node");
    let socket = root.file("tmp/net/p.sock");
    let setup = root.setup("HOME/.nvm/versions/node/v22/bin:HOME/.local/bin:/usr/bin:rel");
    let mut profile = ext(&root);
    profile.read = vec![node];
    profile.hide = vec![root.0.join("home/projects/app"), elsewhere];
    profile.network = proxied(&socket);
    let plan = Plan::ext(&setup, &profile).unwrap();
    let mut outer = Root::outer_env();
    outer.extend(["ANTHROPIC_API_KEY", "GH_TOKEN", "PATH", "TMPDIR"].map(Into::into));
    let line = plan
        .line(
            Path::new("/usr/bin/bwrap"),
            &setup.helper,
            Landlock::Require,
            ext_line(&program, &profile.data_dir),
            &outer,
        )
        .unwrap();
    // The system's private folders, those that exist here.
    let private: Vec<String> = super::super::ext::PRIVATE
        .iter()
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .filter(|p| p.is_dir())
        .map(|p| format!("--tmpfs {}", p.display()))
        .collect();
    let shown = root.show(&line);
    for hidden in &private {
        assert!(shown.lines().any(|l| l == hidden), "{hidden}");
    }
    let shown: String = shown
        .lines()
        .filter(|l| !private.iter().any(|p| p == l))
        .map(|l| format!("{l}\n"))
        .collect();
    insta::assert_snapshot!(shown);
}

#[test]
fn a_background_run_without_hosts_gets_no_network_and_no_unix_socket() {
    let root = Root::new("ext-blocked");
    let setup = root.setup("/usr/bin");
    let mut profile = ext(&root);
    // A project outside the home folder and the temporary folder.
    profile.hide = vec!["/usr/share".into()];
    let line = Plan::ext(&setup, &profile)
        .unwrap()
        .line(
            Path::new("/usr/bin/bwrap"),
            &setup.helper,
            Landlock::Require,
            ext_line(Path::new("/bin/sh"), &profile.data_dir),
            &Root::outer_env(),
        )
        .unwrap();
    let args: Vec<&OsStr> = line.args.iter().map(OsString::as_os_str).collect();
    assert!(args.contains(&OsStr::new("--unshare-net")));
    assert!(args.contains(&OsStr::new("--no-unix-sockets")));
    assert!(!args.contains(&OsStr::new("--bridge")));
    let hidden = args
        .windows(2)
        .any(|w| w == [OsStr::new("--tmpfs"), OsStr::new("/usr/share")]);
    assert!(hidden);
}

#[test]
fn a_background_run_gets_no_folder_it_could_misuse() {
    let root = Root::new("ext-refused");
    let setup = root.setup("/usr/bin");
    let socket = root.file("tmp/net/p.sock");
    let project = root.dir("srv/app");
    let refused = |profile: &ExtProfile, why: &str| {
        let err = Plan::ext(&setup, profile).unwrap_err();
        assert_eq!(err.code, ErrorCode::BadRequest);
        assert!(err.message.contains(why), "{why}: {}", err.message);
    };
    let secrets = ProfileNetwork::Proxy {
        address: socket.display().to_string(),
        ca_bundle: Some(socket.clone()),
        variables: Vec::new(),
    };
    for network in [ProfileNetwork::Open, secrets] {
        let mut profile = ext(&root);
        profile.network = network;
        refused(&profile, "only through its own proxy");
    }
    for folder in [root.dir("data/extensions"), root.dir("elsewhere/acme.time")] {
        let mut profile = ext(&root);
        profile.folder = folder;
        refused(&profile, "Ovra's extensions folder");
    }
    for data in [
        root.dir("data/ext-data"),
        root.dir("data/extensions/acme.time/data"),
    ] {
        let mut profile = ext(&root);
        profile.data_dir = data;
        refused(&profile, "Ovra's ext-data folder");
    }
    for (read, why) in [
        (PathBuf::from("/"), "holds the home folder"),
        (root.0.clone(), "holds the home folder"),
        (setup.home.clone(), "holds the home folder"),
        (root.dir("data/worktrees"), "it is Ovra's"),
        (root.dir("srv"), "it is a project's"),
        (root.dir("srv/app/node"), "it is a project's"),
        (root.dir("home/.ssh"), "keys or an agent's settings"),
        (root.dir("home/.config"), "keys or an agent's settings"),
        (
            root.dir("home/.claude/local"),
            "keys or an agent's settings",
        ),
    ] {
        let mut profile = ext(&root);
        profile.hide = vec![project.clone()];
        profile.read = vec![read];
        refused(&profile, why);
    }
    let mut fine = ext(&root);
    fine.read = vec![root.dir("opt/node"), root.0.join("missing")];
    assert!(Plan::ext(&setup, &fine).is_ok());
}
