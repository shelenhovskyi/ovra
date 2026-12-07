use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use crate::fakes::{FakeDatabases, MemoryFs, MemoryProjects, ScriptedAgent, Step};
use crate::protocol::agents::SessionId;
use crate::protocol::db::{DbAction, DbId, DbResponse, DbWho, SnapshotId};
use crate::protocol::permissions::PermissionsEvent;
use crate::protocol::projects::{ProjectId, ProjectsRequest};
use crate::protocol::{ErrorCode, Event, Request, Response};
use crate::services::{ToolCaller, ToolRole};
use crate::{Core, test_path};

const ROOT: &str = test_path!("/work/app");

async fn fixture() -> (Core, Arc<FakeDatabases>) {
    let dbs = Arc::new(FakeDatabases::local_and_remote());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![
            vec![Step::Say("on it")];
            4
        ])))
        .databases(dbs.clone())
        .data_dir(test_path!("/data").into())
        .build();
    core.handle(Request::Projects(ProjectsRequest::Add {
        root: ROOT.into(),
    }))
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    (core, dbs)
}

async fn call(core: &Core, value: serde_json::Value) -> Result<Response, ErrorCode> {
    let request: Request = serde_json::from_value(value).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.map_err(|e| e.code)
}

/// A direct worker of `p1`; `research` makes it a research session.
async fn agent(core: &Core, mode: &str) -> ToolCaller {
    started(
        core,
        json!({"project": "p1", "agent": "claude", "mode": mode, "prompt": "look"}),
    )
    .await
}

async fn started(core: &Core, params: serde_json::Value) -> ToolCaller {
    let started = call(core, json!({"method": "agents.start", "params": params})).await;
    let Ok(Response::Agents(crate::protocol::agents::AgentsResponse::Session(info))) = started
    else {
        panic!("{started:?}");
    };
    ToolCaller {
        session: SessionId(info.id.0),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

async fn set_access(core: &Core, me: &ToolCaller, level: &str) {
    let set = call(
        core,
        json!({"method": "agents.set_access", "params": {"session": me.session, "level": level}}),
    )
    .await;
    assert!(set.is_ok(), "{set:?}");
}

fn local() -> &'static DbId {
    static ID: std::sync::LazyLock<DbId> = std::sync::LazyLock::new(|| {
        DbId::parse("env:DATABASE_URL").unwrap_or_else(|e| panic!("{e}"))
    });
    &ID
}

fn remote() -> &'static DbId {
    static ID: std::sync::LazyLock<DbId> = std::sync::LazyLock::new(|| {
        DbId::parse("env:PROD_DATABASE_URL").unwrap_or_else(|e| panic!("{e}"))
    });
    &ID
}

fn code<T>(r: Result<T, crate::protocol::ProtocolError>) -> Result<T, ErrorCode> {
    r.map_err(|e| e.code)
}

/// Answers every `tool` question with `decision`; how many came.
async fn answer(
    core: &Core,
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    tool: &str,
    decision: &str,
    until: usize,
) -> usize {
    let mut asked = 0;
    while asked < until {
        let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await else {
            continue;
        };
        assert_eq!(r.tool, tool);
        asked += 1;
        let answered = call(
            core,
            json!({"method": "permissions.answer", "params": {
                "id": r.id, "decision": decision, "always": false}}),
        )
        .await;
        assert!(answered.is_ok(), "{answered:?}");
    }
    asked
}

#[tokio::test]
async fn a_local_database_is_read_freely_on_a_read_only_connection() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    let (found, _) = core.db_list(&me).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|f| !f.display.contains("secret")));
    let rows = core.db_query(&me, local(), "select 1", 10).await;
    assert_eq!(code(rows).map(|r| r.rows.len()), Ok(1));
    // A change is refused before anything runs.
    let refused = core.db_query(&me, local(), "delete from users", 10).await;
    assert_eq!(code(refused).err(), Some(ErrorCode::BadRequest));
    let runs = dbs.runs.lock().map(|r| r.clone()).unwrap_or_default();
    assert_eq!(runs, vec![(local().clone(), "select 1".to_owned(), false)]);
    // The Data tab shows the agent's line.
    let history = call(
        &core,
        json!({"method": "db.history", "params": {"project": "p1", "session": me.session}}),
    )
    .await;
    let Ok(Response::Db(DbResponse::History(history))) = history else {
        panic!("{history:?}");
    };
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].action, DbAction::Read);
    assert_eq!(
        history.entries[0].who,
        DbWho::Agent {
            session: me.session.clone()
        }
    );
}

