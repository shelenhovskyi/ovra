//! What a paired phone may do (ADR 0014, `docs/specs/companion.md`): an
//! explicit list of requests and events. Matches name every variant of the
//! domains a phone may use, so a new method there fails to compile until
//! someone decides; other domains are refused as a whole.

use crate::Core;
use crate::policy::keys::KEY_TOOL;
use crate::protocol::agents::{AgentKind, AgentsEvent, AgentsRequest, Agreed, SessionId};
use crate::protocol::board::{BoardEvent, BoardRequest, SettingsChange};
use crate::protocol::browser::BrowserRequest;
use crate::protocol::coordinator::{CoordinatorEvent, CoordinatorRequest};
use crate::protocol::info::{InfoEvent, InfoRequest};
use crate::protocol::orchestration::{OrchestrationEvent, OrchestrationRequest};
use crate::protocol::permissions::{PermissionRequest, PermissionsEvent, PermissionsRequest};
use crate::protocol::policy::AccessLevel;
use crate::protocol::power::{PowerEvent, PowerRequest};
use crate::protocol::projects::{ProjectsEvent, ProjectsRequest};
use crate::protocol::review::{ReviewEvent, ReviewRequest};
use crate::protocol::{ErrorCode, Event, ProtocolError, Request};

/// Whether a phone may send `request`.
pub(crate) fn allows(request: &Request) -> bool {
    match request {
        Request::Info(InfoRequest::Get)
        | Request::Power(PowerRequest::Get | PowerRequest::SetMode { .. }) => true,
        // The computer's backups are the computer's own.
        Request::Info(
            InfoRequest::Backups
            | InfoRequest::ShowBackups
            | InfoRequest::Export { .. }
            | InfoRequest::ShowExports
            | InfoRequest::ReceiveImport { .. }
            | InfoRequest::Import { .. }
            // The computer's crash reports too.
            | InfoRequest::Crash
            | InfoRequest::DismissCrash
            | InfoRequest::WindowError { .. },
        ) => false,
        Request::Projects(r) => match r {
            // The phone shows what the window shows; only the window says what that is.
            ProjectsRequest::List | ProjectsRequest::Shown | ProjectsRequest::Groups => true,
            ProjectsRequest::SetShown { .. }
            | ProjectsRequest::Add { .. }
            | ProjectsRequest::Create { .. }
            // Cloning writes a new folder on the computer.
            | ProjectsRequest::Clone { .. }
            | ProjectsRequest::CloneCancel { .. }
            | ProjectsRequest::Remove { .. }
            | ProjectsRequest::Open { .. }
            | ProjectsRequest::Trust { .. }
            // How the list is arranged belongs to the computer's window.
            | ProjectsRequest::Group { .. }
            | ProjectsRequest::RenameGroup { .. }
            | ProjectsRequest::Ungroup { .. }
            | ProjectsRequest::SetReadOnly { .. }
            | ProjectsRequest::Move { .. }
            | ProjectsRequest::Rename { .. }
            | ProjectsRequest::Relocate { .. }
            | ProjectsRequest::GetState { .. }
            | ProjectsRequest::SetState { .. }
            // The computer's folders stay on the computer.
            | ProjectsRequest::Folders { .. } => false,
        },
        Request::Agents(r) => match r {
            // A phone sends plain text; context items (selections, terminal
            // text, confirmed secrets) are attached only on the computer.
            AgentsRequest::Send { context, .. } | AgentsRequest::Queue { context, .. } => {
                context.is_empty()
            }
            AgentsRequest::List { .. }
            // What an agent asked the person for on its task's board, and
            // only that ([`checked`]): a settings request's change or an
            // agreement's item (ADR 0014, amendment 2026-12-07).
            | AgentsRequest::SetAccess { .. }
            | AgentsRequest::Grant { .. }
            | AgentsRequest::Agree { .. }
            | AgentsRequest::SetLevel { .. }
            | AgentsRequest::SetLimit { .. }
            // Taking a folder back only narrows a task.
            | AgentsRequest::Revoke { .. }
            // Approving a plan lets the agent change files in its own
            // copy, which Keep still decides on (ADR 0032, item 20).
            | AgentsRequest::ApprovePlan { .. }
            | AgentsRequest::Unqueue { .. }
            | AgentsRequest::CancelPlanWait { .. }
            | AgentsRequest::Interrupt { .. }
            // A reaction says no more than a reply would.
            | AgentsRequest::React { .. }
            // An edit of the person's own message is a note, as a reply.
            | AgentsRequest::EditSent { .. }
            | AgentsRequest::Stop { .. }
            | AgentsRequest::Transcript { .. }
            | AgentsRequest::Capacity { .. }
            // Whether it may change access, to show it the way.
            | AgentsRequest::AccessSwitches
            | AgentsRequest::Limit => true,
            AgentsRequest::Providers
            | AgentsRequest::Setup { .. }
            | AgentsRequest::SetPath { .. }
            | AgentsRequest::Accounts { .. }
            | AgentsRequest::SaveAccount { .. }
            | AgentsRequest::SignIn { .. }
            | AgentsRequest::RemoveAccount { .. }
            | AgentsRequest::SetDefaultAccount { .. }
            | AgentsRequest::SetProjectAccount { .. }
            | AgentsRequest::ProjectConfig { .. }
            // Past tasks of every project stay on the computer.
            | AgentsRequest::History { .. }
            | AgentsRequest::Start { .. }
            // The phone shows tasks and answers them; names are made on
            // the computer.
            | AgentsRequest::Rename { .. }
            | AgentsRequest::SetKind { .. }
            // Side questions have no place in the phone's task view yet.
            | AgentsRequest::Aside { .. }
            // Usage displays are a Settings choice of the computer's.
            | AgentsRequest::Context { .. }
            | AgentsRequest::PlanUsage { .. }
            // Background work is followed and stopped on the computer.
            | AgentsRequest::BackgroundOutput { .. }
            | AgentsRequest::StopBackground { .. }
            // Edits go into the computer's editor.
            | AgentsRequest::Edit { .. }
            // The phone never hears text as it is written.
            | AgentsRequest::WatchText { .. }
            | AgentsRequest::Resume { .. }
            | AgentsRequest::ResumeInterrupted { .. }
            | AgentsRequest::GoOn { .. }
            // The computer's own conversations and terminals stay there.
            | AgentsRequest::FromTerminal { .. }
            | AgentsRequest::TakeFromTerminal { .. }
            | AgentsRequest::ContinueInTerminal { .. }
            | AgentsRequest::ResearchLimit
            | AgentsRequest::SetResearchLimit { .. }
            // The terminal start changes who asks: only on the computer.
            | AgentsRequest::Terminal
            | AgentsRequest::SetTerminal { .. }
            | AgentsRequest::PersonEnv
            | AgentsRequest::SetPersonEnv(_)
            // Access switches are set at the computer only; even "Change
            // access from the phone" is turned on there.
            | AgentsRequest::SetAccessSwitches(_)
            // Typing into an agent's terminal answers what it asks there,
            // with every key: only on the computer.
            | AgentsRequest::Screen { .. }
            | AgentsRequest::ScreenInput { .. }
            | AgentsRequest::ScreenResize { .. }
            | AgentsRequest::Checkpoints { .. }
            | AgentsRequest::GoBack { .. }
            | AgentsRequest::UndoGoBack { .. } => false,
        },
        Request::Permissions(r) => match r {
            PermissionsRequest::Pending => true,
            // "Always allow" adds the request's own narrow rule, but never
            // for a key ([`checked`]); turning the project's saved answers
            // on changes what every rule means: only on the computer.
            PermissionsRequest::Answer { saved_answers, .. } => !saved_answers,
        },
        Request::Orchestration(r) => match r {
            OrchestrationRequest::List { .. } => true,
            OrchestrationRequest::Start { .. }
            | OrchestrationRequest::Stop { .. }
            | OrchestrationRequest::RetrySetup { .. }
            | OrchestrationRequest::Leftovers { .. }
            | OrchestrationRequest::Copies { .. }
            | OrchestrationRequest::CleanUp { .. }
            | OrchestrationRequest::RemoveLeftover { .. }
            | OrchestrationRequest::Ready { .. }
            | OrchestrationRequest::SetReady { .. }
            | OrchestrationRequest::UseSetup { .. }
            | OrchestrationRequest::Unlink { .. } => false,
        },
        Request::Review(r) => match r {
            // Keep, and its Undo, from the phone (ADR 0032, item 20): without
            // a commit message, and without the protected files a keep
            // copies only on the person's own choice at the computer.
            ReviewRequest::Approve {
                commit,
                include_protected,
                ..
            } => commit.is_none() && !include_protected,
            // Discard keeps what it drops for its Undo (ADR 0014, amendment
            // 2026-12-07).
            ReviewRequest::List { .. }
            | ReviewRequest::UndoKeep { .. }
            | ReviewRequest::Reject { .. }
            | ReviewRequest::UndoReject { .. } => true,
            ReviewRequest::Diff { .. }
            | ReviewRequest::LastStep { .. }
            | ReviewRequest::File { .. }
            | ReviewRequest::CheckLog { .. }
            | ReviewRequest::RunCheck { .. }
            | ReviewRequest::Warnings { .. }
            // A key called fine is judged at the computer, by its warning.
            | ReviewRequest::KeyFine { .. }
            | ReviewRequest::Resolve { .. }
            | ReviewRequest::Take { .. }
            | ReviewRequest::UndoTake { .. }
            | ReviewRequest::DiscardHunk { .. }
            | ReviewRequest::UndoDiscard { .. }
            | ReviewRequest::Comment { .. }
            | ReviewRequest::Update { .. }
            // Who keeps changes is chosen on the computer only.
            | ReviewRequest::AutoKeep
            | ReviewRequest::SetAutoKeep { .. } => false,
        },
        // Questions that wait: the phone reads a task's board and answers
        // the questions on it (docs/specs/deferred-questions.md). Of notes it
        // posts only the one that changes an answer already given, by Ovra's
        // 30-minute rule or by the person; other notes and the rule itself
        // stay on the computer.
        Request::Board(r) => match r {
            BoardRequest::List { .. } | BoardRequest::Answer { .. } => true,
            BoardRequest::Post { text, .. } => text.starts_with("Changed my answer to "),
            BoardRequest::TakeRecommended
            | BoardRequest::SetTakeRecommended { .. } => false,
        },
        // The phone writes the Coordinator, which starts tasks for it below
        // Bypass (ADR 0032, item 19; [`capped`]). Plain text only, as for
        // agents; how much it decides alone is set at the computer.
        Request::Coordinator(r) => match r {
            CoordinatorRequest::Send { context, .. } => context.is_empty(),
            CoordinatorRequest::History { .. }
            | CoordinatorRequest::Read { .. }
            // Stopping an answer, as `agents.stop` stops an agent.
            | CoordinatorRequest::Stop { .. }
            | CoordinatorRequest::Start { .. }
            | CoordinatorRequest::NotNow { .. }
            | CoordinatorRequest::React { .. }
            // Plain text, as `send` takes it from the phone.
            | CoordinatorRequest::Edit { .. }
            // How much it decides alone stays below the access the person
            // set at the computer (ADR 0028).
            | CoordinatorRequest::SetDecides { .. }
            // Later's items, and Start or Drop on one, as for tasks
            // (ADR 0039); what is kept and how is changed at the computer.
            | CoordinatorRequest::Later { .. }
            | CoordinatorRequest::LaterStart { .. }
            | CoordinatorRequest::LaterDrop { .. }
            | CoordinatorRequest::LaterUndrop { .. } => true,
            // The setup is changed at the computer, as `team.*` is.
            CoordinatorRequest::ApplySettings { .. }
            | CoordinatorRequest::StartOver { .. }
            | CoordinatorRequest::UndoStartOver { .. }
            // What the Coordinator remembers is seen and changed at the
            // computer (ADR 0034).
            | CoordinatorRequest::Notes { .. }
            | CoordinatorRequest::NoteEdit { .. }
            | CoordinatorRequest::Forget { .. }
            | CoordinatorRequest::Unforget { .. }
            | CoordinatorRequest::Plan { .. }
            | CoordinatorRequest::SetPlan { .. }
            | CoordinatorRequest::LaterAdd { .. }
            | CoordinatorRequest::LaterEdit { .. }
            | CoordinatorRequest::LaterMove { .. } => false,
        },
        Request::Fs(_)
        | Request::Open(_)
        | Request::Terminals(_)
        | Request::Search(_)
        | Request::Policy(_)
        | Request::Secrets(_)
        | Request::Audit(_)
        | Request::Netproxy(_)
        | Request::Git(_)
        | Request::Lsp(_)
        | Request::Servers(_)
        // A command runs on the computer: only the person there types one
        // (docs/specs/person-commands.md).
        | Request::Shell(_)
        | Request::Pr(_)
        | Request::Context(_)
        | Request::Remote(_)
        | Request::Setup(_)
        | Request::Catalog(_)
        | Request::Ssh(_)
        // Only the person at the computer makes or runs schedules (ADR 0017).
        | Request::Schedules(_)
        // The week and its look back are read and acted on at the computer.
        | Request::Stats(_) => false,
        // A site for one task's browser, as its agent asked ([`checked`]).
        Request::Browser(r) => matches!(r, BrowserRequest::AllowSite { .. }),
        // The simulator runs on the computer, for the person there.
        | Request::Simulator(_) => false,
        // Databases are read and changed at the computer.
        Request::Db(_) => false,
        Request::Tunnels(_) | Request::Desktop(_) => false,
        // Extensions are added and switched at the computer (ADR 0031).
        Request::Ext(_) => false,
        // The Coordinator is set up at the computer (ADR 0033).
        Request::Team(_) => false,
        // Limits are set at the computer (`docs/specs/computer-limits.md`).
        Request::Computer(_) => false,
        // Logs are read at the computer, beside the task.
        Request::Logs(_) => false,
        // Profiles are a flame graph beside the task, on the computer.
        Request::Profiles(_) => false,
        Request::Net(_) => false,
        // The computer's microphone listens to the person at the computer;
        // a phone has its own dictation.
        Request::OnDevice(_) => false,
        // Debug marks show in the editor, at the computer.
        Request::Debug(_) => false,
        // The phone has no editor; fetching is the computer's business.
        Request::Grammars(_) => false,
        // A server's screen is a page on this computer's loopback; the
        // phone shows its text (`docs/specs/mcp-apps.md`).
        Request::Apps(_) => false,
        // Only the person at the computer installs Ovra's updates (ADR 0043).
        Request::Update(_) => false,
    }
}

