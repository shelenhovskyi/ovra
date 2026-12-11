//! Pushes with a recording sender and a paused clock: who gets one, what
//! it holds, how often, and what a gone subscription does.

use ovra_core::fakes::wait;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use ovra_core::protocol::agents::{AgentStatus, AgentsEvent, SessionId};
use ovra_core::protocol::board::{Author, BoardEntry, BoardEvent, EntryBody, EntryId, Recipient};
use ovra_core::protocol::orchestration::TaskId;
use ovra_core::protocol::permissions::PermissionsEvent;
use ovra_core::protocol::projects::ProjectId;
use ovra_core::protocol::review::{ReviewEvent, ReviewId};
use ring::agreement::{ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey};
use ring::rand::SystemRandom;
use serde_json::{Value, json};

use super::crypto::tests::{b64, open};
use super::*;
use crate::devices::Stored;
use crate::{Asset, Assets, RemoteServer};

/// The kind an event pushes, if any.
fn kind_of(event: &Event, quiet: &dyn Fn(&ProjectId) -> bool) -> Option<Kind> {
    pushable(event, quiet).map(|(kind, _)| kind)
}

/// Records every push and answers `status` (201 when unset).
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    sent: Mutex<Vec<Push>>,
    status: AtomicU16,
}

impl PushSend for Recorder {
    fn send(&self, push: Push) -> BoxFuture<'static, Result<u16, String>> {
        self.sent.lock().expect("lock").push(push);
        let status = match self.status.load(Ordering::SeqCst) {
            0 => 201,
            s => s,
        };
        Box::pin(async move { Ok(status) })
    }
}

impl Recorder {
    fn sent(&self) -> Vec<Push> {
        self.sent.lock().expect("lock").clone()
    }

    async fn wait_for(&self, n: usize) -> Vec<Push> {
        wait::until(&format!("{n} pushes sent"), || {
            self.sent.lock().expect("lock").len() >= n
        })
        .await;
        self.sent()
    }
}

/// A phone's push key pair and secret.
struct Phone {
    private: EphemeralPrivateKey,
    public: Vec<u8>,
    auth: Vec<u8>,
}

impl Phone {
    fn new() -> Self {
        let private = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).expect("key");
        let public = private
            .compute_public_key()
            .expect("public")
            .as_ref()
            .to_vec();
        Self {
            private,
            public,
            auth: b"sixteen byte sec".to_vec(),
        }
    }

    fn subscription(&self, endpoint: &str) -> Subscription {
        Subscription {
            endpoint: endpoint.into(),
            keys: Keys {
                p256dh: URL_SAFE_NO_PAD.encode(&self.public),
                auth: URL_SAFE_NO_PAD.encode(&self.auth),
            },
        }
    }

    fn read(self, body: &[u8]) -> Value {
        let as_public = &body[21..86];
        let plain = ring::agreement::agree_ephemeral(
            self.private,
            &UnparsedPublicKey::new(&ECDH_P256, as_public),
            |secret| open(secret, &self.public, &self.auth, body),
        )
        .expect("agree");
        serde_json::from_slice(&plain).expect("json")
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    shared: Arc<Shared>,
    core: Core,
    recorder: Arc<Recorder>,
    presence: Arc<ovra_core::fakes::FakePresence>,
    stop: CancellationToken,
}

/// Pushes running for phones `away` (not connected) and `here`
/// (connected), both subscribed, with the person away from the computer.
fn setup(away: &Phone, here: &Phone) -> Setup {
    setup_idle(away, here, None)
}

/// As [`setup`], with the computer idle for `idle` from the start.
fn setup_idle(away: &Phone, here: &Phone, idle: Option<Duration>) -> Setup {
    let dir = tempfile::tempdir().expect("dir");
    let assets: Assets = Arc::new(|_: &str| None::<Asset>);
    let recorder = Arc::new(Recorder::default());
    let presence = Arc::new(ovra_core::fakes::FakePresence::default());
    presence.set(idle);
    let server = RemoteServer::with_push(dir.path(), assets, recorder.clone(), presence.clone());
    let shared = server.shared.clone();
    for (id, phone) in [("away", away), ("here", here)] {
        let endpoint = format!("https://fcm.googleapis.com/fcm/send/{id}");
        let device = Stored {
            id: id.into(),
            name: id.into(),
            key: "k".into(),
            paired_at_ms: crate::now_ms(),
            seen_at_ms: None,
            push: Some(phone.subscription(&endpoint)),
            quiet: None,
        };
        shared.lock().devices.add(device).expect("add");
    }
    shared.lock().connected.push("here".into());
    let core = Core::new("test");
    let vapid = Arc::new(Vapid::load_or_create(dir.path()).expect("vapid"));
    let stop = CancellationToken::new();
    tokio::spawn(run(
        shared.clone(),
        core.clone(),
        core.subscribe(),
        vapid,
        stop.clone(),
    ));
    Setup {
        _dir: dir,
        shared,
        core,
        recorder,
        presence,
        stop,
    }
}

