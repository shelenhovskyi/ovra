//! `StartTask` rules: whether an agent of this project may start a task
//! in another project of the person's list without asking
//! (`docs/specs/tasks-in-other-projects.md`). The match is that project's
//! folder, by its full path. They decide as `UseKey` rules do: `deny`,
//! then `ask`, then `auto`. An `auto` rule counts without a sandbox: the
//! task it starts runs in its own copy and waits for the person's Keep
//! there, like any task the person starts.

use crate::protocol::policy::{Policy, PolicyAction, PolicyRule};

use super::text;

/// The pseudo-tool of rules for tasks started elsewhere:
/// `StartTask(<project folder>)`.
pub(crate) const START_TASK_TOOL: &str = "StartTask";

/// Why a `StartTask` rule is refused, if it is.
pub(crate) fn refused(rule: &PolicyRule) -> Option<&'static str> {
    if rule.exact {
        return Some("a StartTask rule matches a project's folder, never a command");
    }
    match &rule.pattern {
        Some(folder) if !folder_ok(folder) || folder.ends_with(['/', '\\']) => {
            Some("a StartTask match is a project's folder, by its full path")
        }
        // Every project at once would be too wide to skip the question for.
        None if rule.action == PolicyAction::Auto => {
            Some("an auto StartTask rule names one project's folder")
        }
        _ => None,
    }
}

/// An absolute path without `.`/`..` parts or characters that hide text.
fn folder_ok(folder: &str) -> bool {
    (folder.starts_with('/') || std::path::Path::new(folder).is_absolute())
        && !folder
            .split(['/', '\\'])
            .any(|part| part == "." || part == "..")
        && !folder
            .chars()
            .any(|c| c.is_control() || crate::untrusted::hides_text(c))
}

/// What the project's `StartTask` rules say about starting a task in the
/// project whose folder is `root`.
pub(crate) fn decide(policy: &Policy, root: &str) -> Option<(PolicyAction, String)> {
    let matching = |action: PolicyAction| {
        policy
            .rules
            .iter()
            .filter(|r| r.action == action && r.tool == START_TASK_TOOL)
            .find(|r| match &r.pattern {
                Some(pattern) => same_folder(pattern, root),
                // A stored auto rule without a match allows nothing.
                None => action != PolicyAction::Auto,
            })
            .map(|r| (action, text(r)))
    };
    matching(PolicyAction::Deny)
        .or_else(|| matching(PolicyAction::Ask))
        .or_else(|| matching(PolicyAction::Auto))
}

/// Whether a rule's folder names `root`: a separator at the end aside, and
/// in any case where folders' names are (macOS and Windows).
pub(crate) fn same_folder(pattern: &str, root: &str) -> bool {
    let trim = |p: &str| p.trim_end_matches(['/', '\\']).to_owned();
    let (pattern, root) = (trim(pattern), trim(root));
    if cfg!(any(target_os = "macos", windows)) {
        pattern.to_lowercase() == root.to_lowercase()
    } else {
        pattern == root
    }
}

/// The rule "Always allow" offers: tasks in the project at `root`.
pub(crate) fn always(root: &str) -> Option<PolicyRule> {
    let rule = PolicyRule {
        tool: START_TASK_TOOL.to_owned(),
        pattern: Some(root.to_owned()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    };
    refused(&rule).is_none().then_some(rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(pattern: Option<&str>, action: PolicyAction) -> PolicyRule {
        PolicyRule {
            tool: START_TASK_TOOL.to_owned(),
            pattern: pattern.map(str::to_owned),
            action,
            exact: false,
            from_approval: false,
            added_ms: None,
        }
    }

    #[test]
    fn a_rule_names_one_folder_by_its_full_path() {
        assert_eq!(refused(&rule(Some("/w/docs"), PolicyAction::Auto)), None);
        assert!(refused(&rule(Some("docs"), PolicyAction::Auto)).is_some());
        assert!(refused(&rule(Some("/w/../etc"), PolicyAction::Auto)).is_some());
        assert!(refused(&rule(Some("/w/do\u{202e}cs"), PolicyAction::Auto)).is_some());
        assert!(refused(&rule(None, PolicyAction::Auto)).is_some());
        assert!(refused(&rule(Some("/w/docs/"), PolicyAction::Deny)).is_some());
        // Asking or refusing for every project is fine.
        assert_eq!(refused(&rule(None, PolicyAction::Deny)), None);
    }

    #[test]
    fn deny_wins_then_ask_then_auto() {
        let auto = rule(Some("/w/docs"), PolicyAction::Auto);
        let mut policy = Policy {
            rules: vec![auto.clone()],
            ..Policy::default()
        };
        assert_eq!(
            decide(&policy, "/w/docs").map(|d| d.0),
            Some(PolicyAction::Auto)
        );
        assert_eq!(decide(&policy, "/w/other"), None);
        // A stored rule written with a separator at the end still holds.
        policy.rules = vec![rule(Some("/w/docs/"), PolicyAction::Deny)];
        assert_eq!(
            decide(&policy, "/w/docs").map(|d| d.0),
            Some(PolicyAction::Deny)
        );
        policy.rules = vec![auto.clone()];
        policy.rules.push(rule(None, PolicyAction::Ask));
        assert_eq!(
            decide(&policy, "/w/docs").map(|d| d.0),
            Some(PolicyAction::Ask)
        );
        policy.rules.push(rule(Some("/w/docs"), PolicyAction::Deny));
        assert_eq!(
            decide(&policy, "/w/docs").map(|d| d.0),
            Some(PolicyAction::Deny)
        );
    }

    #[test]
    fn always_offers_the_project_alone() {
        let offered = PolicyRule {
            from_approval: true,
            ..rule(Some("/w/docs"), PolicyAction::Auto)
        };
        assert_eq!(always("/w/docs"), Some(offered));
        assert_eq!(always("docs"), None);
    }
}
