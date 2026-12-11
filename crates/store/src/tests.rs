use std::sync::Arc;

use ovra_core::Core;
use ovra_core::fakes::{MemoryFs, MemoryProjects};
use ovra_core::protocol::projects::{
    EditorGroup, Group, GroupId, Groups, ProjectsRequest, ProjectsResponse,
};
use ovra_core::protocol::{Request, Response};
use tempfile::TempDir;

use super::*;

/// Folders `a`, `b`, `c` under a temporary directory.
struct Folders {
    dir: TempDir,
}

impl Folders {
    fn new() -> Self {
        let dir = TempDir::new().expect("temp dir");
        for name in ["a", "b", "c"] {
            std::fs::create_dir(dir.path().join(name)).expect("create folder");
        }
        Self { dir }
    }

    /// Canonical, so the fake (which keeps paths as given) and the store
    /// (which canonicalizes) agree on roots.
    fn path(&self, name: &str) -> PathBuf {
        self.dir
            .path()
            .canonicalize()
            .expect("canonical temp dir")
            .join(name)
    }
}

fn names(list: &[Project]) -> Vec<&str> {
    list.iter().map(|p| p.name.as_str()).collect()
}

/// The behaviour every `ProjectStore` must have; run against the fake and
/// the real store so they cannot drift apart.
fn contract(store: &dyn ProjectStore, folders: &Folders) {
    assert_eq!(store.list(), Ok(Vec::new()));

    let a = store.add(&folders.path("a")).expect("add a");
    assert_eq!(a.name, "a");
    assert_eq!(a.root, folders.path("a").to_string_lossy());
    assert_eq!(a.last_opened_ms, None);
    assert_eq!(
        store.add(&folders.path("a")),
        Ok(a.clone()),
        "add is idempotent"
    );

    let b = store.add(&folders.path("b")).expect("add b");
    let c = store.add(&folders.path("c")).expect("add c");
    assert_ne!(a.id, b.id);

    // Groups (ADR 0038): none until kept; a display name of its own.
    assert_eq!(store.groups(), Ok(Groups::default()));
    let groups = Groups {
        next: 2,
        list: vec![Group {
            id: GroupId("g1".into()),
            name: "spark".into(),
            projects: vec![b.id.clone(), a.id.clone()],
            read_only: vec![a.id.clone()],
        }],
    };
    store.set_groups(&groups).expect("keep groups");
    assert_eq!(store.groups(), Ok(groups));
    let renamed = store.rename(&c.id, "Backend").expect("rename");
    assert_eq!(
        (renamed.name.as_str(), renamed.root),
        ("Backend", c.root.clone())
    );
    store.rename(&c.id, "c").expect("rename back");
    assert_eq!(store.get(&b.id), Ok(b.clone()));

    // Most recently opened first, never-opened ones last.
    store.touch(&b.id).expect("touch b");
    let touched_a = store.touch(&a.id).expect("touch a");
    assert!(touched_a.last_opened_ms.is_some());
    assert_eq!(names(&store.list().expect("list")), ["a", "b", "c"]);
    store.touch(&c.id).expect("touch c");
    assert_eq!(names(&store.list().expect("list")), ["c", "a", "b"]);

    // Per-project state: empty until saved; patches write only their fields.
    assert_eq!(store.state(&a.id), Ok(ProjectState::default()));
    let tree = ProjectStatePatch {
        expanded_dirs: Some(vec!["src".into()]),
        ..ProjectStatePatch::default()
    };
    let tabs = ProjectStatePatch {
        open_files: Some(vec!["src/main.rs".into(), "README.md".into()]),
        active_file: Some(Some("README.md".into())),
        pinned_files: Some(vec!["README.md".into()]),
        ..ProjectStatePatch::default()
    };
    store.update_state(&a.id, tree).expect("save tree");
    store.update_state(&a.id, tabs).expect("save tabs");
    store
        .update_state(&b.id, ProjectStatePatch::default())
        .expect("empty patch");
    assert_eq!(store.state(&a.id), Ok(sample_state()));
    assert_eq!(store.state(&b.id), Ok(ProjectState::default()));
    let clear_active = ProjectStatePatch {
        active_file: Some(None),
        ..ProjectStatePatch::default()
    };
    store
        .update_state(&a.id, clear_active)
        .expect("clear active");
    assert_eq!(
        store.state(&a.id),
        Ok(ProjectState {
            active_file: None,
            ..sample_state()
        })
    );

    // Trust: off until set, kept with what was trusted, revocable.
    assert!(!a.trusted);
    assert_eq!(store.trusted_config(&a.id), Ok(None));
    let reviewed = reviewed();
    let trusted = store.set_trusted(&a.id, Some(reviewed.clone()));
    assert!(trusted.expect("trust a").trusted);
    assert!(store.get(&a.id).expect("get a").trusted);
    assert_eq!(store.trusted_config(&a.id), Ok(Some(reviewed.clone())));
    assert!(!store.get(&b.id).expect("get b").trusted);
    assert!(!store.set_trusted(&a.id, None).expect("revoke a").trusted);
    assert_eq!(store.trusted_config(&a.id), Ok(None));
    store
        .set_trusted(&a.id, Some(reviewed))
        .expect("trust a again");

    // Agent settings: defaults until saved.
    assert_eq!(store.agent_settings(), Ok(AgentSettings::default()));
    let settings = AgentSettings {
        claude_path: Some("/opt/claude".into()),
        paths: [(
            ovra_core::protocol::agents::AgentKind::Gemini,
            "/opt/gemini".into(),
        )]
        .into(),
        accounts: vec![ovra_core::protocol::agents::Account {
            provider: ovra_core::protocol::agents::AgentKind::Claude,
            id: "account-1".into(),
            name: "Work".into(),
            config_dir: Some("/home/me/.claude-work".into()),
        }],
        default_account: Some("account-1".into()),
        project_accounts: [(a.id.clone(), "account-1".into())].into(),
        max_working: Some(5),
        builds_at_once: Some(3),
        devices_at_once: Some(1),
        memory_guard_off: true,
        ondevice_names_off: true,
        idle_device_off_min: Some(0),
        sim_auto_clean: true,
        sim_steer: true,
        battery_agents: Some(2),
        battery_builds_run: true,
        sim_pool: vec![ovra_core::protocol::agents::PooledSim {
            device: ovra_core::protocol::simulator::DeviceId::parse(
                "A1B2C3D4-0000-4000-8000-000000000001",
            )
            .expect("a UUID"),
            project: a.id.clone(),
            used_ms: 7,
            made: true,
        }],
        research_limit: Some(4),
        schedules_enabled: true,
        terminal: true,
        take_recommended: true,
        review_each: true,
        schedules: Vec::new(),
        schedules_made: 2,
        decides: [(
            a.id.clone(),
            ovra_core::protocol::coordinator::Decides::Alone,
        )]
        .into(),
        plans: [(a.id.clone(), false)].into(),
        templates: vec![ovra_core::protocol::team::Template {
            name: "builder".into(),
            agent: ovra_core::protocol::agents::AgentKind::Codex,
            model: None,
            effort: None,
            does: ovra_core::protocol::team::Does::Builds,
            access: None,
            when: "Code".into(),
            instructions: "Test first.".into(),
            skills: Vec::new(),
            fallback: None,
        }],
        team: [(
            a.id.clone(),
            ovra_core::protocol::team::Steps {
                parts: Some("builder".into()),
                ..Default::default()
            },
        )]
        .into(),
        pace: [(a.id.clone(), ovra_core::protocol::team::Pace::Max)].into(),
        computer: ovra_core::protocol::team::Computer::Light,
        cloud: [ovra_core::protocol::projects::ProjectId("p1".into())].into(),
        more: [(
            a.id.clone(),
            ovra_core::protocol::team::More {
                done_means: vec!["The tests pass".into()],
                ..Default::default()
            },
        )]
        .into(),
        person_env: ovra_core::protocol::agents::PersonEnvSwitches {
            hide_env: true,
            keys_proxy_only: true,
        },
        access_switches: ovra_core::protocol::agents::AccessSwitches {
            phone_access: true,
            machine_bypass: true,
            machine_unsandboxed: false,
        },
    };
    store
        .set_agent_settings(settings.clone())
        .expect("save settings");
    assert_eq!(store.agent_settings(), Ok(settings));

    store.remove(&a.id).expect("remove a");
    assert_eq!(names(&store.list().expect("list")), ["c", "b"]);
    // A folder added again starts untrusted.
    let again = store.add(&folders.path("a")).expect("add a again");
    assert!(!again.trusted);
    store.remove(&again.id).expect("remove a again");

    // A project moved to another folder keeps its id and name.
    let moved = store
        .relocate(&b.id, &folders.path("a"))
        .expect("relocate b");
    assert_eq!((&moved.id, moved.name.as_str()), (&b.id, "b"));
    assert_eq!(moved.root, folders.path("a").to_string_lossy());
    assert_eq!(
        store
            .relocate(&c.id, &folders.path("a"))
            .map_err(|e| e.code),
        Err(ErrorCode::BadRequest),
        "one folder is one project"
    );

    let gone = a.id;
    for result in [
        store.get(&gone).map(drop),
        store.touch(&gone).map(drop),
        store.state(&gone).map(drop),
        store.update_state(&gone, ProjectStatePatch::default()),
        store.set_trusted(&gone, None).map(drop),
        store.trusted_config(&gone).map(drop),
        store.relocate(&gone, &folders.path("c")).map(drop),
        store.remove(&gone),
    ] {
        assert_eq!(result.map_err(|e| e.code), Err(ErrorCode::NotFound));
    }
}