/// The checks of what [`allows`] lets a phone send that need the core's
/// state: an "Always allow" never for a key or a request answered on the
/// computer only, and a setting only as an open question for the person
/// on the task's board asks for it, never Full access or Bypass; a task's
/// level at any time with "Change access from the phone".
pub(crate) fn checked(core: &Core, request: &Request) -> Result<(), ProtocolError> {
    let ok = match request {
        Request::Permissions(PermissionsRequest::Answer {
            id, always: true, ..
        }) => !core
            .sessions()
            .permissions
            .pending()
            .iter()
            .any(|r| &r.id == id && (r.tool == KEY_TOOL || desktop_only(r))),
        // Waiting requests are answered each on its own card, where keys
        // and the computer's own cards are refused: never run from here.
        Request::Agents(AgentsRequest::SetAccess {
            session,
            level,
            run_waiting,
        }) => {
            // With "Change access from the phone" any level this machine
            // gives, asked for or not (ADR 0014, amendment 2026-12-07).
            run_waiting.is_empty()
                && phone_level(core, *level)
                && (phone_access(core)
                    || asked(
                        core,
                        session,
                        |c| matches!(c, SettingsChange::TaskAccess { level: l } if l == level),
                    ))
        }
        Request::Agents(AgentsRequest::Grant {
            session,
            path,
            write,
        }) => asked(
            core,
            session,
            |c| matches!(c, SettingsChange::Folder { path: p, write: w } if p == path && (*w || !write)),
        ),
        Request::Agents(AgentsRequest::Agree { session, item }) => {
            asked(core, session, |c| match (c, item) {
                (SettingsChange::OvraTool { name }, Agreed::OvraTool { name: n }) => name == n,
                (SettingsChange::PushBranch, Agreed::PushBranch) => true,
                _ => false,
            })
        }
        // Only the asked field may differ from the level of each of the
        // task's Claude sessions now, which all take the new one.
        Request::Agents(AgentsRequest::SetLevel { session, level }) => {
            let same_but = |model: bool| {
                crate::orchestration::with_task_sessions(core, session, |ids| {
                    ids.iter().all(|id| {
                        core.sessions()
                            .find(id, |s| {
                                let info = s.info();
                                info.agent != AgentKind::Claude
                                    || (info.context_size == level.context
                                        && (model || info.model == level.model)
                                        && (!model || info.effort == level.effort))
                            })
                            .unwrap_or(true)
                    })
                })
            };
            let model = asked(
                core,
                session,
                |c| matches!(c, SettingsChange::Model { model } if level.model == Some(*model)),
            );
            let effort = asked(
                core,
                session,
                |c| matches!(c, SettingsChange::Effort { effort } if level.effort == Some(*effort)),
            );
            (model && same_but(true)) || (effort && same_but(false))
        }
        Request::Agents(AgentsRequest::SetLimit { limit }) => crate::orchestration::person_asked(
            core,
            None,
            |c| matches!(c, SettingsChange::AgentLimit { limit: l } if l == limit),
        ),
        Request::Browser(BrowserRequest::AllowSite { session, site }) => asked(
            core,
            session,
            |c| matches!(c, SettingsChange::Site { site: s, commands: false } if s == site),
        ),
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(ProtocolError::new(
            ErrorCode::Forbidden,
            "this is answered on the computer only",
        ))
    }
}

