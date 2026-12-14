//! Task names: Claude Code names only the sessions it runs in a terminal,
//! so a task's title starts as the first sentence of its first message
//! (`requests::task_title`). As the first turn starts, Ovra asks the
//! computer's own model (`crate::ondevice`), or else the agent once, on its
//! smallest model and without tools, for a name of two to six words. A name the person gave
//! (`agents.rename`) is never replaced, before or after.

use super::requests::title;
use crate::Core;
use crate::protocol::agents::{AgentModel, AgentsEvent, SessionId, TASK_KINDS};
use crate::protocol::levels::Level;
use crate::services::NameAsk;

/// What the agent is told; the kinds and the person's request follow it.
const PROMPT: &str = "Name the task that starts with the request below, for a list of tasks: \
two to six words, in the language the request is written in, naming its goal itself \
(\"Fix the Safari export button\"), never words that only answer, correct or point back \
(\"Do both\", \"Yes\", \"Only the name, as asked\"). \
Reply with the name alone on the first line, without quotes or a full stop. \
On the second line reply with the one English word from this list that best says what kind of work it is: \
\"bug\" for a fix of something broken, \"improve\" for making something that exists better or simpler, \
\"review\" for looking over work done, \"settings\" for turning something on or off, \
\"design\" for how it looks; \"feature\" only for something new (\"other\" if none fits):";

/// What the computer's own model is told. It gets no example name: a small
/// model given one hands the example back for every request (seen on a
/// Mac, 2026-12-10); its kind is held to `TASK_KINDS` by guided generation.
const ON_DEVICE: &str = "You name tasks for a list of tasks. \
Name the task that the person's request starts: two to six words that say its goal \
and keep the names of the things it names, \
in the language the request is written in. \
Never only answer, correct or point back at earlier words. \
Then pick the kind of work it is.";

/// Under the request, when its Coordinator said what the task does.
const ABOUT: &str = "The request leans on earlier words. \
What the project's Coordinator says the task does, to name it by:";

/// How much of the request goes with it.
const MAX_ASK: usize = 4000;

/// As a turn of `session` starts or ends: names it if it has no name yet.
pub(super) fn name_once(core: &Core, session: &SessionId) {
    let Ok(Some((mut spec, ask, about))) = core.sessions().find(session, |s| s.wants_name()) else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let cut = ask
        .char_indices()
        .nth(MAX_ASK)
        .map_or(ask.as_str(), |(at, _)| &ask[..at]);
    // The language of both: a two-word reply says little about it.
    let words = format!("{cut}\n{}", about.as_deref().unwrap_or_default());
    let about = about.map_or_else(String::new, |about| {
        format!("\n\n{ABOUT}\n<about>\n{about}\n</about>")
    });
    let in_english = if english(&words) {
        "\nThe request is in English: name it in English."
    } else {
        ""
    };
    let here = NameAsk {
        instructions: format!("{ON_DEVICE}{in_english}{}", in_ukrainian(&words)),
        prompt: format!("<request>\n{cut}\n</request>{about}"),
        kinds: TASK_KINDS.iter().map(|k| (*k).to_owned()).collect(),
    };
    spec.prompt = format!(
        "{PROMPT} {}{in_english}\n\n<request>\n{cut}\n</request>{about}",
        TASK_KINDS.join(", "),
    );
    spec.level = Level {
        model: Some(AgentModel::Haiku),
        ..Level::default()
    };
    spec.resume = None;
    // Only the request: no tools, no servers, nothing to write.
    spec.tools = None;
    spec.servers.clear();
    spec.images.clear();
    spec.add_dirs.clear();
    spec.sandbox.work_dir_read_only = true;
    spec.sandbox.write.clear();
    spec.sandbox.more_work_dirs.clear();
    spec.sandbox.forward.clear();
    spec.sandbox.expose.clear();
    let (core, session) = (core.downgrade(), session.clone());
    runtime.spawn(async move {
        let Some(asked) = core.upgrade() else { return };
        // The computer's own model first, where it has one: free and
        // offline. A name that would be dropped below, or that swaps the
        // person's words for others, asks Claude instead.
        let here = crate::ondevice::name(&asked, here)
            .await
            .map(|named| format!("{}\n{}", named.name, named.kind))
            .filter(|answer| {
                let name = cleaned(answer);
                !name.is_empty()
                    && same_language(&words, &name)
                    && short(&name)
                    && keeps_words(&words, &name)
            });
        let answer = match here {
            Some(answer) => Ok(answer),
            None => asked.agents_ctx().runtime.ask_once(spec).await,
        };
        drop(asked);
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => {
                tracing::warn!(session = %session.0, "the agent could not name the task: {}", e.message);
                return;
            }
        };
        // A name in another language or script than the request, or a
        // sentence instead of a name, keeps the first-sentence title (a small
        // model sometimes translates, or talks about the naming request).
        let name = Some(cleaned(&answer))
            .filter(|name| same_language(&words, name) && short(name))
            .unwrap_or_default();
        let kind = super::kind_words::kind(kind_of(&answer), &[&name, &title(&ask)]);
        let Some(core) = core.upgrade() else { return };
        let Ok((named, kinded)) = core
            .sessions()
            .find(&session, |s| s.suggested(name.clone(), kind.to_owned()))
        else {
            return;
        };
        if named {
            crate::orchestration::branch_name::named(&core, &session, &name);
            core.sink().emit(AgentsEvent::Renamed {
                session: session.clone(),
                title: name,
            });
        }
        if kinded {
            core.sink().emit(AgentsEvent::Kind {
                session,
                kind: kind.to_owned(),
            });
        }
    });
}