#[test]
fn fake_meets_the_contract() {
    contract(&MemoryProjects::default(), &Folders::new());
}

#[test]
fn store_meets_the_contract() {
    let data = TempDir::new().expect("temp dir");
    contract(&Store::open(data.path()).expect("open"), &Folders::new());
}

#[test]
fn projects_and_order_survive_a_restart() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let before = {
        let store = Store::open(data.path()).expect("open");
        let a = store.add(&folders.path("a")).expect("add a");
        let b = store.add(&folders.path("b")).expect("add b");
        store.set_trusted(&b.id, Some(reviewed())).expect("trust b");
        store
            .set_agent_settings(AgentSettings {
                claude_path: Some("/opt/claude".into()),
                ..AgentSettings::default()
            })
            .expect("save settings");
        store.touch(&a.id).expect("touch a");
        store.touch(&b.id).expect("touch b");
        store.rename(&a.id, "app").expect("rename");
        store
            .set_groups(&Groups {
                next: 1,
                list: vec![Group {
                    id: GroupId("g0".into()),
                    name: "spark".into(),
                    projects: vec![a.id.clone()],
                    read_only: Vec::new(),
                }],
            })
            .expect("keep groups");
        store
            .update_state(&a.id, full(sample_state()))
            .expect("save state");
        store.list().expect("list")
    };
    let store = Store::open(data.path()).expect("reopen");
    assert_eq!(store.state(&before[1].id), Ok(sample_state()));
    assert!(before[0].trusted);
    assert_eq!(store.trusted_config(&before[0].id), Ok(Some(reviewed())));
    assert_eq!(store.list(), Ok(before.clone()));
    let path = store.agent_settings().expect("settings").claude_path;
    assert_eq!(path.as_deref(), Some("/opt/claude"));
    assert_eq!(
        store.groups().expect("groups").list[0].projects,
        [before[1].id.clone()]
    );
    assert_eq!(before[1].name, "app");
}

