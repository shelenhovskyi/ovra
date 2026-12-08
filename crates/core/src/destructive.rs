//! Agents pressing a control that deletes (`docs/specs/ui-guards.md`):
//! Ovra presses one only when the agent named it beforehand (`expect`)
//! and its label is that name, so a step that lands on another control,
//! such as "Delete all" where the agent meant one item's "Delete", presses
//! nothing. Nothing here asks the person.

use crate::protocol::{ErrorCode, ProtocolError};

/// How words of a deleting control's label begin, in the languages apps
/// most often show. Cyrillic is written as escapes: the repository keeps
/// to ASCII there.
const STEMS: [&str; 29] = [
    "delete",
    "remov",
    "erase",
    "clear",
    "discard",
    "wipe",
    "reset",
    "destroy",
    "purge",
    "trash",
    "uninstall",
    "l\u{f6}sch",
    "entfern",
    "supprim",
    "effac",
    "elimin",
    "borra",
    "apag",
    "exclui",
    "rimuov",
    // Ukrainian: vydal-, vyluch-, stert-, ochyst-, skynu-, znyshch-.
    "\u{432}\u{438}\u{434}\u{430}\u{43b}",
    "\u{432}\u{438}\u{43b}\u{443}\u{447}",
    "\u{441}\u{442}\u{435}\u{440}\u{442}",
    "\u{43e}\u{447}\u{438}\u{441}\u{442}",
    "\u{441}\u{43a}\u{438}\u{43d}\u{443}",
    "\u{437}\u{43d}\u{438}\u{449}",
    // Russian: udal-, sbros-, unichtozh-.
    "\u{443}\u{434}\u{430}\u{43b}",
    "\u{441}\u{431}\u{440}\u{43e}\u{441}",
    "\u{443}\u{43d}\u{438}\u{447}\u{442}\u{43e}\u{436}",
];

/// The most characters of a label an answer quotes.
const QUOTED: usize = 80;

/// The words of `text`, lower case, without punctuation.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether a control labelled `label` looks like one that deletes or
/// clears something.
pub(crate) fn looks_destructive(label: &str) -> bool {
    words(label)
        .iter()
        .any(|word| STEMS.iter().any(|stem| word.starts_with(stem)))
}

/// Refuses a press on the control labelled `label` when it looks like one
/// that deletes and `expect` is not its name (case, spaces and punctuation
/// aside). Any other control is pressed whatever `expect` says.
pub(crate) fn check_press(label: &str, expect: Option<&str>) -> Result<(), ProtocolError> {
    if !looks_destructive(label) {
        return Ok(());
    }
    let shown = quoted(label);
    match expect {
        Some(expect) if words(expect) == words(label) => Ok(()),
        Some(expect) => Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!(
                "nothing was pressed: the control there is {shown}, not {}. Look at the screen again before the next step",
                quoted(expect)
            ),
        )),
        None => Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!(
                "nothing was pressed: {shown} deletes or clears something, and Ovra presses such a control only when you name it. If it is the one you mean, press it again with expect set to its label"
            ),
        )),
    }
}

/// `text` on one line in quotes, cut to [`QUOTED`] characters.
fn quoted(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut kept: String = line.chars().take(QUOTED).collect();
    if line.chars().count() > QUOTED {
        kept.push('\u{2026}');
    }
    format!("\"{kept}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Vydalyty ne nadislani" (Delete unsent) in Ukrainian.
    const DELETE_UNSENT_UK: &str = "\u{412}\u{438}\u{434}\u{430}\u{43b}\u{438}\u{442}\u{438} \u{43d}\u{435} \u{43d}\u{430}\u{434}\u{456}\u{441}\u{43b}\u{430}\u{43d}\u{456}";
    /// "Vydalyty" (Delete) in Ukrainian.
    const DELETE_UK: &str = "\u{412}\u{438}\u{434}\u{430}\u{43b}\u{438}\u{442}\u{438}";

    fn refused(result: Result<(), ProtocolError>) -> ProtocolError {
        result.err().unwrap_or_else(|| panic!("pressed"))
    }

    #[test]
    fn deleting_labels_are_told_apart_from_others() {
        for label in [
            "Delete",
            "Delete All",
            "Remove from list",
            "Erase All Content and Settings",
            "Clear history",
            "Discard changes",
            "Reset",
            "Move to Trash",
            "Alles l\u{f6}schen",
            DELETE_UNSENT_UK,
            "\u{423}\u{434}\u{430}\u{43b}\u{438}\u{442}\u{44c}",
        ] {
            assert!(looks_destructive(label), "{label}");
        }
        for label in ["Send", "Sign in", "Save draft", "Edit", "Selected", ""] {
            assert!(!looks_destructive(label), "{label}");
        }
    }

    #[test]
    fn a_deleting_control_is_pressed_only_under_its_own_name() {
        assert!(check_press("Delete", Some("delete")).is_ok());
        assert!(check_press("Delete draft", Some("  Delete  draft. ")).is_ok());
        assert!(check_press(DELETE_UNSENT_UK, Some(DELETE_UNSENT_UK)).is_ok());
        // The incident: one draft's Delete meant, Delete unsent under the tap.
        let wrong = refused(check_press(DELETE_UNSENT_UK, Some(DELETE_UK)));
        assert_eq!(wrong.code, ErrorCode::Conflict);
        assert!(wrong.message.starts_with("nothing was pressed"));
        let unnamed = refused(check_press("Delete All", None));
        assert!(unnamed.message.contains("\"Delete All\""));
        assert!(unnamed.message.contains("expect"));
        // Anything else is pressed, named or not.
        assert!(check_press("Send", None).is_ok());
        assert!(check_press("Send", Some("Delete")).is_ok());
    }

    #[test]
    fn a_long_label_is_quoted_on_one_short_line() {
        let label = format!("Delete\n{}", "x".repeat(200));
        let said = refused(check_press(&label, None)).message;
        assert!(!said.contains('\n'));
        assert!(said.contains('\u{2026}'));
    }
}
