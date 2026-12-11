//! The Coordinator's `## Needs you` as things the person can act on where
//! they read them (owner, 2026-12-11: a status whose items said "a task
//! waits for your review" or "its report has three questions" with nothing
//! to press). Each item names what it is about by the facts' labels
//! (`- A3: …`, `- archive A1 A4: …`); Ovra takes the label out of the words
//! and gives the item its press ([`NeedsAct`]). An item with no press, one
//! that is no step (`todo:`), no question and no choice, is no thing the
//! person can do: it leaves Needs you for the lines above it, so Needs you
//! never holds words that only point elsewhere.

use super::answer::{Label, label_of};
use crate::protocol::agents::SessionId;
use crate::protocol::coordinator::NeedsAct;

/// `answer` with its Needs you items' labels taken out and its items with
/// no press moved above the section, and the presses, by item. `sessions`
/// gives what the labels name; a label that names nothing is taken out
/// too, as labels never reach the person.
pub(super) fn acts(
    answer: &str,
    sessions: impl Fn(&[Label]) -> Vec<SessionId>,
) -> (String, Vec<NeedsAct>) {
    let lines: Vec<&str> = answer.lines().collect();
    let Some(head) = lines.iter().position(|l| is_needs_head(l)) else {
        return (answer.to_owned(), Vec::new());
    };
    let end = lines[head + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('#'))
        .map_or(lines.len(), |n| head + 1 + n);
    let section = &lines[head + 1..end];
    let starts: Vec<usize> = (0..section.len())
        .filter(|&n| item_words(section[n]).is_some())
        .collect();
    // Prose without a list is one step or one question: the page asks it.
    let Some(&first) = starts.first() else {
        return (answer.to_owned(), Vec::new());
    };
    let mut kept: Vec<String> = section[..first].iter().map(|l| (*l).to_owned()).collect();
    let mut moved: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (k, &at) in starts.iter().enumerate() {
        let until = starts.get(k + 1).copied().unwrap_or(section.len());
        let (bullet, words) = item_words(section[at]).unwrap_or_default();
        let more = &section[at + 1..until];
        let (mark, words) = marked(words);
        let named = mark.as_ref().map(|(_, labels)| sessions(labels));
        let item = format!("{bullet}{words}");
        match (mark, named) {
            (Some((archive, _)), Some(named)) if !named.is_empty() => {
                let number = kept_items(&kept) + 1;
                out.push(NeedsAct {
                    item: u32::try_from(number).unwrap_or(u32::MAX),
                    sessions: named,
                    archive,
                });
                kept.push(item);
                kept.extend(more.iter().map(|l| (*l).to_owned()));
            }
            _ if acted_on(words, more) => {
                kept.push(item);
                kept.extend(more.iter().map(|l| (*l).to_owned()));
            }
            _ => {
                moved.push(format!("- {words}"));
                moved.extend(
                    more.iter()
                        .filter(|l| !l.trim().is_empty())
                        .map(|l| (*l).to_owned()),
                );
            }
        }
    }
    let mut text: Vec<String> = lines[..head].iter().map(|l| (*l).to_owned()).collect();
    if !moved.is_empty() {
        while text.last().is_some_and(|l| l.trim().is_empty()) {
            text.pop();
        }
        text.push(String::new());
        text.extend(moved);
        text.push(String::new());
    }
    if kept_items(&kept) > 0 {
        text.push(lines[head].to_owned());
        text.extend(kept);
    }
    text.extend(lines[end..].iter().map(|l| (*l).to_owned()));
    let mut text = text.join("\n").trim_end().to_owned();
    if answer.ends_with('\n') {
        text.push('\n');
    }
    (text, out)
}

fn is_needs_head(line: &str) -> bool {
    line.trim_start().strip_prefix("## ").is_some_and(|t| {
        t.trim()
            .trim_end_matches('#')
            .trim()
            .eq_ignore_ascii_case("needs you")
    })
}

/// A top-level list item: its bullet as written and its words. Two
/// spaces in, an item is a sub-point (a choice's option).
fn item_words(line: &str) -> Option<(&str, &str)> {
    if line.len() - line.trim_start().len() > 1 {
        return None;
    }
    let trimmed = line.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    let mark = match trimmed.chars().next()? {
        '-' | '*' | '+' => 1,
        _ if (1..=3).contains(&digits) && trimmed[digits..].starts_with(['.', ')']) => digits + 1,
        _ => return None,
    };
    let rest = &trimmed[mark..];
    let words = rest.trim_start();
    if words.is_empty() || words.len() == rest.len() {
        return None;
    }
    let bullet_end = line.len() - words.len();
    Some((&line[..bullet_end], words))
}

fn kept_items(kept: &[String]) -> usize {
    kept.iter().filter(|l| item_words(l).is_some()).count()
}