fn permission_requested() -> Event {
    let request = serde_json::from_value(json!({
        "id": "p1", "session": "s1", "project": "pr1", "tool": "Bash",
        "input": {"command": "rm -rf secret-project"}, "title": "Delete the secret project",
    }))
    .expect("request");
    Event::Permissions(PermissionsEvent::Requested(Box::new(request)))
}

fn failed() -> Event {
    Event::Agents(AgentsEvent::Status {
        session: SessionId("s1".into()),
        project: ProjectId("pr1".into()),
        status: AgentStatus::Failed {
            message: "secret failure".into(),
        },
        since_ms: None,
        activity: None,
        access: None,
    })
}

#[tokio::test(start_paused = true)]
async fn a_request_pushes_only_a_kind_and_id_to_a_phone_away() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    s.core.emit(permission_requested());
    let sent = s.recorder.wait_for(1).await;
    // A second kind gets through too, so the first push was the only one.
    s.core.emit(failed());
    let sent_after = s.recorder.wait_for(2).await;
    assert_eq!(sent_after.len(), 2);
    assert!(
        sent_after.iter().all(|p| p.endpoint.ends_with("/away")),
        "not to a connected phone"
    );

    let push = &sent[0];
    assert_eq!(push.host, "fcm.googleapis.com");
    let header = |name: &str| {
        push.headers
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .expect("header")
    };
    assert_eq!(header("TTL"), "3600");
    assert_eq!(header("Urgency"), "high");
    assert_eq!(header("Content-Encoding"), "aes128gcm");
    assert_eq!(header("Content-Type"), "application/octet-stream");
    assert!(header("Authorization").starts_with("vapid t="));
    let body = String::from_utf8_lossy(&push.body);
    assert!(!body.contains("secret"), "the body is encrypted");

    let message = away.read(&push.body);
    let keys: Vec<_> = message
        .as_object()
        .expect("object")
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, ["handled", "id", "kind"], "nothing from the event");
    assert_eq!(message["handled"], json!(["question"]), "the request waits");
    assert_eq!(message["kind"], "approval");
    assert_eq!(b64(message["id"].as_str().expect("id")).len(), 32);
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn a_phone_hears_one_push_per_kind_in_30_seconds() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    s.core.emit(permission_requested());
    s.core.emit(permission_requested());
    s.core.emit(failed());
    let sent = s.recorder.wait_for(2).await;
    tokio::time::advance(Duration::from_secs(31)).await;
    s.core.emit(permission_requested());
    s.recorder.wait_for(3).await;
    assert_eq!(sent.len(), 2);
    assert_eq!(s.recorder.sent().len(), 3);
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn a_gone_subscription_is_dropped() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    s.recorder.status.store(410, Ordering::SeqCst);
    s.core.emit(failed());
    s.recorder.wait_for(1).await;
    let gone = || {
        s.shared
            .lock()
            .devices
            .get("away")
            .is_some_and(|d| d.push.is_none())
    };
    wait::until("the phone gone", gone).await;
    assert!(
        s.shared
            .lock()
            .devices
            .get("here")
            .and_then(|d| d.push.clone())
            .is_some()
    );
    s.stop.cancel();
}

/// Quiet hours around this minute, in UTC.
fn quiet_now() -> Quiet {
    let minute = (crate::now_ms() / 60_000 % (24 * 60)) as u16;
    Quiet {
        from: (minute + 24 * 60 - 1) % (24 * 60),
        to: (minute + 2) % (24 * 60),
        offset: 0,
    }
}

