//! Web Push without content (spec section 6): while the listener runs, a
//! paired phone that asked for notifications and is not connected hears
//! that something needs it, only while the person is away from the
//! computer. The message, encrypted per RFC 8291, holds only a kind, a
//! random id and the kinds already handled (whose notifications the phone
//! takes back); the phone opens the app to see what it is.

mod crypto;
mod http;
mod quiet;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use axum::http::Uri;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use ovra_core::Core;
use ovra_core::protocol::agents::{AgentStatus, AgentsEvent};
use ovra_core::protocol::board::{BoardEvent, EntryBody, EntryId, Recipient};
use ovra_core::protocol::info::InfoEvent;
use ovra_core::protocol::orchestration::TaskId;
use ovra_core::protocol::permissions::{PermissionId, PermissionsEvent};
use ovra_core::protocol::permissions::{PermissionsRequest, PermissionsResponse};
use ovra_core::protocol::projects::ProjectId;
use ovra_core::protocol::review::ReviewEvent;
use ovra_core::protocol::{Event, Request, Response};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub(crate) use crypto::Vapid;
pub(crate) use http::HttpPush;
pub(crate) use quiet::Quiet;

use crate::Shared;
use ovra_core::services::Presence;

/// One push per device and kind in this long.
const PER_KIND: Duration = Duration::from_secs(30);
const PER_HOUR: usize = 30;
const HOUR: Duration = Duration::from_secs(60 * 60);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const TTL_SECONDS: u64 = 60 * 60;
const TOKEN_LIFE_SECONDS: u64 = 12 * 60 * 60;
const MAX_ENDPOINT: usize = 1024;
/// No key press or pointer move for this long, or a locked screen: the
/// person is away from the computer, and phones hear what needs them.
const AWAY_AFTER: Duration = Duration::from_secs(2 * 60);
/// How often the person's presence is read, and pushes owed are looked at.
const CHECK: Duration = Duration::from_secs(15);
/// Push services a subscription may name. The daemon runs outside the
/// sandbox, so an endpoint elsewhere would let a phone make it call any
/// address.
const PUSH_HOST: &str = "fcm.googleapis.com";
const PUSH_DOMAINS: [&str; 3] = [
    ".push.apple.com",
    ".push.services.mozilla.com",
    ".notify.windows.com",
];

/// A browser's `PushSubscription`, as its `toJSON()` gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Subscription {
    pub(crate) endpoint: String,
    pub(crate) keys: Keys,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Keys {
    pub(crate) p256dh: String,
    pub(crate) auth: String,
}

fn decode(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

impl Subscription {
    /// Checks what a phone sent; the error says what is wrong.
    pub(crate) fn check(&self) -> Result<(), &'static str> {
        self.host()?;
        if !decode(&self.keys.p256dh).is_some_and(|k| k.len() == 65 && k[0] == 4) {
            return Err("keys.p256dh must be an uncompressed P-256 point, base64url");
        }
        if !decode(&self.keys.auth).is_some_and(|a| a.len() == 16) {
            return Err("keys.auth must be 16 bytes, base64url");
        }
        Ok(())
    }

    /// The endpoint's host, if it is an `https://` URL of a known push
    /// service with nothing but a host for its authority.
    fn host(&self) -> Result<String, &'static str> {
        const BAD: &str = "the endpoint is not a known push service";
        if self.endpoint.len() > MAX_ENDPOINT {
            return Err("the endpoint is too long");
        }
        let uri: Uri = self.endpoint.parse().map_err(|_| BAD)?;
        let (Some(authority), Some(host)) = (uri.authority(), uri.host()) else {
            return Err(BAD);
        };
        // No user info and no port, not even 443.
        if uri.scheme_str() != Some("https") || authority.as_str() != host {
            return Err(BAD);
        }
        let host = host.to_ascii_lowercase();
        let known = host == PUSH_HOST || PUSH_DOMAINS.iter().any(|d| host.ends_with(d));
        known.then_some(host).ok_or(BAD)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Approval,
    Review,
    Failed,
    Question,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Review => "review",
            Self::Failed => "failed",
            Self::Question => "question",
        }
    }
}

/// What a push is about. Requests and questions end in a way the listener
/// hears (answered here, on the phone or by the lead); reviews and
/// failures do not.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Approval(PermissionId),
    Question(TaskId, EntryId),
    Other,
}

/// The requests and questions that wait for the person now, from the
/// core's own events: what a held push is still owed for, and which kinds'
/// notifications the phone may take back.
#[derive(Debug, Default)]
struct Waiting {
    approvals: HashSet<PermissionId>,
    /// Each task's questions for the person, as `board.changed` lists them.
    questions: HashMap<TaskId, Vec<EntryId>>,
}

