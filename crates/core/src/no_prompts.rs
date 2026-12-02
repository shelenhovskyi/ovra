//! Variables every agent session gets, so that a command an agent runs
//! fails at once instead of waiting for a person at a terminal that is not
//! there (`docs/specs/stuck-commands.md`): `git commit` without a message
//! opened an editor and the agent waited for minutes. Each one only takes
//! a question away from a command, never gives it more reach; an agent can
//! still set its own for one command.

/// Names and values, set on top of whatever the session keeps.
pub const NO_PROMPTS_ENV: [(&str, &str); 9] = [
    // `git commit`, `merge`, `tag -a` without a message: the editor exits
    // at once, so git aborts with "empty commit message" or keeps its own.
    ("GIT_EDITOR", "true"),
    // `git rebase -i`: the list runs as git wrote it.
    ("GIT_SEQUENCE_EDITOR", "true"),
    // No user name or password prompt for a remote.
    ("GIT_TERMINAL_PROMPT", "0"),
    // Git Credential Manager never opens its own prompt.
    ("GCM_INTERACTIVE", "never"),
    // Long output is printed, not paged.
    ("GIT_PAGER", "cat"),
    ("PAGER", "cat"),
    // `gh` fails instead of asking.
    ("GH_PROMPT_DISABLED", "1"),
    // `pip` fails instead of asking.
    ("PIP_NO_INPUT", "1"),
    // `apt` and `dpkg` take their defaults.
    ("DEBIAN_FRONTEND", "noninteractive"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_name_is_set_once_and_none_carries_a_secret() {
        let mut names: Vec<&str> = NO_PROMPTS_ENV.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), NO_PROMPTS_ENV.len());
        for (name, _) in NO_PROMPTS_ENV {
            for word in ["TOKEN", "KEY", "SECRET", "PASS", "AUTH"] {
                assert!(!name.contains(word), "{name}");
            }
        }
    }
}