#[tokio::test(start_paused = true)]
async fn quiet_hours_hold_pushes_and_one_comes_after() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    let set_quiet = |quiet| {
        s.shared
            .lock()
            .devices
            .set_quiet("away", quiet)
            .expect("quiet");
    };
    set_quiet(Some(quiet_now()));
    s.core.emit(permission_requested());
    s.core.emit(failed());
    tokio::time::advance(CHECK * 4).await;
    wait::settle().await;
    assert!(s.recorder.sent().is_empty(), "nothing in quiet hours");

    set_quiet(None);
    tokio::time::advance(CHECK * 4).await;
    let sent = s.recorder.wait_for(1).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        away.read(&sent[0].body)["kind"],
        "approval",
        "the first held"
    );
    tokio::time::advance(CHECK * 4 * 3).await;
    wait::settle().await;
    assert_eq!(s.recorder.sent().len(), 1, "one push for the whole night");
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn a_phone_opened_during_quiet_hours_gets_no_push_after() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    s.shared
        .lock()
        .devices
        .set_quiet("away", Some(quiet_now()))
        .expect("quiet");
    s.core.emit(permission_requested());
    wait::settle().await;
    {
        let mut state = s.shared.lock();
        state.devices.seen("away", crate::now_ms() + 1);
        state.devices.set_quiet("away", None).expect("quiet");
    }
    tokio::time::advance(CHECK * 4 * 2).await;
    wait::settle().await;
    assert!(s.recorder.sent().is_empty());
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn what_comes_after_the_phone_was_opened_in_quiet_hours_still_pushes_after() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    s.shared
        .lock()
        .devices
        .set_quiet("away", Some(quiet_now()))
        .expect("quiet");
    s.core.emit(permission_requested());
    wait::settle().await;
    let opened = crate::now_ms();
    s.shared.lock().devices.seen("away", opened);
    // The next event comes after the opening, in wall time.
    wait::until_blocking("the wall clock past the opening", || {
        crate::now_ms() > opened
    });
    s.core.emit(failed());
    wait::settle().await;
    s.shared
        .lock()
        .devices
        .set_quiet("away", None)
        .expect("quiet");
    tokio::time::advance(CHECK * 4).await;
    let sent = s.recorder.wait_for(1).await;
    assert_eq!(
        away.read(&sent[0].body)["kind"],
        "failed",
        "what came after"
    );
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn a_push_after_quiet_hours_owes_none_for_the_night() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    s.shared
        .lock()
        .devices
        .set_quiet("away", Some(quiet_now()))
        .expect("quiet");
    s.core.emit(permission_requested());
    wait::settle().await;
    s.shared
        .lock()
        .devices
        .set_quiet("away", None)
        .expect("quiet");
    s.core.emit(failed());
    s.recorder.wait_for(1).await;
    tokio::time::advance(CHECK * 4 * 2).await;
    wait::settle().await;
    assert_eq!(s.recorder.sent().len(), 1);
    s.stop.cancel();
}

#[test]
fn throttle_allows_30_pushes_an_hour() {
    let mut throttle = Throttle::default();
    let start = Instant::now();
    let at = |s: u64| start + Duration::from_secs(s);
    assert!(throttle.take("d", Kind::Approval, at(0)));
    assert!(!throttle.take("d", Kind::Approval, at(29)));
    assert!(
        throttle.take("d", Kind::Failed, at(29)),
        "kinds count apart"
    );
    assert!(
        throttle.take("e", Kind::Approval, at(29)),
        "phones count apart"
    );
    let mut sent = 2;
    let mut t = 30;
    while throttle.take("d", Kind::Approval, at(t)) {
        sent += 1;
        t += 30;
    }
    assert_eq!(sent, PER_HOUR);
    assert!(t < 3600);
    assert!(
        throttle.take("d", Kind::Approval, at(3600)),
        "the hour moved on"
    );
}

#[test]
fn a_review_request_pushes_its_own_kind() {
    let requested = Event::Review(ReviewEvent::Requested {
        project: ProjectId("p".into()),
        id: ReviewId("r1".into()),
    });
    assert_eq!(kind_of(&requested, &loud), Some(Kind::Review));
    assert_eq!(Kind::Review.as_str(), "review");
}

/// No project in quiet hours.
fn loud(_: &ProjectId) -> bool {
    false
}

