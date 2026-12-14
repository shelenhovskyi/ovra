//! What Ovra puts in an agent's prompt stays within
//! `agents/roles/prompt-budget.json` (`docs/specs/prompt-budget.md`): each
//! role's fixed instructions, and the Coordinator's turn with everything
//! Ovra adds (journal, notes, plan, rules, handoff, conversation) filled to
//! its limits. The snapshot shows each change.

use std::fmt::Write as _;

use super::*;
use crate::orchestration::answer::{Turn, prompt};
use crate::orchestration::coordinator;
use crate::protocol::coordinator::{MemoryKind, Said};

const BUDGET: &str = include_str!("../../../../../agents/roles/prompt-budget.json");

/// Each role's fixed instructions, as the CLI gets them
/// (`agent-runtime/src/launch.rs`, `aside.rs`, and this module's prompts).
const ROLES: [(&str, &[&str]); 10] = [
    (
        "lead",
        &[
            include_str!("../../../../../agents/roles/coordinator.md"),
            include_str!("../../../../../agents/roles/answers.md"),
        ],
    ),
    (
        "worker",
        &[
            include_str!("../../../../../agents/roles/worker.md"),
            include_str!("../../../../../agents/roles/answers.md"),
        ],
    ),
    (
        "research",
        &[
            include_str!("../../../../../agents/roles/research.md"),
            include_str!("../../../../../agents/roles/answers.md"),
        ],
    ),
    (
        "solo",
        &[include_str!("../../../../../agents/roles/task.md")],
    ),
    (
        "coordinator",
        &[include_str!(
            "../../../../../agents/roles/coordinator-answer.md"
        )],
    ),
    (
        "coordinator follow-up",
        &[include_str!(
            "../../../../../agents/roles/coordinator-follow.md"
        )],
    ),
    (
        "plan check",
        &[include_str!(
            "../../../../../agents/roles/coordinator-plan-check.md"
        )],
    ),
    (
        "by rules",
        &[include_str!(
            "../../../../../agents/roles/coordinator-rules.md"
        )],
    ),
    (
        "coordinator over",
        &[include_str!(
            "../../../../../agents/roles/coordinator-over.md"
        )],
    ),
    (
        "side question",
        &[include_str!("../../../../../agents/roles/aside.md")],
    ),
];

/// What Ovra tells a role only when the situation is there (Orca
/// comparison A9: a short role prompt, the rest loaded when it applies):
/// the role, the note's words, and the words that name its subject. A role
/// prompt that names a subject says it twice, or for nothing where the
/// situation is absent, and drifts from the note: say it in the note only.
fn situations() -> Vec<(&'static str, String, &'static [&'static str])> {
    use crate::protocol::team::Pace;
    let pace = [Pace::Lite, Pace::Economy, Pace::Max, Pace::Ultra]
        .into_iter()
        .filter_map(crate::orchestration::pace::note)
        .collect::<Vec<_>>()
        .join("\n");
    vec![
        ("lead", pace, &["pace", "Lite", "Economy", "Ultra"]),
        (
            "lead",
            crate::team::parts::TEAM_NOTE.to_owned(),
            &["<team>", "template"],
        ),
    ]
}

#[test]
fn a_role_prompt_leaves_a_situation_to_its_note() {
    for (role, note, words) in situations() {
        let (_, texts) = ROLES
            .iter()
            .find(|(name, _)| *name == role)
            .unwrap_or_else(|| panic!("no role {role}"));
        for word in words {
            assert!(
                note.contains(word)
                    || note.to_lowercase().contains(&word.to_lowercase())
                    || word.starts_with('<'),
                "the note for {word} does not name it: {note}"
            );
            for text in *texts {
                assert!(
                    !text.contains(word),
                    "the {role} prompt names `{word}`, which its note says when it applies"
                );
            }
        }
    }
}

/// The roles that write to the person in the Coordinator conversation
/// speak as one colleague: a prompt that describes a line for the person as
/// "what the task does" gets "The task will check..." back, Ovra's
/// machinery as the one who acts (owner, 2026-12-14). Each says the rule,
/// and none frames a line for the person by what a task, agent or part does.
#[test]
fn the_coordinator_speaks_as_itself_not_as_its_tasks() {
    // From each "for the person" to the end of its sentence.
    let frames_by_machinery = |text: &str| {
        text.match_indices("for the person").any(|(at, _)| {
            let rest = &text[at..];
            let sentence = &rest[..rest.find(". ").unwrap_or(rest.len())];
            ["task", "agent", "part"]
                .iter()
                .any(|who| sentence.contains(&format!(": what the {who}")))
        })
    };
    for role in ["coordinator", "coordinator follow-up"] {
        let (_, texts) = ROLES
            .iter()
            .find(|(name, _)| *name == role)
            .unwrap_or_else(|| panic!("no role {role}"));
        let text = texts.concat().replace('\n', " ");
        assert!(
            text.contains("as yourself"),
            "the {role} prompt does not say to speak as itself"
        );
        assert!(
            !frames_by_machinery(&text),
            "the {role} prompt frames a line for the person by what a task does"
        );
    }
}

/// Claude's tokens for English prose, estimated at four characters a token.
fn tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

fn budget() -> serde_json::Value {
    serde_json::from_str(BUDGET).unwrap_or_else(|e| panic!("{e}"))
}

fn limit(budget: &serde_json::Value, group: &str, name: &str) -> u64 {
    budget[group][name]
        .as_u64()
        .unwrap_or_else(|| panic!("no budget for {group}.{name}"))
}

#[test]
fn each_role_s_instructions_stay_within_their_budget() {
    let budget = budget();
    let mut table = String::from("role | tokens | budget\n");
    for (role, files) in ROLES {
        let used: u64 = files.iter().map(|f| tokens(f)).sum();
        let most = limit(&budget, "roles", role);
        writeln!(table, "{role} | {used} | {most}").ok();
        assert!(used <= most, "{role}: {used} tokens, budget {most}");
    }
    insta::assert_snapshot!("roles", table);
}

/// A section of the prompt, by its mark, with the marks.
fn section<'a>(prompt: &'a str, mark: &str) -> &'a str {
    let open = format!("<{mark}>");
    let close = format!("</{mark}>");
    let Some(start) = prompt.rfind(&open) else {
        return "";
    };
    let end = prompt[start..]
        .find(&close)
        .map_or(prompt.len(), |at| start + at + close.len());
    &prompt[start..end]
}