/// The item's mark (`A3:`, `T1 A4:`, `archive A1 A4:`) and its words
/// without it; no mark when the words before the colon are not all labels.
fn marked(words: &str) -> (Option<(bool, Vec<Label>)>, &str) {
    let plain = words.trim_start_matches(['`', '*']);
    let Some((before, after)) = plain.split_once(':') else {
        return (None, words);
    };
    let before = before.trim_end_matches(['`', '*']).trim();
    let (archive, rest) = match before.split_once(' ') {
        Some((word, rest)) if word.eq_ignore_ascii_case("archive") => (true, rest),
        _ => (false, before),
    };
    let labels: Option<Vec<Label>> = rest
        .split([' ', ','])
        .filter(|w| !w.is_empty())
        .map(label_of)
        .collect();
    match labels {
        Some(labels) if !labels.is_empty() => (
            Some((archive, labels)),
            after.trim_start_matches(['`', '*']).trim(),
        ),
        _ => (None, words),
    }
}

/// Whether an item without a label still has a press on the page: a step
/// for the person's hands (`todo:`), a question they answer, or a choice
/// with the option recommended.
fn acted_on(words: &str, more: &[&str]) -> bool {
    let all = std::iter::once(words).chain(more.iter().copied());
    words.to_ascii_lowercase().starts_with("todo:")
        || all
            .clone()
            .any(|l| l.contains(['?', '\u{ff1f}', '\u{061f}']))
        || all
            .clone()
            .any(|l| l.to_ascii_lowercase().contains("(recommended)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sessions(labels: &[Label]) -> Vec<SessionId> {
        labels
            .iter()
            .filter_map(|l| match l {
                Label::Agent(n) if *n <= 5 => Some(SessionId(format!("a{n}"))),
                Label::Task(n) if *n <= 5 => Some(SessionId(format!("t{n}"))),
                Label::Question(n) if *n <= 5 => Some(SessionId(format!("q{n}"))),
                _ => None,
            })
            .collect()
    }

    fn act(item: u32, sessions: &[&str], archive: bool) -> NeedsAct {
        NeedsAct {
            item,
            sessions: sessions
                .iter()
                .map(|s| SessionId((*s).to_owned()))
                .collect(),
            archive,
        }
    }

    /// The screenshot's status: advice to archive, a task to look at,
    /// questions it points to: each gets its press, its labels gone.
    #[test]
    fn labelled_items_get_their_press_and_lose_their_label() {
        let answer = "Two tasks wait for you.\n\n## Needs you\n\
            1. archive A1 A2: «Fix the story bundle» and «One epics file» are already in 2.x.\n   \
            Keep would bring them in again.\n\
            2. A3: «Polish» has changes for you to look at.\n\
            3. Q1: Which folder should the epics go to?\n\n\
            ## Done\nThree tasks finished.\n";
        let (text, acts) = super::acts(answer, sessions);
        assert_eq!(
            text,
            "Two tasks wait for you.\n\n## Needs you\n\
            1. «Fix the story bundle» and «One epics file» are already in 2.x.\n   \
            Keep would bring them in again.\n\
            2. «Polish» has changes for you to look at.\n\
            3. Which folder should the epics go to?\n\n\
            ## Done\nThree tasks finished.\n"
        );
        assert_eq!(
            acts,
            [
                act(1, &["a1", "a2"], true),
                act(2, &["a3"], false),
                act(3, &["q1"], false)
            ]
        );
    }

    /// The class of the bug: an item that only says something exists
    /// elsewhere has no press, so it leaves Needs you; steps, questions
    /// and choices stay, and the presses count the items that stay.
    #[test]
    fn an_item_with_no_press_leaves_needs_you() {
        let answer = "Status.\n\n## Needs you\n\
            - A task in 2.x waits for your review.\n\
            - todo: Sign in to the store.\n\
            - A2: «Login» asks which screen comes first.\n\
            - Ship on Friday?\n\
            - Pick the icon\n  - Round (recommended)\n  - Square\n\
            ## Still works\nOne task.";
        let (text, acts) = super::acts(answer, sessions);
        assert_eq!(
            text,
            "Status.\n\n- A task in 2.x waits for your review.\n\n## Needs you\n\
            - todo: Sign in to the store.\n\
            - «Login» asks which screen comes first.\n\
            - Ship on Friday?\n\
            - Pick the icon\n  - Round (recommended)\n  - Square\n\
            ## Still works\nOne task."
        );
        assert_eq!(acts, [act(2, &["a2"], false)]);
    }

    /// A label that names nothing now is taken out all the same, and with
    /// nothing left to press the section goes.
    #[test]
    fn labels_never_reach_the_person_and_an_empty_needs_you_goes() {
        let answer = "All quiet.\n\n## Needs you\n- A9: «Gone» waited.\n";
        let (text, acts) = super::acts(answer, sessions);
        assert_eq!(text, "All quiet.\n\n- «Gone» waited.\n");
        assert!(acts.is_empty());
    }

    /// Words with a colon that are no labels, and prose, stay as written.
    #[test]
    fn other_words_stay() {
        for answer in [
            "## Needs you\n- Note: the build is slow?\n",
            "## Needs you\nShip it now?\n",
            "No list here.\n",
        ] {
            assert_eq!(
                super::acts(answer, sessions),
                (answer.to_owned(), Vec::new())
            );
        }
    }
}
