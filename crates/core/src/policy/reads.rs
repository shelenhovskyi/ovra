//! Commands that only read inside the work dir
//! (`docs/specs/unsandboxed-rules.md`): quiet mode allows them as it allows
//! a `Read`, so `grep -n x src | head` does not ask.
//!
//! The check is a small shell reader, not a shell: anything it does not
//! understand is not a read. Relative paths are taken from the session's
//! folder, where the agent's shell starts and where Claude puts it back
//! when it leaves its folders.

use std::path::Path;

/// Programs that read and print, by bare name.
const READERS: [&str; 31] = [
    "cd", "cat", "head", "tail", "wc", "ls", "pwd", "echo", "file", "stat", "du", "tree", "which",
    "basename", "dirname", "realpath", "readlink", "cut", "tr", "nl", "sort", "diff", "cmp",
    "grep", "egrep", "fgrep", "rg", "find", "sed", "git", "true",
];

/// Options that write a file or run a program, by program; an option
/// matches itself and the same option with a value (`--output=x`, `-ox`).
fn refused_options(program: &str) -> &'static [&'static str] {
    match program {
        "find" => &[
            "-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprint0", "-fprintf",
            "-fls",
        ],
        "sort" => &["-o", "--output", "--compress-program"],
        "tree" => &["-o"],
        "file" => &["-C", "--compile"],
        "rg" => &[
            "--pre",
            "--pre-glob",
            "-z",
            "--search-zip",
            "--hostname-bin",
        ],
        "git" => &[
            "--output",
            "-O",
            "--open-files-in-pager",
            "--ext-diff",
            "-c",
        ],
        _ => &[],
    }
}

/// Whether `command` only reads inside `work_dir`.
pub(crate) fn only_reads(work_dir: &Path, command: &str) -> bool {
    let Some(parts) = parts(command) else {
        return false;
    };
    !parts.is_empty() && parts.iter().all(|words| part_reads(work_dir, words))
}

