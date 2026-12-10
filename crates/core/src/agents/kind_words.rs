//! A task's kind from the words of its name, in English and Ukrainian: the
//! small naming model calls nearly every task a "feature", even "Fix both
//! Redo bugs". When it answers one of the catch-all kinds (`LOOSE`), a kind
//! the name's own words say wins; any other answer stands.

/// Kinds the naming model falls back on when it does not look closer.
const LOOSE: [&str; 4] = ["feature", "other", "code", "idea"];

/// Word starts that say a kind, checked in this order: the first kind with a
/// word in the text wins. Each matches at the start of a word, lower case.
const WORDS: &[(&str, &[&str])] = &[
    (
        "bug",
        &[
            "fix",
            "bug",
            "debug",
            "broken",
            "crash",
            "error",
            "regression",
            "doesn't work",
            "does not work",
            "\u{432}\u{438}\u{43f}\u{440}\u{430}\u{432}",
            "\u{431}\u{430}\u{433}",
            "\u{43f}\u{43e}\u{43c}\u{438}\u{43b}\u{43a}",
            "\u{437}\u{43b}\u{430}\u{43c}\u{430}\u{43d}",
            "\u{43a}\u{440}\u{430}\u{448}",
            "\u{43f}\u{430}\u{434}\u{430}\u{454}",
            "\u{43d}\u{435} \u{43f}\u{440}\u{430}\u{446}\u{44e}\u{454}",
            "\u{43f}\u{43e}\u{43b}\u{430}\u{433}\u{43e}\u{434}",
        ],
    ),
    (
        "review",
        &[
            "review",
            "look over",
            "look through",
            "audit",
            "\u{43f}\u{435}\u{440}\u{435}\u{433}\u{43b}\u{44f}\u{43d}",
            "\u{43f}\u{435}\u{440}\u{435}\u{433}\u{43b}\u{44f}\u{434}",
            "\u{43e}\u{433}\u{43b}\u{44f}\u{434}",
            "\u{440}\u{435}\u{432}\u{2bc}\u{44e}",
            "\u{440}\u{435}\u{432}'\u{44e}",
            "\u{440}\u{435}\u{432}\u{44e}",
            "\u{430}\u{443}\u{434}\u{438}\u{442}",
            "\u{43f}\u{435}\u{440}\u{435}\u{432}\u{456}\u{440}",
        ],
    ),
    (
        "research",
        &[
            "research",
            "investigate",
            "find out",
            "explore",
            "\u{434}\u{43e}\u{441}\u{43b}\u{456}\u{434}",
            "\u{437}'\u{44f}\u{441}\u{443}",
            "\u{437}\u{2bc}\u{44f}\u{441}\u{443}",
            "\u{440}\u{43e}\u{437}\u{456}\u{431}\u{440}\u{430}\u{442}",
            "\u{432}\u{438}\u{432}\u{447}\u{438}",
            "\u{432}\u{438}\u{432}\u{447}\u{438}\u{442}\u{438}",
            "\u{437}\u{43d}\u{430}\u{439}\u{434}\u{438} \u{447}\u{43e}\u{43c}\u{443}",
            "\u{437}\u{43d}\u{430}\u{439}\u{442}\u{438} \u{447}\u{43e}\u{43c}\u{443}",
        ],
    ),
    (
        "remove",
        &[
            "remove",
            "delete",
            "drop ",
            "\u{432}\u{438}\u{434}\u{430}\u{43b}\u{438}",
            "\u{432}\u{438}\u{434}\u{430}\u{43b}\u{438}\u{442}",
            "\u{43f}\u{440}\u{438}\u{431}\u{440}\u{430}",
            "\u{43f}\u{440}\u{438}\u{431}\u{435}\u{440}",
        ],
    ),
    (
        "settings",
        &[
            "enable",
            "disable",
            "turn on",
            "turn off",
            "feature flag",
            "toggle",
            "setting",
            "\u{443}\u{432}\u{456}\u{43c}\u{43a}\u{43d}",
            "\u{432}\u{438}\u{43c}\u{43a}\u{43d}",
            "\u{432}\u{43c}\u{438}\u{43a}\u{43d}",
            "\u{432}\u{438}\u{43c}\u{438}\u{43a}\u{43d}",
            "\u{432}\u{456}\u{434}\u{43a}\u{440}\u{438}\u{442}\u{438} ",
            "\u{432}\u{456}\u{434}\u{43a}\u{440}\u{438}\u{439} ",
            "\u{437}\u{430}\u{43a}\u{440}\u{438}\u{442}\u{438} \u{434}\u{43e}\u{441}\u{442}\u{443}\u{43f}",
            "\u{43d}\u{430}\u{43b}\u{430}\u{448}\u{442}\u{443}\u{432}\u{430}\u{43d}",
            "\u{43f}\u{440}\u{430}\u{43f}\u{43e}\u{440}",
        ],
    ),
    (
        "design",
        &[
            "icon",
            "design",
            "mockup",
            "layout",
            "redesign",
            "\u{456}\u{43a}\u{43e}\u{43d}\u{43a}",
            "\u{456}\u{43a}\u{43e}\u{43d}\u{43e}\u{43a}",
            "\u{434}\u{438}\u{437}\u{430}\u{439}\u{43d}",
            "\u{43c}\u{430}\u{43a}\u{435}\u{442}",
            "\u{432}\u{438}\u{433}\u{43b}\u{44f}\u{434}",
            "\u{440}\u{435}\u{434}\u{438}\u{437}\u{430}\u{439}\u{43d}",
        ],
    ),
    ("tests", &["test", "\u{442}\u{435}\u{441}\u{442}"]),
    (
        "docs",
        &[
            "docs",
            "documentation",
            "readme",
            "\u{434}\u{43e}\u{43a}\u{443}\u{43c}\u{435}\u{43d}\u{442}\u{430}\u{446}",
        ],
    ),
    (
        "speed",
        &[
            "faster",
            "speed up",
            "slow",
            "performance",
            "\u{448}\u{432}\u{438}\u{434}\u{448}",
            "\u{43f}\u{440}\u{438}\u{448}\u{432}\u{438}\u{434}",
            "\u{43f}\u{43e}\u{432}\u{456}\u{43b}\u{44c}\u{43d}",
        ],
    ),
    (
        "refactor",
        &[
            "refactor",
            "\u{440}\u{435}\u{444}\u{430}\u{43a}\u{442}\u{43e}\u{440}",
        ],
    ),
    (
        "improve",
        &[
            "improve",
            "simpler",
            "simplify",
            "clearer",
            "better",
            "polish",
            "tidy up",
            "\u{43f}\u{43e}\u{43a}\u{440}\u{430}\u{449}",
            "\u{43f}\u{43e}\u{43b}\u{456}\u{43f}\u{448}",
            "\u{43f}\u{440}\u{43e}\u{441}\u{442}\u{456}\u{448}",
            "\u{441}\u{43f}\u{440}\u{43e}\u{441}\u{442}",
            "\u{437}\u{440}\u{43e}\u{437}\u{443}\u{43c}\u{456}\u{43b}\u{456}\u{448}",
            "\u{437}\u{440}\u{443}\u{447}\u{43d}\u{456}\u{448}",
            "\u{43a}\u{440}\u{430}\u{449}\u{435}",
            "\u{43a}\u{440}\u{430}\u{449}",
        ],
    ),
];