fn reviewed() -> ProjectAgentConfig {
    use ovra_core::protocol::agents::{ConfigItem, ConfigKind};
    ProjectAgentConfig {
        fingerprint: "f1".into(),
        items: vec![ConfigItem {
            path: ".claude/settings.json".into(),
            kind: ConfigKind::Hooks,
            entries: vec!["Stop: ./done.sh".into()],
        }],
    }
}

fn sample_state() -> ProjectState {
    ProjectState {
        open_files: vec!["src/main.rs".into(), "README.md".into()],
        active_file: Some("README.md".into()),
        expanded_dirs: vec!["src".into()],
        pinned_files: vec!["README.md".into()],
        second_group: None,
    }
}

fn full(state: ProjectState) -> ProjectStatePatch {
    ProjectStatePatch {
        open_files: Some(state.open_files),
        active_file: Some(state.active_file),
        expanded_dirs: Some(state.expanded_dirs),
        pinned_files: Some(state.pinned_files),
        second_group: state.second_group,
    }
}

#[test]
fn removing_a_project_drops_its_state() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let a = store.add(&folders.path("a")).expect("add a");
    store
        .update_state(&a.id, full(sample_state()))
        .expect("save state");
    store.remove(&a.id).expect("remove a");
    let rows: u32 = store
        .db()
        .query_row("SELECT count(*) FROM project_state", [], |row| row.get(0))
        .expect("count");
    assert_eq!(rows, 0);
    let again = store.add(&folders.path("a")).expect("add a again");
    assert_eq!(store.state(&again.id), Ok(ProjectState::default()));
}