#[test]
fn a_question_for_the_person_pushes_and_other_board_entries_do_not() {
    let entry = |body| {
        Event::Board(BoardEvent::Changed {
            project: ProjectId("p".into()),
            task: TaskId("t".into()),
            entry: BoardEntry {
                id: EntryId("b1".into()),
                author: Author::Coordinator,
                body,
                at_ms: None,
            },
            open_for_person: Vec::new(),
        })
    };
    let asked = |to| EntryBody::Question {
        to,
        text: "Keep the flag?".into(),
        choices: Box::default(),
    };
    assert_eq!(
        kind_of(&entry(asked(Recipient::Person)), &loud),
        Some(Kind::Question)
    );
    assert_eq!(Kind::Question.as_str(), "question");
    assert_eq!(kind_of(&entry(asked(Recipient::Coordinator)), &loud), None);
    assert_eq!(
        kind_of(&entry(EntryBody::Note { text: "x".into() }), &loud),
        None
    );
    // In the project's quiet hours only a question that must be answered
    // pushes.
    let quiet = |_: &ProjectId| true;
    assert_eq!(kind_of(&entry(asked(Recipient::Person)), &quiet), None);
    let must = EntryBody::Question {
        to: Recipient::Person,
        text: "Delete the branch?".into(),
        choices: Box::new(ovra_core::protocol::board::Choices {
            must_answer: true,
            ..Default::default()
        }),
    };
    assert_eq!(kind_of(&entry(must), &quiet), Some(Kind::Question));
}

#[test]
fn review_changes_do_not_push() {
    // Changed comes for every file change, Keep and Discard: not a signal
    // that work waits for the person.
    let changed = Event::Review(ReviewEvent::Changed {
        project: ProjectId("p".into()),
        id: ReviewId("r1".into()),
    });
    assert_eq!(kind_of(&changed, &loud), None);
    let working = Event::Agents(AgentsEvent::Status {
        session: SessionId("s".into()),
        project: ProjectId("p".into()),
        status: AgentStatus::Working,
        since_ms: None,
        activity: None,
        access: None,
    });
    assert_eq!(kind_of(&working, &loud), None);
}

#[test]
fn only_push_services_are_subscribed() {
    let phone = Phone::new();
    let ok = |endpoint: &str| phone.subscription(endpoint).check().is_ok();
    assert!(ok("https://fcm.googleapis.com/fcm/send/abc"));
    assert!(ok("https://web.push.apple.com/QGuQ"));
    assert!(ok("https://updates.push.services.mozilla.com/wpush/v2/x"));
    assert!(ok("https://wns2-db5p.notify.windows.com/w/?token=x"));
    for bad in [
        "http://fcm.googleapis.com/fcm/send/abc",
        "https://user@fcm.googleapis.com/x",
        "https://fcm.googleapis.com:443/x",
        "https://fcm.googleapis.com:8443/x",
        "https://fcm.googleapis.com.evil.example/x",
        "https://push.apple.com/x",
        "https://evilpush.apple.com/x",
        "https://192.168.1.1/x",
        "https://localhost/x",
        "fcm.googleapis.com/x",
        "",
    ] {
        assert!(!ok(bad), "{bad}");
    }
    let long = format!("https://fcm.googleapis.com/{}", "a".repeat(MAX_ENDPOINT));
    assert!(!ok(&long));

    let mut sub = phone.subscription("https://fcm.googleapis.com/x");
    sub.keys.auth = URL_SAFE_NO_PAD.encode([0u8; 15]);
    assert!(sub.check().is_err());
    let mut sub = phone.subscription("https://fcm.googleapis.com/x");
    sub.keys.p256dh = URL_SAFE_NO_PAD.encode([4u8; 33]);
    assert!(sub.check().is_err());
    sub.keys.p256dh = "not base64!".into();
    assert!(sub.check().is_err());
}

#[test]
fn every_kind_of_push_is_the_same_size() {
    let dir = tempfile::tempdir().expect("dir");
    let vapid = Vapid::load_or_create(dir.path()).expect("vapid");
    let phone = Phone::new();
    let sub = phone.subscription("https://fcm.googleapis.com/fcm/send/x");
    let all = [Kind::Approval, Kind::Review, Kind::Failed, Kind::Question];
    let sizes: Vec<_> = all
        .into_iter()
        .flat_map(|kind| {
            [&[][..], &[Kind::Approval, Kind::Question][..]].map(|handled| {
                message(&vapid, &sub, kind, handled)
                    .expect("push")
                    .body
                    .len()
            })
        })
        .collect();
    assert!(sizes.iter().all(|n| *n == sizes[0]), "{sizes:?}");
    let push = message(&vapid, &sub, Kind::Failed, &[]).expect("push");
    assert_eq!(
        phone.read(&push.body)["kind"],
        "failed",
        "the padding is dropped"
    );
}