/// The computer's model names a Ukrainian request in English, or in
/// Russian when asked for the request's own language; named outright, the
/// language holds (seen on a Mac, 2026-12-10).
fn in_ukrainian(words: &str) -> &'static str {
    if words
        .chars()
        .any(|c| UKRAINIAN_ONLY.contains(&c.to_lowercase().next().unwrap_or(c)))
    {
        "\nThe request is in Ukrainian: name it in Ukrainian."
    } else {
        ""
    }
}

/// Letters only Ukrainian writes (and Russian does not), and the reverse.
const UKRAINIAN_ONLY: [char; 4] = ['\u{456}', '\u{457}', '\u{454}', '\u{491}'];
const RUSSIAN_ONLY: [char; 4] = ['\u{44b}', '\u{44d}', '\u{44a}', '\u{451}'];

/// Small words that mark a text as English.
const ENGLISH_WORDS: [&str; 12] = [
    "the", "and", "to", "a", "in", "of", "it", "is", "for", "with", "my", "this",
];

/// Whether `text` reads as English: Latin letters only, and some of its
/// words are the commonest English ones.
fn english(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() || letters.iter().any(|c| !c.is_ascii()) {
        return false;
    }
    let words: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let common = words
        .iter()
        .filter(|w| ENGLISH_WORDS.contains(&w.as_str()))
        .count();
    common * 12 >= words.len() && common > 0
}

/// Whether a suggested `name` keeps the language of the request `ask`: an
/// English request gets a Latin name, a Cyrillic one a Cyrillic name, and a
/// Ukrainian request never a name with letters only Russian has.
fn same_language(ask: &str, name: &str) -> bool {
    let cyrillic = |c: &char| ('\u{400}'..='\u{4ff}').contains(c);
    let latin = |c: &char| c.is_ascii_alphabetic();
    let ask_cyrillic = ask.chars().filter(cyrillic).count();
    let ask_latin = ask.chars().filter(latin).count();
    let name_cyrillic = name.chars().filter(cyrillic).count();
    let name_latin = name.chars().filter(latin).count();
    if name_cyrillic > name_latin && ask_cyrillic * 2 < ask_latin {
        return false;
    }
    if name_latin > name_cyrillic && ask_latin * 2 < ask_cyrillic {
        return false;
    }
    if english(ask)
        && !name
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_ascii())
    {
        return false;
    }
    let ukrainian = ask.chars().any(|c| UKRAINIAN_ONLY.contains(&c));
    !(ukrainian
        && name
            .chars()
            .any(|c| RUSSIAN_ONLY.contains(&c.to_lowercase().next().unwrap_or(c))))
}

/// Letters two words must share at their start to count as one word in
/// another form ("fixes", "fixed"; Ukrainian endings change more).
const STEM: usize = 5;

/// Whether every long word of `name` is a word of the request `words`, in
/// any form. The computer's small model rewrites words it does not know
/// into ones it does: "sort out the edits yourself", in Ukrainian,
/// became a misspelt "sort out the rules", a task
/// about something else (owner, 2026-12-14). Claude's names may say the
/// goal in their own words; this model's may not.
fn keeps_words(words: &str, name: &str) -> bool {
    let stems = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= STEM)
            .map(|w| w.to_lowercase().chars().take(STEM).collect())
            .collect()
    };
    let asked = stems(words);
    stems(name).iter().all(|stem| asked.contains(stem))
}

/// Words a name may have: two to six asked, a little room for "and".
const MAX_NAME_WORDS: usize = 8;

/// Whether `name` is a name and not a sentence about one.
fn short(name: &str) -> bool {
    !name.contains(": ") && name.split_whitespace().count() <= MAX_NAME_WORDS
}