#[test]
fn saved_state_tolerates_missing_and_unknown_fields() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let a = store.add(&folders.path("a")).expect("add a");
    store
        .db()
        .execute(
            "INSERT INTO project_state (project_id, state) VALUES (?1, ?2)",
            params![a.id.0, r#"{"open_files": ["a.rs"], "gone_field": 1}"#],
        )
        .expect("insert");
    let state = store.state(&a.id).expect("state");
    assert_eq!(state.open_files, ["a.rs"]);
    assert_eq!(state.active_file, None);
    // A state saved before the split editor opens one group.
    assert_eq!(state.second_group, None);
}

#[test]
fn the_second_editor_group_is_kept_and_closed() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let a = {
        let store = Store::open(data.path()).expect("open");
        let a = store.add(&folders.path("a")).expect("add a");
        let group = EditorGroup {
            open_files: vec!["b.rs".into(), "c.rs".into()],
            active_file: Some("c.rs".into()),
            pinned_files: vec!["b.rs".into()],
        };
        let patch = ProjectStatePatch {
            second_group: Some(group),
            ..full(sample_state())
        };
        store.update_state(&a.id, patch).expect("save state");
        a
    };
    // Reopened: both groups come back.
    let store = Store::open(data.path()).expect("reopen");
    let state = store.state(&a.id).expect("state");
    assert_eq!(state.open_files, sample_state().open_files);
    let second = state.second_group.expect("second group");
    assert_eq!(
        (second.open_files, second.active_file, second.pinned_files),
        (
            vec!["b.rs".to_owned(), "c.rs".to_owned()],
            Some("c.rs".to_owned()),
            vec!["b.rs".to_owned()]
        )
    );
    let close = ProjectStatePatch {
        second_group: Some(EditorGroup::default()),
        ..ProjectStatePatch::default()
    };
    store.update_state(&a.id, close).expect("close group");
    assert_eq!(store.state(&a.id), Ok(sample_state()));
}

#[test]
fn data_dir_is_created() {
    let data = TempDir::new().expect("temp dir");
    let nested = data.path().join("x/y");
    Store::open(&nested).expect("open");
    assert!(nested.join(DB_FILE).is_file());
}

#[test]
fn one_folder_is_one_project() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let a = store.add(&folders.path("a")).expect("add a");
    let roundabout = folders.path("b").join("../a/");
    assert_eq!(store.add(&roundabout), Ok(a.clone()));
    #[cfg(unix)]
    {
        let link = folders.path("link");
        std::os::unix::fs::symlink(folders.path("a"), &link).expect("symlink");
        assert_eq!(store.add(&link), Ok(a));
    }
}

#[test]
fn only_existing_folders_can_be_added() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let missing = store.add(&folders.path("missing"));
    assert_eq!(missing.map_err(|e| e.code), Err(ErrorCode::NotFound));
    let file = folders.path("file.txt");
    std::fs::write(&file, "x").expect("write file");
    assert_eq!(
        store.add(&file).map_err(|e| e.code),
        Err(ErrorCode::BadRequest)
    );
    assert_eq!(store.list(), Ok(Vec::new()));
}

#[test]
fn touch_is_strictly_increasing() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let a = store.add(&folders.path("a")).expect("add a");
    let b = store.add(&folders.path("b")).expect("add b");
    // Far in the future, as if the clock stepped back afterwards.
    store
        .db()
        .execute(
            "UPDATE projects SET last_opened_ms = ?1 WHERE id = ?2",
            params![u64::from(u32::MAX) * 1000, a.id.0],
        )
        .expect("set time");
    let b = store.touch(&b.id).expect("touch b");
    assert_eq!(b.last_opened_ms, Some(u64::from(u32::MAX) * 1000 + 1));
    assert_eq!(names(&store.list().expect("list")), ["b", "a"]);
}