#[test]
fn a_card_answered_on_the_computer_only_never_pushes() {
    assert_eq!(
        kind_of(&permission_requested(), &loud),
        Some(Kind::Approval)
    );
    let draft = serde_json::from_value(json!({
        "id": "p2", "session": "s1", "project": "pr1", "tool": "mcp__ovra__ext_try",
        "input": {}, "title": "Hello (draft) wants to",
    }))
    .expect("request");
    let draft = Event::Permissions(PermissionsEvent::Requested(Box::new(draft)));
    assert_eq!(kind_of(&draft, &loud), None);
}

fn resolved(id: &str) -> Event {
    serde_json::from_value(
        json!({"type": "permissions.resolved", "data": {"id": id, "decision": "allow"}}),
    )
    .expect("resolved")
}

/// The person used the computer a moment ago.
const HERE: Option<Duration> = Some(Duration::from_secs(5));

/// The person leaves the computer; the next presence read sees it.
async fn leave(s: &Setup) {
    s.presence.set(Some(AWAY_AFTER));
    tokio::time::advance(CHECK * 2).await;
    wait::settle().await;
}

fn question(task: &str, id: &str, open: &[&str]) -> Event {
    Event::Board(BoardEvent::Changed {
        project: ProjectId("pr1".into()),
        task: TaskId(task.into()),
        entry: BoardEntry {
            id: EntryId(id.into()),
            author: Author::Coordinator,
            body: EntryBody::Question {
                to: Recipient::Person,
                text: "Keep the flag?".into(),
                choices: Box::default(),
            },
            at_ms: None,
        },
        open_for_person: open.iter().map(|e| EntryId((*e).into())).collect(),
    })
}

/// The person's answer on the board: nothing waits on `task` any more.
fn answered(task: &str) -> Event {
    Event::Board(BoardEvent::Changed {
        project: ProjectId("pr1".into()),
        task: TaskId(task.into()),
        entry: BoardEntry {
            id: EntryId("a1".into()),
            author: Author::Coordinator,
            body: EntryBody::Answer {
                question: EntryId("q1".into()),
                text: "Yes".into(),
                taken: None,
            },
            at_ms: None,
        },
        open_for_person: Vec::new(),
    })
}