/// Every source Ovra reads into the Coordinator's turn, past its limits:
/// 500 long lines, 60 long notes, a plan with 30 stops, rules files twice
/// the cut, and long replies at the end of the conversation.
async fn filled(fx: &Fx) -> u64 {
    let project = ProjectId("p1".into());
    let long = |n: usize| "word ".repeat(n);
    for n in 0..80 {
        let text = format!("{n} {}", long(60));
        coordinator::remember(&fx.core, &project, MemoryKind::Fact, None, &text, 1);
    }
    // Straight into the log: `say` saves the whole state for each line,
    // and 500 long lines saved one by one took most of the test's time.
    {
        let orchestration = fx.core.orchestration_state();
        let mut state = orchestration.lock();
        let log = state.coordinator.entry(project.clone()).or_default();
        let at = crate::agents::now_ms();
        for n in 0..488 {
            let text = format!("{n} {}", long(600));
            let you = Said::You {
                text,
                context: Vec::new(),
                edited: false,
            };
            coordinator::add(log, you, at);
        }
        for n in 0..12 {
            let reply = Said::Reply {
                reply_to: n,
                text: long(4_000),
            };
            coordinator::add(log, reply, at);
        }
    }
    let root = std::path::Path::new(ROOT);
    fx.fs.put(root, "AGENTS.md", &long(4_000));
    fx.fs.put(root, "CLAUDE.md", &long(4_000));
    let mut plan = format!("Goal: {}\nDone means: {}\n", long(60), long(60));
    for n in 0..60 {
        writeln!(
            plan,
            "- Not taken: idea {n} {} \u{2014} {}",
            long(20),
            long(20)
        )
        .ok();
    }
    for n in 0..30 {
        let state = if n == 0 { "now" } else { "next" };
        writeln!(plan, "\n## Stop {n} {} ({state})", long(30)).ok();
        for m in 0..10 {
            writeln!(plan, "- Not taken: {m} {} \u{2014} {}", long(20), long(20)).ok();
        }
    }
    fx.fs.put(root, ".ovra/plan.md", &plan);
    crate::orchestration::plan::set_on(&fx.core, &project, true)
        .unwrap_or_else(|e| panic!("{e:?}"));
    coordinator::say(
        &fx.core,
        &project,
        Said::You {
            text: "What next?".into(),
            context: Vec::new(),
            edited: false,
        },
    )
}

#[tokio::test]
async fn the_coordinator_s_turn_stays_within_its_budget_at_every_limit() {
    let fx = fx(say()).await;
    let reply_to = filled(&fx).await;
    let project = ProjectId("p1".into());
    let handoff = format!("{}\n", "word ".repeat(400)).repeat(30);
    let new = Turn::New {
        handoff: Some(&handoff),
    };
    let (new, _) = prompt(&fx.core, &project, reply_to, "What next?", &[], new)
        .await
        .unwrap_or_else(|| panic!("no prompt"));
    let (kept, _) = prompt(
        &fx.core,
        &project,
        reply_to,
        "What next?",
        &[],
        Turn::Kept { seen: 0 },
    )
    .await
    .unwrap_or_else(|| panic!("no prompt"));

    // The kept conversation reads the latest lines since its last answer.
    assert!(kept.contains("earlier lines left out)"), "{kept}");
    let budget = budget();
    let mut table = String::from("part | tokens | budget\n");
    let mut check = |name: &str, used: u64| {
        let most = limit(&budget, "coordinator_turn", name);
        writeln!(table, "{name} | {used} | {most}").ok();
        assert!(used <= most, "{name}: {used} tokens, budget {most}");
    };
    for mark in [
        "journal",
        "notes",
        "handoff",
        "ovra-facts",
        "plan",
        "conversation",
    ] {
        check(mark, tokens(section(&new, mark)));
    }
    check("new conversation", tokens(&new));
    check("kept conversation", tokens(&kept));
    // Windows paths (`C:` before the project root) cost a token here and
    // there; the budgets above hold everywhere, the exact table on Unix.
    if cfg!(unix) {
        insta::assert_snapshot!("coordinator_turn", table);
    }
}