/// The command's parts (split at `;`, `&&`, `||`, `|` and new lines) as
/// words with quotes taken off, or `None` for syntax this reader does not
/// follow. `$PWD` becomes `.`; the redirections that throw output away
/// are dropped.
fn parts(command: &str) -> Option<Vec<Vec<String>>> {
    let mut parts = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    // A word has started (`""` is a word).
    let mut started = false;
    let mut chars = command.chars().peekable();
    let end_word = |words: &mut Vec<String>, word: &mut String, started: &mut bool| {
        if *started {
            words.push(std::mem::take(word));
            *started = false;
        }
    };
    let end_part = |parts: &mut Vec<Vec<String>>, words: &mut Vec<String>| {
        if !words.is_empty() {
            parts.push(std::mem::take(words));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => end_word(&mut words, &mut word, &mut started),
            '\n' | ';' => {
                end_word(&mut words, &mut word, &mut started);
                end_part(&mut parts, &mut words);
            }
            '|' => {
                chars.next_if_eq(&'|');
                end_word(&mut words, &mut word, &mut started);
                end_part(&mut parts, &mut words);
            }
            '&' => {
                // `&&` only: a lone `&` runs something in the background.
                chars.next_if_eq(&'&')?;
                end_word(&mut words, &mut word, &mut started);
                end_part(&mut parts, &mut words);
            }
            '>' => {
                // `>/dev/null`, `2>/dev/null` and `2>&1`, nothing else.
                let fd = std::mem::take(&mut word);
                if !(fd.is_empty() || fd == "2") || (started && fd.is_empty()) {
                    return None;
                }
                started = false;
                if chars.next_if_eq(&'&').is_some() {
                    (fd == "2" && chars.next_if_eq(&'1').is_some()).then_some(())?;
                } else {
                    while chars.next_if(|c| *c == ' ' || *c == '\t').is_some() {}
                    let target: String =
                        std::iter::from_fn(|| chars.next_if(|c| !" \t\n;|&<>".contains(*c)))
                            .collect();
                    (target == "/dev/null").then_some(())?;
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('$' | '`' | '"' | '\\') => word.push(c),
                            '\n' => {}
                            c => {
                                word.push('\\');
                                word.push(c);
                            }
                        },
                        '$' => pwd(&mut chars, &mut word)?,
                        '`' => return None,
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                started = true;
                match chars.next()? {
                    '\n' => {}
                    c => word.push(c),
                }
            }
            '$' => {
                started = true;
                pwd(&mut chars, &mut word)?;
            }
            // Substitutions, input, subshells, braces, comments: not
            // followed.
            '<' | '`' | '(' | ')' | '{' | '}' => return None,
            '#' if !started => return None,
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    end_word(&mut words, &mut word, &mut started);
    end_part(&mut parts, &mut words);
    Some(parts)
}

/// After a `$`: `PWD` or `{PWD}` becomes `.`; any other variable is `None`.
fn pwd(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, word: &mut String) -> Option<()> {
    let braced = chars.next_if_eq(&'{').is_some();
    let name: String =
        std::iter::from_fn(|| chars.next_if(|c| c.is_ascii_alphanumeric() || *c == '_')).collect();
    if name != "PWD" || (braced && chars.next_if_eq(&'}').is_none()) {
        return None;
    }
    word.push('.');
    Some(())
}

/// Whether one part of a command only reads inside `work_dir`.
fn part_reads(work_dir: &Path, words: &[String]) -> bool {
    let Some((program, args)) = words.split_first() else {
        return false;
    };
    // By bare name: a program at a path may be one the agent wrote.
    if !READERS.contains(&program.as_str()) {
        return false;
    }
    let refused = refused_options(program);
    let refuses = |arg: &String| {
        refused.iter().any(|option| {
            arg == option
                || arg.starts_with(&format!("{option}="))
                // `-ox`: a short option with its value attached.
                || (option.len() == 2 && !option.starts_with("--") && arg.starts_with(option))
        })
    };
    if args.iter().any(refuses) {
        return false;
    }
    let fits = match program.as_str() {
        // To a folder inside only: a bare `cd` goes home.
        "cd" => args.len() == 1,
        "sed" => sed_prints(args),
        "git" => git_reads(args),
        _ => true,
    };
    fits && args.iter().all(|arg| arg_inside(work_dir, arg))
}

/// Whether `sed`'s arguments only print lines: `-n`, `-E`, `-r` and
/// scripts of the form `N`, `N,M` or `$` followed by `p`, or `Nq`.
fn sed_prints(args: &[String]) -> bool {
    let mut scripts = Vec::new();
    let mut files = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-n" | "-E" | "-r" | "--quiet" | "--silent" | "-nE" | "-En" | "-nr" | "-rn" => {}
            "-e" => match iter.next() {
                Some(script) => scripts.push(script),
                None => return false,
            },
            a if a.starts_with('-') => match a.strip_prefix("--expression=") {
                Some(_) => scripts.push(arg),
                None => return false,
            },
            _ => files.push(arg),
        }
    }
    if scripts.is_empty() {
        if files.is_empty() {
            return false;
        }
        scripts.push(files.remove(0));
    }
    scripts.iter().all(|s| {
        let s = s.strip_prefix("--expression=").unwrap_or(s);
        let address =
            |a: &str| a == "$" || (!a.is_empty() && a.bytes().all(|b| b.is_ascii_digit()));
        if let Some(range) = s.strip_suffix('p') {
            let mut ends = range.split(',');
            let first = ends.next().is_some_and(address);
            let rest: Vec<&str> = ends.collect();
            first && rest.len() <= 1 && rest.iter().all(|a| address(a))
        } else {
            s.strip_suffix('q')
                .is_some_and(|a| a.bytes().all(|b| b.is_ascii_digit()) && !a.is_empty())
        }
    })
}

/// Whether `git`'s arguments run a reading subcommand, with only
/// `--no-pager` or `-P` before it. `help` may open a browser.
fn git_reads(args: &[String]) -> bool {
    let sub = args.iter().find(|a| *a != "--no-pager" && *a != "-P");
    sub.is_some_and(|sub| sub != "help" && super::quiet::GIT_READS.contains(&sub.as_str()))
}

/// Whether every path an argument may name stays inside `work_dir` and
/// names nothing kept out of agents' reach.
fn arg_inside(work_dir: &Path, arg: &str) -> bool {
    arg.split('=').all(|part| {
        // `-f/etc/x`: what follows a short option's letters may be a path.
        let part = match part.strip_prefix('-') {
            Some(rest) => rest
                .trim_start_matches('-')
                .trim_start_matches(|c: char| c.is_ascii_alphabetic()),
            None => part,
        };
        path_inside(work_dir, part)
    })
}

fn path_inside(work_dir: &Path, part: &str) -> bool {
    if part.is_empty() {
        return true;
    }
    // The home folder (`~` starts a word or follows `=`), a drive, a
    // Windows share: outside, or unknown.
    if part.starts_with('~') || part.starts_with('\\') || part.as_bytes().get(1) == Some(&b':') {
        return false;
    }
    let reaches = part.starts_with('/') || part.contains("..");
    let relative = if reaches {
        // A glob there may match folders beside the work dir.
        if part.contains(['*', '?', '[']) {
            return false;
        }
        match super::inside(work_dir, &Path::new(part).join("x")) {
            Some(below) => below.strip_suffix('x').unwrap_or_default().to_owned(),
            None => return false,
        }
    } else {
        part.strip_prefix("./").unwrap_or(part).to_owned()
    };
    !super::quiet::kept_out(&relative)
}

#[cfg(test)]
mod tests;