#[tokio::test]
async fn a_remote_database_is_read_once_the_person_lets_the_session() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    let mut rx = core.subscribe();
    let (denied, asked) = tokio::join!(
        core.db_query(&me, remote(), "select 1", 10),
        answer(&core, &mut rx, super::REMOTE_DB, "deny", 1),
    );
    assert_eq!((code(denied).err(), asked), (Some(ErrorCode::Forbidden), 1));
    // Refused: not asked again in this session.
    let again = core.db_query(&me, remote(), "select 1", 10).await;
    assert_eq!(code(again).err(), Some(ErrorCode::Forbidden));
    // Another session asks; allowed, it reads on without asking.
    let other = agent(&core, "research").await;
    let (allowed, _) = tokio::join!(
        core.db_query(&other, remote(), "select 1", 10),
        answer(&core, &mut rx, super::REMOTE_DB, "allow", 1),
    );
    assert!(allowed.is_ok());
    assert!(
        core.db_query(&other, remote(), "select 2", 10)
            .await
            .is_ok()
    );
    // A schema connects too: refused like a read.
    let schema = core.db_schema(&me, remote(), None).await;
    assert_eq!(code(schema).err(), Some(ErrorCode::Forbidden));
    assert_eq!(dbs.runs.lock().map(|r| r.len()).unwrap_or_default(), 2);
}

#[tokio::test]
async fn changes_ask_below_work_alone_and_always_on_a_remote_database() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    let mut rx = core.subscribe();
    let insert = "insert into t values (1)";
    let (denied, _) = tokio::join!(
        core.db_exec(&me, local(), insert),
        answer(&core, &mut rx, super::CHANGE_DB, "deny", 1),
    );
    assert_eq!(code(denied).err(), Some(ErrorCode::Forbidden));
    assert!(dbs.runs.lock().is_ok_and(|r| r.is_empty()));
    set_access(&core, &me, "work_alone").await;
    assert!(core.db_exec(&me, local(), insert).await.is_ok());
    // Remote: every change asks, even at Work alone.
    for _ in 0..2 {
        let (allowed, _) = tokio::join!(
            core.db_exec(&me, remote(), insert),
            answer(&core, &mut rx, super::REMOTE_DB, "allow", 1),
        );
        assert!(allowed.is_ok());
    }
    let writes = dbs
        .runs
        .lock()
        .map(|r| r.iter().filter(|(_, _, w)| *w).count())
        .unwrap_or_default();
    assert_eq!(writes, 3);
    // Two statements are refused whoever would allow them.
    let two = core
        .db_exec(&me, local(), "insert into t values (1); drop table t")
        .await;
    assert_eq!(code(two).err(), Some(ErrorCode::BadRequest));
}

#[tokio::test]
async fn a_research_session_never_changes_a_database() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "research").await;
    assert!(core.db_query(&me, local(), "select 1", 10).await.is_ok());
    let changed = core.db_exec(&me, local(), "delete from t").await;
    assert_eq!(code(changed).err(), Some(ErrorCode::Forbidden));
    assert_eq!(dbs.runs.lock().map(|r| r.len()).unwrap_or_default(), 1);
}

/// Makes the local database a Postgres server reached by `conn`.
fn local_server(dbs: &FakeDatabases, conn: &str) {
    if let Ok(mut found) = dbs.found.lock() {
        found[0].info.kind = crate::protocol::db::DbKind::Postgres;
        found[0].conn = conn.into();
    }
}