impl Waiting {
    /// What waits now, from the core itself: at the start, and again after
    /// events were missed (`info.resync`).
    async fn from_core(core: &Core) -> Self {
        let pending = core
            .handle(Request::Permissions(PermissionsRequest::Pending))
            .await;
        let approvals = match pending {
            Ok(Response::Permissions(PermissionsResponse::Pending(list))) => list
                .into_iter()
                .filter(|r| !ovra_core::desktop_only(r))
                .map(|r| r.id)
                .collect(),
            _ => HashSet::new(),
        };
        Self {
            approvals,
            questions: core.questions_for_person().into_iter().collect(),
        }
    }

    fn note(&mut self, event: &Event) {
        match event {
            // A card the phone cannot answer has no notification there.
            Event::Permissions(PermissionsEvent::Requested(r)) if ovra_core::desktop_only(r) => {}
            Event::Permissions(PermissionsEvent::Requested(r)) => {
                self.approvals.insert(r.id.clone());
            }
            Event::Permissions(PermissionsEvent::Resolved { id, .. }) => {
                self.approvals.remove(id);
            }
            Event::Board(BoardEvent::Changed {
                task,
                open_for_person,
                ..
            }) => {
                if open_for_person.is_empty() {
                    self.questions.remove(task);
                } else {
                    self.questions.insert(task.clone(), open_for_person.clone());
                }
            }
            _ => {}
        }
    }

    fn waits(&self, item: &Item) -> bool {
        match item {
            Item::Approval(id) => self.approvals.contains(id),
            Item::Question(task, entry) => {
                self.questions.get(task).is_some_and(|q| q.contains(entry))
            }
            Item::Other => true,
        }
    }

    /// The kinds with nothing left waiting: their notifications can go.
    fn handled(&self) -> Vec<Kind> {
        let mut kinds = Vec::new();
        if self.approvals.is_empty() {
            kinds.push(Kind::Approval);
        }
        if self.questions.is_empty() {
            kinds.push(Kind::Question);
        }
        kinds
    }
}

/// What an event tells a phone, if anything: a permission request, an
/// agent asking for review of its work, an agent session that failed, or a
/// question for the person on a task's board. The per-kind throttle makes a
/// burst of questions one push.
/// `review.changed` does not push: it comes for every file change, Keep and
/// Discard too. In a project's quiet hours (`quiet`), only a question
/// marked `must_answer` pushes.
fn pushable(event: &Event, quiet: &dyn Fn(&ProjectId) -> bool) -> Option<(Kind, Item)> {
    match event {
        // A card the phone cannot answer is not pushed to it.
        Event::Permissions(PermissionsEvent::Requested(r)) if ovra_core::desktop_only(r) => None,
        Event::Permissions(PermissionsEvent::Requested(r)) => {
            Some((Kind::Approval, Item::Approval(r.id.clone())))
        }
        Event::Review(ReviewEvent::Requested { .. }) => Some((Kind::Review, Item::Other)),
        Event::Agents(AgentsEvent::Status {
            status: AgentStatus::Failed { .. },
            ..
        }) => Some((Kind::Failed, Item::Other)),
        Event::Board(BoardEvent::Changed {
            entry,
            project,
            task,
            ..
        }) => match &entry.body {
            EntryBody::Question {
                to: Recipient::Person,
                choices,
                ..
            } if choices.must_answer || !quiet(project) => Some((
                Kind::Question,
                Item::Question(task.clone(), entry.id.clone()),
            )),
            _ => None,
        },
        _ => None,
    }
}

/// How often one phone hears from us.
#[derive(Debug, Default)]
struct Throttle {
    last: HashMap<(String, Kind), Instant>,
    sent: HashMap<String, VecDeque<Instant>>,
}

impl Throttle {
    /// Counts one push; `false` when `device` had this kind in the last
    /// [`PER_KIND`] or [`PER_HOUR`] pushes in the last hour.
    fn take(&mut self, device: &str, kind: Kind, now: Instant) -> bool {
        let key = (device.to_owned(), kind);
        if self.last.get(&key).is_some_and(|t| now - *t < PER_KIND) {
            return false;
        }
        let sent = self.sent.entry(device.to_owned()).or_default();
        while sent.front().is_some_and(|t| now - *t >= HOUR) {
            sent.pop_front();
        }
        if sent.len() >= PER_HOUR {
            return false;
        }
        sent.push_back(now);
        self.last.insert(key, now);
        true
    }
}

/// One request to a push service.
#[derive(Debug, Clone)]
pub(crate) struct Push {
    pub(crate) endpoint: String,
    pub(crate) host: String,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Vec<u8>,
}

/// Delivers a push and answers the push service's HTTP status.
pub(crate) trait PushSend: Send + Sync {
    fn send(&self, push: Push) -> BoxFuture<'static, Result<u16, String>>;
}