#[tokio::test(start_paused = true)]
async fn nothing_pushes_while_the_person_is_at_the_computer() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup_idle(&away, &here, HERE);
    wait::settle().await;
    s.core.emit(permission_requested());
    s.core.emit(question("t1", "q1", &["q1"]));
    s.core.emit(failed());
    tokio::time::advance(CHECK * 4).await;
    wait::settle().await;
    assert!(s.recorder.sent().is_empty());
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn what_still_waits_when_the_person_leaves_pushes_once() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup_idle(&away, &here, HERE);
    wait::settle().await;
    s.core.emit(question("t1", "q1", &["q1"]));
    s.core.emit(permission_requested());
    // Seen on the computer: a failure is not pushed later.
    s.core.emit(failed());
    wait::settle().await;
    leave(&s).await;
    let sent = s.recorder.wait_for(1).await;
    assert_eq!(
        away.read(&sent[0].body)["kind"],
        "question",
        "the first owed"
    );
    tokio::time::advance(CHECK * 8).await;
    wait::settle().await;
    assert_eq!(s.recorder.sent().len(), 1);
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn what_was_answered_on_the_computer_never_pushes() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup_idle(&away, &here, HERE);
    wait::settle().await;
    s.core.emit(permission_requested());
    s.core.emit(question("t1", "q1", &["q1"]));
    s.core.emit(resolved("p1"));
    s.core.emit(answered("t1"));
    wait::settle().await;
    leave(&s).await;
    tokio::time::advance(CHECK * 4).await;
    wait::settle().await;
    assert!(s.recorder.sent().is_empty());
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn a_phone_opened_while_the_person_was_here_is_owed_nothing() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup_idle(&away, &here, HERE);
    wait::settle().await;
    s.core.emit(permission_requested());
    wait::settle().await;
    s.shared.lock().devices.seen("away", crate::now_ms() + 1);
    leave(&s).await;
    tokio::time::advance(CHECK * 4).await;
    wait::settle().await;
    assert!(s.recorder.sent().is_empty());
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn quiet_hours_ending_while_the_person_is_here_owe_only_what_still_waits() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup_idle(&away, &here, HERE);
    let set_quiet = |quiet| {
        s.shared
            .lock()
            .devices
            .set_quiet("away", quiet)
            .expect("quiet");
    };
    set_quiet(Some(quiet_now()));
    wait::settle().await;
    s.core.emit(permission_requested());
    s.core.emit(failed());
    s.core.emit(question("t1", "q1", &["q1"]));
    s.core.emit(answered("t1"));
    wait::settle().await;
    set_quiet(None);
    tokio::time::advance(CHECK * 4).await;
    wait::settle().await;
    assert!(s.recorder.sent().is_empty(), "the person is here");
    s.core.emit(resolved("p1"));
    leave(&s).await;
    tokio::time::advance(CHECK * 4).await;
    wait::settle().await;
    // The answered request and question are dropped, and the night's
    // failure was seen on the computer.
    assert!(s.recorder.sent().is_empty());
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn a_push_names_the_kinds_handled_since_so_the_phone_takes_them_back() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    wait::settle().await;
    s.core.emit(permission_requested());
    s.core.emit(question("t1", "q1", &["q1"]));
    s.recorder.wait_for(2).await;
    s.core.emit(resolved("p1"));
    s.core.emit(answered("t1"));
    s.core.emit(failed());
    let sent = s.recorder.wait_for(3).await;
    let last = away.read(&sent[2].body);
    assert_eq!(last["kind"], "failed");
    assert_eq!(last["handled"], json!(["approval", "question"]));
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn a_card_only_the_computer_answers_never_keeps_approvals_from_being_handled() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    wait::settle().await;
    let draft = serde_json::from_value(json!({
        "id": "p2", "session": "s1", "project": "pr1", "tool": "mcp__ovra__ext_try",
        "input": {}, "title": "Hello (draft) wants to",
    }))
    .expect("request");
    s.core
        .emit(Event::Permissions(PermissionsEvent::Requested(Box::new(
            draft,
        ))));
    s.core.emit(failed());
    let sent = s.recorder.wait_for(1).await;
    assert_eq!(
        away.read(&sent[0].body)["handled"],
        json!(["approval", "question"])
    );
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn after_missed_events_what_waits_is_read_again_from_the_core() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    wait::settle().await;
    s.core.emit(permission_requested());
    s.recorder.wait_for(1).await;
    // Its answer was among the events missed; the core has nothing pending.
    s.core.emit(Event::Info(InfoEvent::Resync { skipped: 1 }));
    s.core.emit(failed());
    let sent = s.recorder.wait_for(2).await;
    assert_eq!(
        away.read(&sent[1].body)["handled"],
        json!(["approval", "question"])
    );
    s.stop.cancel();
}

#[tokio::test(start_paused = true)]
async fn an_owed_kind_the_throttle_holds_gives_way_to_the_next() {
    let (away, here) = (Phone::new(), Phone::new());
    let s = setup(&away, &here);
    let mut waiting = Waiting::default();
    waiting.note(&permission_requested());
    waiting.note(&question("t1", "q1", &["q1"]));
    let device = s
        .shared
        .lock()
        .devices
        .get("away")
        .cloned()
        .expect("device");
    let mut owed = HashMap::new();
    owe(
        &mut owed,
        &device,
        Kind::Approval,
        &Item::Approval(PermissionId("p1".into())),
        1,
    );
    owe(
        &mut owed,
        &device,
        Kind::Question,
        &Item::Question(TaskId("t1".into()), EntryId("q1".into())),
        2,
    );
    let mut throttle = Throttle::default();
    // An approval went out a moment ago.
    assert!(throttle.take("away", Kind::Approval, Instant::now()));
    let due = pay_owed(&s.shared, &mut owed, &waiting, true, &mut throttle);
    let kinds: Vec<Kind> = due.iter().map(|(_, _, kind)| *kind).collect();
    assert_eq!(kinds, [Kind::Question]);
    assert!(owed.is_empty(), "one push pays it all");
    s.stop.cancel();
}