fn asked(core: &Core, session: &SessionId, wanted: impl Fn(&SettingsChange) -> bool) -> bool {
    crate::orchestration::person_asked(core, Some(session), wanted)
}

/// Whether a phone may set a task to `level`: never above what this
/// machine gives, and Bypass only with "Change access from the phone".
fn phone_level(core: &Core, level: AccessLevel) -> bool {
    core.allows_level(level) && (phone_access(core) || level != AccessLevel::Bypass)
}

/// Whether `request` is answered on the computer only: a draft
/// extension's card (`ext_try`).
pub fn desktop_only(request: &PermissionRequest) -> bool {
    request.tool == format!("{}ext_try", crate::orchestration::IDE_TOOL_PREFIX)
        // A server's screen asks: the phone never shows the screen.
        || request
            .reason
            .as_ref()
            .and_then(|r| r.kind.as_deref())
            .is_some_and(|kind| kind == crate::agents::SCREEN_KIND)
}

/// Whether a phone gets `event`.
pub(crate) fn shows(event: &Event) -> bool {
    match event {
        Event::Info(InfoEvent::Ready | InfoEvent::Resync { .. })
        | Event::Permissions(PermissionsEvent::Resolved { .. })
        | Event::Orchestration(OrchestrationEvent::Changed { .. })
        | Event::Review(ReviewEvent::Changed { .. })
        | Event::Board(BoardEvent::Changed { .. })
        | Event::Power(PowerEvent::Changed(_)) => true,
        Event::Permissions(PermissionsEvent::Requested(r)) => !desktop_only(r),
        // What the agent asks to show is for the desktop. A phone hears of
        // a review request through push and re-reads on `review.changed`.
        Event::Orchestration(OrchestrationEvent::Show { .. })
        | Event::Review(ReviewEvent::Requested { .. })
        | Event::Info(InfoEvent::Backups(_)) => false,
        Event::Agents(e) => match e {
            AgentsEvent::LimitChanged(_)
            | AgentsEvent::Message { .. }
            | AgentsEvent::Status { .. }
            | AgentsEvent::Activity { .. }
            | AgentsEvent::Background { .. }
            | AgentsEvent::Billing { .. }
            | AgentsEvent::Sandbox { .. }
            | AgentsEvent::Queue { .. }
            | AgentsEvent::Planning { .. }
            | AgentsEvent::Renamed { .. }
            | AgentsEvent::Level { .. }
            | AgentsEvent::Stuck { .. }
            | AgentsEvent::PlanWait { .. } => true,
            AgentsEvent::ResearchLimitChanged(_)
            | AgentsEvent::TerminalChanged { .. }
            | AgentsEvent::Kind { .. }
            | AgentsEvent::Screen { .. }
            | AgentsEvent::TextDelta { .. } => false,
        },
        Event::Projects(e) => match e {
            ProjectsEvent::Shown(_) => true,
            ProjectsEvent::Changed { .. }
            | ProjectsEvent::CloneProgress { .. }
            | ProjectsEvent::CloneDone { .. } => false,
        },
        Event::Ext(_)
        | Event::Apps(_)
        | Event::Computer(_)
        | Event::Team(_)
        | Event::Db(_)
        | Event::Tunnels(_)
        | Event::Profiles(_)
        | Event::Desktop(_)
        | Event::Update(_)
        | Event::Debug(_)
        | Event::OnDevice(_)
        | Event::Resources(_)
        | Event::Fs(_)
        | Event::Terminals(_)
        | Event::Search(_)
        | Event::Policy(_)
        | Event::Secrets(_)
        | Event::Audit(_)
        | Event::Netproxy(_)
        | Event::Lsp(_)
        | Event::Servers(_)
        | Event::Shell(_)
        | Event::Browser(_)
        | Event::Pr(_)
        | Event::Remote(_)
        | Event::Ssh(_)
        | Event::Schedules(_) => false,
        Event::Coordinator(e) => match e {
            CoordinatorEvent::Message { .. }
            | CoordinatorEvent::Partial { .. }
            | CoordinatorEvent::Later { .. } => true,
            CoordinatorEvent::Notes { .. } | CoordinatorEvent::Plan { .. } => false,
        },
    }
}

/// The access level a task the phone starts gets, from the one it would
/// get at the computer: never Bypass, which becomes Auto (ADR 0032), unless
/// the person turned on "Change access from the phone"; and never above
/// what this machine gives ([`Core::level_cap`]).
pub(crate) fn capped(core: &Core, level: AccessLevel) -> AccessLevel {
    let level = if level == AccessLevel::Bypass && !phone_access(core) {
        AccessLevel::Auto
    } else {
        level
    };
    level.min(core.level_cap())
}

/// Whether the person turned on "Change access from the phone" (ADR 0014,
/// amendment 2026-12-07). Off when the settings cannot be read.
pub(crate) fn phone_access(core: &Core) -> bool {
    core.project_store()
        .agent_settings()
        .is_ok_and(|s| s.access_switches.phone_access)
}

/// The level of a task the phone starts when it asks for `asked`: the
/// lower of the two, so a phone can ask a task to ask more, never less.
pub(crate) fn lower(cap: AccessLevel, asked: Option<AccessLevel>) -> AccessLevel {
    asked.map_or(cap, |asked| asked.min(cap))
}

#[cfg(test)]
mod tests;