fn message(
    vapid: &Vapid,
    sub: &Subscription,
    kind: Kind,
    handled: &[Kind],
) -> Result<Push, String> {
    let host = sub.host().map_err(str::to_owned)?;
    let handled: Vec<&str> = handled.iter().map(|k| k.as_str()).collect();
    let payload = serde_json::json!({
        "kind": kind.as_str(),
        "id": crate::auth::random_token(),
        "handled": handled,
    });
    let (Some(ua_public), Some(auth)) = (decode(&sub.keys.p256dh), decode(&sub.keys.auth)) else {
        return Err("bad subscription keys".into());
    };
    let body = crypto::encrypt(&ua_public, &auth, payload.to_string().as_bytes())
        .map_err(|_| "encrypting failed")?;
    let exp = crate::now_ms() / 1000 + TOKEN_LIFE_SECONDS;
    let authorization = vapid
        .authorization(&format!("https://{host}"), exp)
        .map_err(|_| "signing failed")?;
    Ok(Push {
        endpoint: sub.endpoint.clone(),
        host,
        headers: vec![
            ("TTL", TTL_SECONDS.to_string()),
            ("Urgency", "high".into()),
            ("Content-Encoding", "aes128gcm".into()),
            ("Content-Type", "application/octet-stream".into()),
            ("Authorization", authorization),
        ],
        body,
    })
}

/// What one phone is owed a push for: what came while it was in its quiet
/// hours, or while the person was at the computer, oldest first, and when
/// the newest came. One push pays it all, for the first that still waits.
#[derive(Debug, Default)]
struct Owed {
    items: Vec<(Kind, Item)>,
    at_ms: u64,
}

/// Whether the person is away from the computer, read on a blocking
/// thread: idle for [`AWAY_AFTER`], the screen locked, or a system that
/// cannot tell (then every push goes, as before this rule).
async fn read_away(presence: &Arc<dyn Presence>) -> bool {
    let presence = presence.clone();
    tokio::task::spawn_blocking(move || away_now(&*presence))
        .await
        .unwrap_or(true)
}

fn away_now(presence: &dyn Presence) -> bool {
    presence.idle_for().is_none_or(|idle| idle >= AWAY_AFTER)
}

/// Reads [`read_away`] into `away` every [`CHECK`] until `stop` or the push
/// loop ends. The loop reads the last value and never waits on the system.
async fn watch_presence(
    presence: Arc<dyn Presence>,
    away: tokio::sync::watch::Sender<bool>,
    stop: CancellationToken,
) {
    let mut tick = tokio::time::interval_at(Instant::now() + CHECK, CHECK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            () = away.closed() => return,
            _ = tick.tick() => {}
        }
        away.send_replace(read_away(&presence).await);
    }
}

/// One push to send: the device, its subscription and the kind.
type Due = (String, Subscription, Kind);

/// Pushes to phones until `stop`. Nothing goes while the person is at the
/// computer: a request or question that comes then is owed, and pushed
/// once they are away if it still waits; a review or failure they saw
/// there is not pushed later. A phone in its quiet hours is owed
/// everything; once they end (and the person is away), one push tells it
/// something came. A phone opened meanwhile is owed nothing. Each push
/// names the kinds with nothing left waiting.
pub(crate) async fn run(
    shared: Arc<Shared>,
    core: Core,
    mut events: broadcast::Receiver<Event>,
    vapid: Arc<Vapid>,
    stop: CancellationToken,
) {
    // Read once in place, so the first events already know.
    let (away_tx, mut away) = tokio::sync::watch::channel(away_now(&*shared.presence));
    tokio::spawn(watch_presence(
        shared.presence.clone(),
        away_tx,
        stop.clone(),
    ));
    let mut throttle = Throttle::default();
    let mut owed: HashMap<String, Owed> = HashMap::new();
    let mut waiting = Waiting::from_core(&core).await;
    let mut check = tokio::time::interval(CHECK);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let send = |due: Vec<Due>, waiting: &Waiting| {
        let handled = waiting.handled();
        for (device, sub, kind) in due {
            tokio::spawn(deliver(
                shared.clone(),
                vapid.clone(),
                device,
                sub,
                kind,
                handled.clone(),
            ));
        }
    };
    loop {
        let event = tokio::select! {
            () = stop.cancelled() => return,
            // The person just left (or came back): pay at once.
            Ok(()) = away.changed(), if !owed.is_empty() => {
                let now_away = *away.borrow_and_update();
                send(pay_owed(&shared, &mut owed, &waiting, now_away, &mut throttle), &waiting);
                continue;
            }
            _ = check.tick(), if !owed.is_empty() => {
                let due = pay_owed(&shared, &mut owed, &waiting, *away.borrow(), &mut throttle);
                send(due, &waiting);
                continue;
            }
            event = Core::next_event(&mut events) => match event {
                Some(event) => event,
                None => return,
            },
        };
        if matches!(event, Event::Info(InfoEvent::Resync { .. })) {
            waiting = Waiting::from_core(&core).await;
            continue;
        }
        waiting.note(&event);
        let Some((kind, item)) = pushable(&event, &|p| core.quiet_hours(p)) else {
            continue;
        };
        let now_away = *away.borrow();
        let (now, now_ms) = (Instant::now(), crate::now_ms());
        let due: Vec<Due> = {
            let state = shared.lock();
            let mut due = Vec::new();
            for d in state.devices.list() {
                let Some(sub) = d.push.clone() else { continue };
                if state.connected.contains(&d.id) {
                    continue;
                }
                let quiet = d.quiet.is_some_and(|q| q.covers(now_ms));
                if quiet || (!now_away && item != Item::Other) {
                    owe(&mut owed, d, kind, &item, now_ms);
                } else if now_away && throttle.take(&d.id, kind, now) {
                    // A push now says something waits: nothing more is owed.
                    owed.remove(&d.id);
                    due.push((d.id.clone(), sub, kind));
                }
            }
            due
        };
        send(due, &waiting);
    }
}