/// The kind: the model's `answer` unless it is a catch-all and `texts` (the
/// name first) say another.
pub(super) fn kind(answer: &'static str, texts: &[&str]) -> &'static str {
    if !LOOSE.contains(&answer) {
        return answer;
    }
    texts.iter().find_map(|t| said(t)).unwrap_or(answer)
}

/// The first kind of `WORDS` a word of `text` says.
fn said(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    WORDS
        .iter()
        .find(|(_, starts)| starts.iter().any(|s| starts_a_word(&text, s)))
        .map(|(kind, _)| *kind)
}

/// Whether `start` begins a word somewhere in `text`.
fn starts_a_word(text: &str, start: &str) -> bool {
    text.match_indices(start).any(|(at, _)| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use super::kind;

    #[test]
    fn the_names_words_say_the_kind_when_the_model_says_feature() {
        // The owner's list, 2026-12-10: all five were "feature".
        let named = |name: &str| kind("feature", &[name]);
        assert_eq!(
            named(
                "\u{412}\u{438}\u{43f}\u{440}\u{430}\u{432}\u{438}\u{442}\u{44c} \u{43e}\u{431}\u{438}\u{434}\u{432}\u{430} \u{431}\u{430}\u{433}\u{438} Redo \u{443} \u{441}\u{442}\u{443}\u{434}\u{456}\u{457}"
            ),
            "bug"
        );
        assert_eq!(
            named(
                "\u{41f}\u{435}\u{440}\u{435}\u{433}\u{43b}\u{44f}\u{43d}\u{443}\u{442}\u{438} \u{441}\u{44c}\u{43e}\u{433}\u{43e}\u{434}\u{43d}\u{456}\u{448}\u{43d}\u{456} \u{43a}\u{43e}\u{43c}\u{456}\u{442}\u{438} \u{432} spark-docs"
            ),
            "review"
        );
        assert_eq!(
            named(
                "\u{412}\u{456}\u{434}\u{43a}\u{440}\u{438}\u{442}\u{438} Create flow \u{443} Demo-\u{437}\u{431}\u{456}\u{440}\u{43a}\u{430}\u{445}"
            ),
            "settings"
        );
        assert_eq!(
            named(
                "\u{41b}\u{438}\u{448}\u{430}\u{442}\u{438} \u{432}\u{456}\u{434}\u{43f}\u{43e}\u{432}\u{456}\u{434}\u{456} \u{43c}\u{435}\u{43d}\u{435}\u{434}\u{436}\u{435}\u{440}\u{443} \u{43f}\u{440}\u{43e}\u{441}\u{442}\u{456}\u{448}\u{438}\u{43c}\u{438}"
            ),
            "improve"
        );
        assert_eq!(
            named(
                "\u{406}\u{43a}\u{43e}\u{43d}\u{43a}\u{438} \u{43d}\u{430} \u{43e}\u{440}\u{431}\u{430}\u{445} \u{43e}\u{43d}\u{431}\u{43e}\u{440}\u{434}\u{438}\u{43d}\u{433}\u{443} \u{437}\u{430} 06"
            ),
            "design"
        );
        assert_eq!(named("Fix the Safari export button"), "bug");
        assert_eq!(named("Add dark mode"), "feature");
    }

    #[test]
    fn a_closer_answer_of_the_model_stands() {
        assert_eq!(kind("docs", &["Fix typos in the README"]), "docs");
        assert_eq!(
            kind(
                "tests",
                &[
                    "\u{412}\u{438}\u{43f}\u{440}\u{430}\u{432}\u{438}\u{442}\u{438} \u{442}\u{435}\u{441}\u{442}\u{438}"
                ]
            ),
            "tests"
        );
    }

    #[test]
    fn the_request_speaks_when_the_name_says_nothing() {
        assert_eq!(
            kind(
                "other",
                &[
                    "Redo \u{443} \u{441}\u{442}\u{443}\u{434}\u{456}\u{457}",
                    "\u{422}\u{430}\u{43c} \u{43f}\u{430}\u{434}\u{430}\u{454} \u{43a}\u{43d}\u{43e}\u{43f}\u{43a}\u{430} Redo"
                ]
            ),
            "bug"
        );
        // Inside a word is not a word: "prefix" is no fix.
        assert_eq!(kind("feature", &["Add a prefix option"]), "feature");
    }
}