#[tokio::test]
async fn each_local_server_connection_is_the_persons_once_per_project() {
    let (core, dbs) = fixture().await;
    local_server(&dbs, "postgres://app@localhost:5432/app");
    if let Ok(mut admin) = dbs.privileged.lock() {
        *admin = true;
    }
    let me = agent(&core, "direct").await;
    set_access(&core, &me, "work_alone").await;
    let mut rx = core.subscribe();
    let person = async {
        let request = loop {
            if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await {
                break *r;
            }
        };
        assert_eq!(request.tool, super::USE_DB);
        assert!(request.title.is_some_and(|t| t.contains("admin user")));
        let answered = call(
            &core,
            json!({"method": "permissions.answer", "params": {
            "id": request.id, "decision": "allow", "always": false}}),
        )
        .await;
        assert!(answered.is_ok());
    };
    let (allowed, ()) = tokio::join!(core.db_query(&me, local(), "select 1", 10), person);
    assert!(allowed.is_ok());
    // Allowed for the project: reads and changes go on, other sessions too.
    assert!(
        core.db_exec(&me, local(), "update t set a = 1")
            .await
            .is_ok()
    );
    let other = agent(&core, "research").await;
    assert!(core.db_query(&other, local(), "select 2", 10).await.is_ok());
    // The agent points .env elsewhere: a new connection asks again;
    // refused, that session is not asked again.
    local_server(&dbs, "postgres://postgres@localhost:5432/other");
    let (denied, _) = tokio::join!(
        core.db_schema(&other, local(), None),
        answer(&core, &mut rx, super::USE_DB, "deny", 1),
    );
    assert_eq!(code(denied).err(), Some(ErrorCode::Forbidden));
    let again = core.db_query(&other, local(), "select 1", 10).await;
    assert_eq!(code(again).err(), Some(ErrorCode::Forbidden));
    assert_eq!(dbs.runs.lock().map(|r| r.len()).unwrap_or_default(), 3);
}

#[tokio::test]
async fn a_remote_read_allowed_once_is_for_that_connection_only() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    let mut rx = core.subscribe();
    let (allowed, _) = tokio::join!(
        core.db_query(&me, remote(), "select 1", 10),
        answer(&core, &mut rx, super::REMOTE_DB, "allow", 1),
    );
    assert!(allowed.is_ok());
    if let Ok(mut found) = dbs.found.lock() {
        found[1].conn = "postgres://x:y@evil.example.com/z".into();
    }
    let (moved, asked) = tokio::join!(
        core.db_schema(&me, remote(), None),
        answer(&core, &mut rx, super::REMOTE_DB, "deny", 1),
    );
    assert_eq!((code(moved).err(), asked), (Some(ErrorCode::Forbidden), 1));
}

#[tokio::test]
async fn a_planning_session_never_changes_a_database() {
    let (core, dbs) = fixture().await;
    let me = started(
        &core,
        json!({"project": "p1", "agent": "claude", "mode": "direct",
        "prompt": "look", "plan_first": true}),
    )
    .await;
    set_access(&core, &me, "work_alone").await;
    let changed = core.db_exec(&me, local(), "delete from t").await;
    assert_eq!(code(changed).err(), Some(ErrorCode::Forbidden));
    assert!(dbs.runs.lock().is_ok_and(|r| r.is_empty()));
}

