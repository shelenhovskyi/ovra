//! What a paired phone may do (ADR 0014, `docs/specs/companion.md`): an
//! explicit list of requests and events. Matches name every variant of the
//! domains a phone may use, so a new method there fails to compile until
//! someone decides; other domains are refused as a whole.

use crate::protocol::agents::{AgentsEvent, AgentsRequest};
use crate::protocol::board::{BoardEvent, BoardRequest};
use crate::protocol::info::{InfoEvent, InfoRequest};
use crate::protocol::orchestration::{OrchestrationEvent, OrchestrationRequest};
use crate::protocol::permissions::{PermissionsEvent, PermissionsRequest};
use crate::protocol::power::{PowerEvent, PowerRequest};
use crate::protocol::projects::ProjectsRequest;
use crate::protocol::review::{ReviewEvent, ReviewRequest};
use crate::protocol::{Event, Request};

/// Whether a phone may send `request`.
pub(crate) fn allows(request: &Request) -> bool {
    match request {
        Request::Info(InfoRequest::Get)
        | Request::Power(PowerRequest::Get | PowerRequest::SetMode { .. }) => true,
        Request::Projects(r) => match r {
            ProjectsRequest::List => true,
            ProjectsRequest::Add { .. }
            | ProjectsRequest::Create { .. }
            // Cloning writes a new folder on the computer.
            | ProjectsRequest::Clone { .. }
            | ProjectsRequest::CloneCancel { .. }
            | ProjectsRequest::Remove { .. }
            | ProjectsRequest::Open { .. }
            | ProjectsRequest::Trust { .. }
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
            | AgentsRequest::Unqueue { .. }
            | AgentsRequest::CancelPlanWait { .. }
            | AgentsRequest::Interrupt { .. }
            | AgentsRequest::Stop { .. }
            | AgentsRequest::Transcript { .. }
            | AgentsRequest::Capacity { .. }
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
            // Access is changed on the computer only (ADR 0019).
            | AgentsRequest::SetAccess { .. }
            | AgentsRequest::Grant { .. }
            | AgentsRequest::Revoke { .. }
            | AgentsRequest::SetLevel { .. }
            // Approving a plan lets the agent change files: like Keep, on
            // the computer only.
            | AgentsRequest::ApprovePlan { .. }
            // The phone shows tasks and answers them; names are made on
            // the computer.
            | AgentsRequest::Rename { .. }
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
            | AgentsRequest::Resume { .. }
            | AgentsRequest::ResumeInterrupted { .. }
            // The computer's own conversations and terminals stay there.
            | AgentsRequest::FromTerminal { .. }
            | AgentsRequest::TakeFromTerminal { .. }
            | AgentsRequest::ContinueInTerminal { .. }
            | AgentsRequest::SetLimit { .. }
            | AgentsRequest::ResearchLimit
            | AgentsRequest::SetResearchLimit { .. }
            // The terminal start changes who asks: only on the computer.
            | AgentsRequest::Terminal
            | AgentsRequest::SetTerminal { .. }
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
            // "Always allow" changes the project's policy: only on the computer.
            PermissionsRequest::Answer {
                always,
                saved_answers,
                ..
            } => !always && !saved_answers,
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
            | OrchestrationRequest::Unlink { .. } => false,
        },
        Request::Review(r) => match r {
            ReviewRequest::List { .. } => true,
            ReviewRequest::Diff { .. }
            | ReviewRequest::LastStep { .. }
            | ReviewRequest::File { .. }
            | ReviewRequest::CheckLog { .. }
            | ReviewRequest::RunCheck { .. }
            | ReviewRequest::Warnings { .. }
            | ReviewRequest::Approve { .. }
            | ReviewRequest::Reject { .. }
            | ReviewRequest::UndoReject { .. }
            | ReviewRequest::Resolve { .. }
            | ReviewRequest::Take { .. }
            | ReviewRequest::UndoTake { .. }
            | ReviewRequest::UndoKeep { .. }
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
        | Request::Browser(_)
        | Request::Pr(_)
        | Request::Context(_)
        | Request::Remote(_)
        | Request::Setup(_)
        | Request::Catalog(_)
        | Request::Ssh(_)
        // Only the person at the computer makes or runs schedules (ADR 0017).
        | Request::Schedules(_)
        // The phone starts no tasks, so it has no Coordinator conversation.
        | Request::Coordinator(_)
        // The week and its look back are read and acted on at the computer.
        | Request::Stats(_) => false,
        // The simulator runs on the computer, for the person there.
        | Request::Simulator(_) => false,
        // Extensions are added and switched at the computer (ADR 0031).
        Request::Ext(_) => false,
    }
}

/// Whether a phone gets `event`.
pub(crate) fn shows(event: &Event) -> bool {
    match event {
        Event::Info(InfoEvent::Ready | InfoEvent::Resync { .. })
        | Event::Permissions(PermissionsEvent::Requested(_) | PermissionsEvent::Resolved { .. })
        | Event::Orchestration(OrchestrationEvent::Changed { .. })
        | Event::Review(ReviewEvent::Changed { .. })
        | Event::Board(BoardEvent::Changed { .. })
        | Event::Power(PowerEvent::Changed(_)) => true,
        // What the agent asks to show is for the desktop. A phone hears of
        // a review request through push and re-reads on `review.changed`.
        Event::Orchestration(OrchestrationEvent::Show { .. })
        | Event::Review(ReviewEvent::Requested { .. }) => false,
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
            | AgentsEvent::Screen { .. }
            | AgentsEvent::TextDelta { .. } => false,
        },
        Event::Projects(_)
        | Event::Ext(_)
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
        | Event::Schedules(_)
        | Event::Coordinator(_) => false,
    }
}

#[cfg(test)]
mod tests;