#[test]
fn a_newer_schema_is_refused() {
    let data = TempDir::new().expect("temp dir");
    drop(Store::open(data.path()).expect("open"));
    Connection::open(data.path().join(DB_FILE))
        .and_then(|db| db.pragma_update(None, "user_version", MIGRATIONS.len() + 1))
        .expect("bump version");
    let err = Store::open(data.path()).expect_err("must refuse");
    assert_eq!(err.code, ErrorCode::Internal);
    assert!(err.message.contains("newer"), "{}", err.message);
}

#[tokio::test]
async fn switching_projects_through_the_core_is_remembered() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let fs = Arc::new(MemoryFs::default());
    let core = Core::builder("test")
        .projects(Arc::new(Store::open(data.path()).expect("open")))
        .fs(fs.clone())
        .build();
    let call = async |request| match core.handle(Request::Projects(request)).await {
        Ok(Response::Projects(response)) => response,
        other => panic!("unexpected {other:?}"),
    };
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let root = folders.path(name).to_string_lossy().into_owned();
        match call(ProjectsRequest::Add { root }).await {
            ProjectsResponse::Project(p) => ids.push(p.id),
            other => panic!("unexpected {other:?}"),
        }
    }
    for id in [&ids[0], &ids[1], &ids[0]] {
        call(ProjectsRequest::Open { id: id.clone() }).await;
    }
    assert_eq!(fs.watched_ids(), [ids[0].clone()]);
    drop(core);

    // A fresh store over the same data sees the same order.
    let reopened = Store::open(data.path()).expect("reopen");
    assert_eq!(names(&reopened.list().expect("list")), ["a", "b"]);
}

#[test]
fn a_database_from_the_first_schema_is_upgraded() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let root = folders.path("a").to_string_lossy().into_owned();
    {
        let db = Connection::open(data.path().join(DB_FILE)).expect("create");
        db.execute_batch(MIGRATIONS[0]).expect("first schema");
        db.pragma_update(None, "user_version", 1).expect("version");
        db.execute(
            "INSERT INTO projects (id, name, root, added_ms) VALUES ('old', 'a', ?1, 1)",
            [&root],
        )
        .expect("insert");
    }
    let store = Store::open(data.path()).expect("upgrade");
    let id = ProjectId("old".into());
    store
        .update_state(&id, full(sample_state()))
        .expect("save state");
    assert_eq!(store.state(&id), Ok(sample_state()));
    assert!(!store.get(&id).expect("get").trusted);
}

#[test]
fn a_project_trusted_before_trust_kept_its_settings_counts_as_changed() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let root = folders.path("a").to_string_lossy().into_owned();
    {
        let db = Connection::open(data.path().join(DB_FILE)).expect("create");
        for sql in &MIGRATIONS[..3] {
            db.execute_batch(sql).expect("old schema");
        }
        db.pragma_update(None, "user_version", 3).expect("version");
        db.execute(
            "INSERT INTO projects (id, name, root, added_ms, trusted) VALUES ('old', 'a', ?1, 1, 1)",
            [&root],
        )
        .expect("insert");
    }
    let store = Store::open(data.path()).expect("upgrade");
    let config = store.trusted_config(&ProjectId("old".into()));
    assert_eq!(config, Ok(Some(ProjectAgentConfig::default())));
}