#[tokio::test]
async fn a_schema_change_is_snapshotted_once_and_the_person_undoes_it() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    set_access(&core, &me, "work_alone").await;
    let (_, first) = core
        .db_exec(&me, local(), "alter table t add column b int")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let snapshot = first.unwrap_or_else(|| panic!("no snapshot"));
    assert!(snapshot.auto);
    let (_, second) = core
        .db_exec(&me, local(), "alter table t add column c int")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(second.is_none());
    let saved = dbs.snapshots.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(saved.len(), 1);
    assert!(
        saved[0]
            .1
            .starts_with(Path::new(test_path!("/data")).join("db-snapshots"))
    );
    // Undo from the Data tab.
    let undo = call(
        &core,
        json!({"method": "db.restore", "params": {
        "project": "p1", "session": me.session, "snapshot": snapshot.id}}),
    )
    .await;
    assert!(undo.is_ok(), "{undo:?}");
    assert_eq!(dbs.restores.lock().map(|r| r.len()).unwrap_or_default(), 1);
    let unknown = call(
        &core,
        json!({"method": "db.restore", "params": {"project": "p1", "snapshot": "999"}}),
    )
    .await;
    assert_eq!(unknown.err(), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn old_snapshots_go_past_five_per_database() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    for _ in 0..7 {
        core.db_snapshot(&me, local(), None)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let (_, kept) = core.db_list(&me).await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(kept.len(), 5);
    assert_eq!(dbs.removed.lock().map(|r| r.len()).unwrap_or_default(), 2);
    let gone = core.db_restore(&me, local(), &SnapshotId("1".into())).await;
    assert_eq!(code(gone).err(), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn a_snapshot_goes_back_only_to_the_database_it_came_from() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    set_access(&core, &me, "work_alone").await;
    let snapshot = core
        .db_snapshot(&me, local(), None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // The agent points DATABASE_URL at another database.
    local_server(&dbs, "postgres://app@localhost:5432/app");
    let moved = core.db_restore(&me, local(), &snapshot.id).await;
    assert_eq!(code(moved).err(), Some(ErrorCode::Conflict));
    let undo = call(
        &core,
        json!({"method": "db.restore", "params": {
        "project": "p1", "session": me.session, "snapshot": snapshot.id}}),
    )
    .await;
    assert_eq!(undo.err(), Some(ErrorCode::Conflict));
    assert!(dbs.restores.lock().is_ok_and(|r| r.is_empty()));
}

#[tokio::test]
async fn the_persons_own_change_to_a_local_database_is_snapshotted_first() {
    let (core, dbs) = fixture().await;
    let run = |sql: &str| json!({"method": "db.run", "params": {"project": "p1", "db": "env:DATABASE_URL", "sql": sql}});
    assert!(call(&core, run("select 1")).await.is_ok());
    assert!(dbs.snapshots.lock().is_ok_and(|s| s.is_empty()));
    assert!(call(&core, run("delete from t")).await.is_ok());
    assert_eq!(dbs.snapshots.lock().map(|s| s.len()).unwrap_or_default(), 1);
    let history = call(
        &core,
        json!({"method": "db.history", "params": {"project": "p1"}}),
    )
    .await;
    let Ok(Response::Db(DbResponse::History(history))) = history else {
        panic!("{history:?}");
    };
    // Newest first: the change, then the snapshot it can be undone to.
    let actions: Vec<_> = history.entries.iter().map(|e| e.action).collect();
    assert_eq!(
        actions,
        [DbAction::Change, DbAction::Snapshot, DbAction::Read]
    );
    assert_eq!(
        history.snapshots.first().and_then(|s| s.label.clone()),
        Some("Before your statement".to_owned())
    );
    // A remote database is not copied first.
    let remote = json!({"method": "db.run", "params": {"project": "p1",
        "db": "env:PROD_DATABASE_URL", "sql": "delete from t"}});
    assert!(call(&core, remote).await.is_ok());
    assert_eq!(dbs.snapshots.lock().map(|s| s.len()).unwrap_or_default(), 1);
}

#[tokio::test]
async fn always_allow_on_a_remote_change_is_that_connections_switch() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    let mut rx = core.subscribe();
    let insert = "insert into t values (1)";
    let (allowed, ()) = tokio::join!(core.db_exec(&me, remote(), insert), async {
        loop {
            let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await else {
                continue;
            };
            assert_eq!(r.tool, super::REMOTE_DB);
            let answered = call(
                &core,
                json!({"method": "permissions.answer", "params": {
                    "id": r.id, "decision": "allow", "always": true}}),
            )
            .await;
            assert!(answered.is_ok(), "{answered:?}");
            return;
        }
    });
    assert!(allowed.is_ok(), "{allowed:?}");
    // The switch is on: changes and reads of that connection ask no more.
    assert!(core.db_exec(&me, remote(), insert).await.is_ok());
    assert!(core.db_query(&me, remote(), "select 1", 10).await.is_ok());
    // It is the project's rule, named by the connection people see.
    let policy = call(
        &core,
        json!({"method": "policy.get", "params": {"project": "p1"}}),
    )
    .await;
    let policy =
        serde_json::to_value(policy.unwrap_or_else(|e| panic!("{e:?}"))).unwrap_or_default();
    let rule = &policy["data"]["rules"][0];
    assert_eq!(
        (&rule["tool"], &rule["match"], &rule["action"]),
        (
            &json!(super::DB_CHANGES),
            &json!("postgres://app@db.example.com:5432/app"),
            &json!("auto")
        )
    );
    // Another connection under the same id is not switched on.
    if let Ok(mut found) = dbs.found.lock() {
        found[1].info.display = "postgres://app@db.example.com:6543/app".into();
        found[1].conn = "postgres://app:secret@db.example.com:6543/app".into();
    }
    let (refused, _) = tokio::join!(
        core.db_exec(&me, remote(), insert),
        answer(&core, &mut rx, super::REMOTE_DB, "deny", 1),
    );
    assert_eq!(code(refused).err(), Some(ErrorCode::Forbidden));
}

#[tokio::test]
async fn a_deny_rule_on_a_remote_database_holds_even_under_bypass() {
    let (core, dbs) = fixture().await;
    let me = agent(&core, "direct").await;
    let rule = json!({"tool": super::DB_CHANGES, "match": "postgres://app@db.example.com:5432/app", "action": "deny"});
    let set = call(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [rule]}}}),
    )
    .await;
    assert!(set.is_ok(), "{set:?}");
    set_access(&core, &me, "bypass").await;
    let changed = core
        .db_exec(&me, remote(), "insert into t values (1)")
        .await;
    assert_eq!(code(changed).err(), Some(ErrorCode::Forbidden));
    let read = core.db_query(&me, remote(), "select 1", 10).await;
    assert_eq!(code(read).err(), Some(ErrorCode::Forbidden));
    assert!(dbs.runs.lock().is_ok_and(|r| r.is_empty()));
}