/// Owes `device` a push for `item`. A phone opened since the last one it
/// was owed has seen those; the debt starts again from this one.
fn owe(
    owed: &mut HashMap<String, Owed>,
    device: &crate::devices::Stored,
    kind: Kind,
    item: &Item,
    at_ms: u64,
) {
    let debt = owed.entry(device.id.clone()).or_default();
    if device.seen_at_ms.is_some_and(|s| s >= debt.at_ms) {
        debt.items.clear();
    }
    debt.items.push((kind, item.clone()));
    debt.at_ms = at_ms;
}

/// The pushes owed now: to each phone out of its quiet hours, not open
/// and not opened since, while the person is away, one push for the first
/// owed thing that still waits and that the throttle lets through.
/// Answered things are dropped from what is owed meanwhile.
fn pay_owed(
    shared: &Shared,
    owed: &mut HashMap<String, Owed>,
    waiting: &Waiting,
    away: bool,
    throttle: &mut Throttle,
) -> Vec<Due> {
    let (now, now_ms) = (Instant::now(), crate::now_ms());
    let state = shared.lock();
    let mut due = Vec::new();
    owed.retain(|id, debt| {
        debt.items.retain(|(_, item)| waiting.waits(item));
        let Some(d) = state.devices.get(id) else {
            return false;
        };
        let opened = state.connected.contains(id) || d.seen_at_ms.is_some_and(|s| s >= debt.at_ms);
        if debt.items.is_empty() || opened || d.push.is_none() {
            return false;
        }
        if d.quiet.is_some_and(|q| q.covers(now_ms)) {
            return true;
        }
        if !away {
            // The person is at the computer and sees reviews and failures
            // there: only what still waits stays owed.
            debt.items.retain(|(_, item)| *item != Item::Other);
            return !debt.items.is_empty();
        }
        let kinds: Vec<Kind> = debt.items.iter().map(|(k, _)| *k).collect();
        match (
            kinds.into_iter().find(|k| throttle.take(id, *k, now)),
            d.push.clone(),
        ) {
            (Some(kind), Some(sub)) => {
                due.push((id.clone(), sub, kind));
                false
            }
            // Throttled: tried again at the next check.
            _ => true,
        }
    });
    due
}

async fn deliver(
    shared: Arc<Shared>,
    vapid: Arc<Vapid>,
    device: String,
    sub: Subscription,
    kind: Kind,
    handled: Vec<Kind>,
) {
    let push = match message(&vapid, &sub, kind, &handled) {
        Ok(push) => push,
        Err(e) => {
            tracing::warn!(device, error = %e, "push not sent");
            return;
        }
    };
    // The endpoint is a capability URL: only its host goes to the log.
    let host = push.host.clone();
    match tokio::time::timeout(SEND_TIMEOUT, shared.push.send(push)).await {
        Ok(Ok(404 | 410)) => {
            let mut state = shared.lock();
            let same = state
                .devices
                .get(&device)
                .and_then(|d| d.push.as_ref())
                .is_some_and(|p| p.endpoint == sub.endpoint);
            if same {
                let _ = state.devices.set_push(&device, None);
            }
            tracing::info!(device, host, "push subscription gone");
        }
        Ok(Ok(status)) if (200..300).contains(&status) => {
            tracing::debug!(device, host, kind = kind.as_str(), "pushed");
        }
        Ok(Ok(status)) => tracing::warn!(device, host, status, "push refused"),
        Ok(Err(e)) => tracing::warn!(device, host, error = %e, "push failed"),
        Err(_) => tracing::warn!(device, host, "push timed out"),
    }
}

#[cfg(test)]
pub(crate) mod tests;