#[test]
fn a_projects_policy_is_kept_across_opens() {
    use ovra_core::protocol::policy::{Policy, PolicyAction, PolicyRule};

    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let a = store.add(&folders.path("a")).expect("add a");
    assert_eq!(store.policy(&a.id), Ok(Policy::default()));
    let policy = Policy {
        quiet: false,
        ask_commands: false,
        unsandboxed: false,
        saved_answers: None,
        unsandboxed_commands: false,
        full_access: false,
        bypass: false,
        auto: false,
        rules: vec![PolicyRule {
            tool: "Bash".into(),
            pattern: Some("npm test".into()),
            action: PolicyAction::Auto,
            exact: false,
            from_approval: true,
            added_ms: None,
        }],
        new_tasks: None,
        suggested: false,
        levels: Vec::new(),
    };
    store.set_policy(&a.id, &policy).expect("set");
    drop(store);
    let store = Store::open(data.path()).expect("reopen");
    assert_eq!(store.policy(&a.id), Ok(policy.clone()));
    let gone = ProjectId("p9".into());
    assert_eq!(
        store.policy(&gone).map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
    assert_eq!(
        store.set_policy(&gone, &policy).map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
}

#[test]
fn a_projects_allowlist_is_kept_across_opens() {
    use ovra_core::protocol::netproxy::{AllowedHost, Allowlist};

    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let a = store.add(&folders.path("a")).expect("add a");
    assert_eq!(store.allowlist(&a.id), Ok(Allowlist::default()));
    let allowlist = Allowlist {
        hosts: vec![AllowedHost {
            host: "registry.npmjs.org".into(),
            port: Some(8443),
        }],
    };
    store.set_allowlist(&a.id, &allowlist).expect("set");
    drop(store);
    let store = Store::open(data.path()).expect("reopen");
    assert_eq!(store.allowlist(&a.id), Ok(allowlist.clone()));
    assert_eq!(store.policy(&a.id), Ok(Default::default()));
    let gone = ProjectId("p9".into());
    assert_eq!(
        store.set_allowlist(&gone, &allowlist).map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
}

#[test]
fn a_projects_servers_are_kept_across_opens() {
    use ovra_core::protocol::catalog::{ServerPin, ServerPins};

    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    let store = Store::open(data.path()).expect("open");
    let a = store.add(&folders.path("a")).expect("add a");
    assert_eq!(store.servers(&a.id), Ok(ServerPins::default()));
    let mut servers = ServerPins::default();
    servers.servers.insert(
        "docs".into(),
        ServerPin {
            definition: r#"{"command":"docs"}"#.into(),
            tools_off: vec!["search".into()],
            ..ServerPin::default()
        },
    );
    store.set_servers(&a.id, &servers).expect("set");
    drop(store);
    let store = Store::open(data.path()).expect("reopen");
    assert_eq!(store.servers(&a.id), Ok(servers));
}

#[test]
fn files_changed_underneath_never_crash_the_app() {
    let (data, folders) = (TempDir::new().expect("temp dir"), Folders::new());
    // Left over by an Ovra that kept the WAL index in it and crashed.
    let shm = data.path().join(format!("{DB_FILE}-shm"));
    std::fs::write(&shm, [0xAB; 32 * 1024]).expect("leftover index");
    let store = Store::open(data.path()).expect("open");
    store.add(&folders.path("a")).expect("add a");
    // With the index mapped from this file, truncating it made the next
    // read fault with SIGBUS and took the whole app down.
    std::fs::File::options()
        .write(true)
        .open(&shm)
        .and_then(|f| f.set_len(0))
        .expect("truncate");
    store.add(&folders.path("b")).expect("add b");
    std::fs::remove_file(&shm).expect("delete");
    store.add(&folders.path("c")).expect("add c");
    assert_eq!(names(&store.list().expect("list")), ["a", "b", "c"]);
}

#[test]
fn commits_sync_at_checkpoints_not_each_write() {
    let data = TempDir::new().expect("temp dir");
    let store = Store::open(data.path()).expect("open");
    let synchronous: i64 = store
        .db()
        .pragma_query_value(None, "synchronous", |row| row.get(0))
        .expect("synchronous");
    // 1 = NORMAL (2 = FULL, the default).
    assert_eq!(synchronous, 1);
}

#[test]
fn a_store_in_use_is_refused_and_says_why() {
    let data = TempDir::new().expect("temp dir");
    let first = Store::open(data.path()).expect("open");
    let shm = data.path().join(format!("{DB_FILE}-shm"));
    assert!(!shm.exists(), "the WAL index must not be a shared mapping");
    let err = Store::open(data.path()).expect_err("must refuse");
    assert!(err.message.contains("another Ovra"), "{}", err.message);
    drop(first);
    Store::open(data.path()).expect("open once the first is gone");
}

#[test]
fn a_crashed_shared_mode_store_is_recovered() {
    let (live, copy) = (
        TempDir::new().expect("temp dir"),
        TempDir::new().expect("temp dir"),
    );
    drop(Store::open(live.path()).expect("create"));
    // An older Ovra: shared locking, rows still only in the WAL.
    let db = Connection::open(live.path().join(DB_FILE)).expect("open");
    db.pragma_update(None, "wal_autocheckpoint", 0)
        .expect("no checkpoint");
    db.execute(
        "INSERT INTO projects (id, root, name, added_ms) VALUES ('p1', '/r', 'kept', 1)",
        [],
    )
    .expect("insert");
    // Copied while it is open, as a crash leaves the files.
    for suffix in ["", "-wal", "-shm"] {
        let name = format!("{DB_FILE}{suffix}");
        std::fs::copy(live.path().join(&name), copy.path().join(&name)).expect("copy");
    }
    let store = Store::open(copy.path()).expect("recover");
    assert_eq!(names(&store.list().expect("list")), ["kept"]);
}

#[test]
fn enclosing_repo_names_the_repository_a_project_sits_in() {
    let dir = TempDir::new().expect("temp dir");
    let base = dir.path().canonicalize().expect("canonical temp dir");
    let ios = base.join("tgym").join("apps").join("ios");
    std::fs::create_dir_all(&ios).expect("create folders");
    assert_eq!(enclosing_repo(&ios, None), None, "no repository above");

    std::fs::create_dir(base.join("tgym").join(".git")).expect("create .git");
    assert_eq!(enclosing_repo(&ios, None).as_deref(), Some("tgym"));
    // A repository's own root has no parent to show.
    assert_eq!(enclosing_repo(&base.join("tgym"), None), None);
    // A repository in the home folder, or above it, names nothing.
    assert_eq!(enclosing_repo(&ios, Some(&base.join("tgym"))), None);
    assert_eq!(enclosing_repo(&ios, Some(&ios)), None);
}

#[test]
fn a_worktree_reads_as_its_main_checkout_s_repository() {
    // The layout `git worktree add ../wt` and a submodule leave, as files.
    let dir = TempDir::new().expect("temp dir");
    let base = dir.path().canonicalize().expect("canonical temp dir");
    let git = base.join("main").join(".git");
    std::fs::create_dir_all(git.join("worktrees").join("wt")).expect("git folders");
    std::fs::create_dir_all(git.join("modules").join("sub")).expect("module folder");
    std::fs::write(
        git.join("worktrees").join("wt").join("commondir"),
        "../..\n",
    )
    .expect("commondir");
    for (folder, gitdir) in [
        ("wt", "../main/.git/worktrees/wt"),
        ("sub", "../main/.git/modules/sub"),
    ] {
        std::fs::create_dir(base.join(folder)).expect("folder");
        std::fs::write(
            base.join(folder).join(".git"),
            format!("gitdir: {gitdir}\n"),
        )
        .expect(".git");
    }
    std::fs::create_dir(base.join("plain")).expect("folder");
    let main = checkout_at(&base.join("main")).expect("main checkout");
    assert_eq!((main.repository.clone(), main.linked), (git.clone(), false));
    let wt = checkout_at(&base.join("wt")).expect("worktree");
    assert_eq!((wt.repository, wt.linked), (git.clone(), true));
    let sub = checkout_at(&base.join("sub")).expect("submodule");
    assert_eq!(
        (sub.repository, sub.linked),
        (git.join("modules").join("sub"), false)
    );
    assert_eq!(checkout_at(&base.join("plain")), None);
    assert_eq!(checkout_at(&base.join("gone")), None);
}

#[test]
fn the_single_orchestration_document_becomes_one_part() {
    let data = TempDir::new().expect("temp dir");
    let last = MIGRATIONS
        .iter()
        .position(|sql| sql.contains("CREATE TABLE orchestration"))
        .expect("the orchestration migration");
    {
        let db = Connection::open(data.path().join(DB_FILE)).expect("create");
        for sql in &MIGRATIONS[..last] {
            db.execute_batch(sql).expect("old schema");
        }
        db.pragma_update(None, "user_version", last)
            .expect("version");
        db.execute(
            "INSERT INTO settings (key, value) VALUES ('orchestration', '{\"tasks_made\":3}')",
            [],
        )
        .expect("insert");
    }
    let store = Store::open(data.path()).expect("upgrade");
    let parts = ovra_core::services::SessionStore::load_orchestration(&store).expect("load");
    assert_eq!(parts, [("all".to_owned(), "{\"tasks_made\":3}".to_owned())]);
    let left: Option<String> = store
        .db()
        .query_row(
            "SELECT value FROM settings WHERE key = 'orchestration'",
            [],
            |r| r.get(0),
        )
        .optional()
        .expect("read");
    assert_eq!(left, None);
}