/// The kind on the answer's second line, "other" for a word not in `TASK_KINDS`.
fn kind_of(answer: &str) -> &'static str {
    let word = answer
        .lines()
        .filter(|l| !l.trim().is_empty())
        .nth(1)
        .unwrap_or("");
    let word = word
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    TASK_KINDS
        .iter()
        .find(|k| **k == word)
        .copied()
        .unwrap_or("other")
}

/// The answer's first line, without quotes or a full stop.
fn cleaned(answer: &str) -> String {
    let name = title(answer);
    let name = name.trim_matches(|c: char| matches!(c, '"' | '\'' | '«' | '»' | '“' | '”' | '`'));
    name.trim_end_matches(['.', '。']).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::{cleaned, english, keeps_words, kind_of, same_language, short};

    #[test]
    fn a_name_from_the_computers_model_keeps_the_persons_words() {
        // "sort out the edits yourself" -> "sort out the rules" (owner, 2026-12-14).
        let ask = "\u{440}\u{43e}\u{437}\u{431}\u{435}\u{440}\u{438}\u{441}\u{44c} \u{441}\u{430}\u{43c} \u{456}\u{437} \u{43f}\u{440}\u{430}\u{432}\u{43a}\u{430}\u{43c}\u{438}";
        let rules = "\u{440}\u{43e}\u{437}\u{431}\u{435}\u{440}\u{456}\u{441}\u{44f} \u{437} \u{43f}\u{440}\u{430}\u{432}\u{438}\u{43b}\u{430}\u{43c}\u{438}";
        assert!(!keeps_words(ask, rules));
        // The same words in another form stay the person's words.
        let edits = "\u{440}\u{43e}\u{437}\u{431}\u{435}\u{440}\u{438}\u{441}\u{44c} \u{456}\u{437} \u{43f}\u{440}\u{430}\u{432}\u{43a}\u{438}";
        assert!(keeps_words(ask, edits));
        assert!(keeps_words(
            "Fix the Safari export button, it does nothing",
            "Fix Safari export button"
        ));
        assert!(!keeps_words(
            "Fix the Safari export button",
            "Repair Safari download"
        ));
    }

    #[test]
    fn a_name_keeps_the_language_of_the_request() {
        let ask = "Here is the sprint spec. Do all 8 tasks.";
        assert!(english(ask));
        assert!(same_language(ask, "Sprint 48 tasks"));
        // Russian and German names for an English request (seen with Haiku).
        assert!(!same_language(
            ask,
            "\u{412}\u{44b}\u{43f}\u{43e}\u{43b}\u{43d}\u{438}\u{442}\u{44c} 8 \u{437}\u{430}\u{434}\u{430}\u{447}"
        ));
        assert!(!same_language(ask, "Tests f\u{fc}r Bestellung"));
        // Ukrainian request: a Ukrainian name, never one with letters only Russian has.
        let ua = "\u{414}\u{43e}\u{434}\u{430}\u{439} \u{442}\u{435}\u{441}\u{442}\u{438} \u{456} \u{43f}\u{435}\u{440}\u{435}\u{432}\u{456}\u{440}";
        assert!(!english(ua));
        assert!(same_language(
            ua,
            "\u{422}\u{435}\u{441}\u{442}\u{438} \u{434}\u{43b}\u{44f} \u{437}\u{430}\u{43c}\u{43e}\u{432}\u{43b}\u{435}\u{43d}\u{44c}"
        ));
        assert!(!same_language(ua, "\u{422}\u{435}\u{441}\u{442}\u{44b}"));
        assert!(!same_language(ua, "Order tests"));
    }

    #[test]
    fn a_sentence_about_the_naming_is_not_a_name() {
        assert!(short("Add 2.4.0 What's New"));
        assert!(!short(
            "Name line: the task-naming request is what I'm answering here, not the release work"
        ));
        assert!(!short(
            "I will name this task after the release work you asked for today"
        ));
    }

    #[test]
    fn the_kind_is_the_second_line_when_it_is_one_of_the_list() {
        assert_eq!(kind_of("Fix the login page\nbug"), "bug");
        assert_eq!(kind_of("Fix the login page\n\n  \"Tests.\""), "tests");
        assert_eq!(kind_of("Fix the login page\nsomething"), "other");
        assert_eq!(kind_of("Fix the login page"), "other");
    }

    #[test]
    fn a_name_is_one_line_without_quotes_or_a_full_stop() {
        assert_eq!(
            cleaned("\"Fix the login page.\"\nmore"),
            "Fix the login page"
        );
        assert_eq!(cleaned("  Add dark mode  "), "Add dark mode");
        assert_eq!(cleaned("\n\n"), "");
    }
}