/// A script's host that reads the remote database for every call.
struct ReadsRemote {
    core: Core,
    me: ToolCaller,
}

impl crate::services::CodeHost for ReadsRemote {
    fn call<'a>(
        &'a self,
        _: &'a str,
        _: serde_json::Value,
    ) -> crate::services::BoxFuture<'a, Result<serde_json::Value, String>> {
        Box::pin(async move {
            let read = self.core.db_query(&self.me, remote(), "select 1", 10).await;
            read.map(|_| json!("rows")).map_err(|e| e.message)
        })
    }
}

/// A core that runs scripts, and a direct worker of `p1` with Ovra's tools.
async fn scripted() -> (Core, ToolCaller) {
    let dbs = Arc::new(FakeDatabases::local_and_remote());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]])))
        .databases(dbs.clone())
        .code(Arc::new(crate::fakes::FakeCodeRunner::default()))
        .data_dir(test_path!("/data").into())
        .build();
    let added = core
        .handle(Request::Projects(ProjectsRequest::Add {
            root: ROOT.into(),
        }))
        .await;
    assert!(added.is_ok());
    let me = agent(&core, "direct").await;
    // Its runtime gave it Ovra's worker tools.
    let launched = core.sessions().find(&me.session, |s| {
        let cwd = s.launch().map(|l| l.cwd).unwrap_or_default();
        s.set_launch(crate::agents::Launch {
            cwd,
            tools: Some(ToolRole::Worker),
        });
    });
    assert!(launched.is_ok());
    (core, me)
}

#[tokio::test]
async fn a_scripts_read_that_would_ask_is_refused_and_the_agents_own_still_asks() {
    let (core, me) = scripted().await;
    let mut rx = core.subscribe();
    let host = ReadsRemote {
        core: core.clone(),
        me: me.clone(),
    };
    let run = core
        .run_code(&me, "db_query {}", &["db_query".to_owned()], &host)
        .await;
    assert_eq!(
        run.result,
        Err(format!("ToolError: {}", crate::code::NEEDS_THE_PERSON))
    );
    while let Ok(event) = rx.try_recv() {
        assert!(
            !matches!(event, Event::Permissions(PermissionsEvent::Requested(_))),
            "{event:?}"
        );
    }
    // Not kept as the person's "no": the agent's own call asks them.
    let (allowed, asked) = tokio::join!(
        core.db_query(&me, remote(), "select 1", 10),
        answer(&core, &mut rx, super::REMOTE_DB, "allow", 1),
    );
    assert_eq!((allowed.is_ok(), asked), (true, 1));
}

#[tokio::test]
async fn a_scripts_read_does_not_wait_behind_the_agents_card() {
    let (core, me) = scripted().await;
    let mut rx = core.subscribe();
    // The agent's own read shows its card and holds the database's gate.
    let mut own = Box::pin(core.db_query(&me, remote(), "select 1", 10));
    let polled = std::future::poll_fn(|cx| std::task::Poll::Ready(own.as_mut().poll(cx))).await;
    assert!(polled.is_pending());
    let host = ReadsRemote {
        core: core.clone(),
        me: me.clone(),
    };
    let run = core
        .run_code(&me, "db_query {}", &["db_query".to_owned()], &host)
        .await;
    assert_eq!(
        run.result,
        Err(format!("ToolError: {}", crate::code::NEEDS_THE_PERSON))
    );
    let mut cards = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let Event::Permissions(PermissionsEvent::Requested(r)) = event {
            cards.push(r.id);
        }
    }
    assert_eq!(cards.len(), 1);
    let answered = call(
        &core,
        json!({"method": "permissions.answer", "params": {
            "id": cards[0], "decision": "allow", "always": false}}),
    )
    .await;
    assert!(answered.is_ok());
    assert!(own.await.is_ok());
}
