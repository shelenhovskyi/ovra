//! Commands that only read inside the work dir
//! (`docs/specs/unsandboxed-rules.md`): quiet mode allows them as it allows
//! a `Read`, so `grep -n x src | head` does not ask.
//!
//! The check is a small shell reader, not a shell: anything it does not
//! understand is not a read. Each program takes only the options listed
//! here, spelled out in full (GNU and git accept shortened long options,
//! so a refusal list would miss `--compress-prog`). Relative paths are
//! taken from the session's folder, where the agent's shell starts and
//! where Claude puts it back when it leaves its folders; `cd` may only
//! name that folder.

use std::path::Path;

/// The options a program takes: single letters that take no value, single
/// letters that take one (attached, `-A5`, or the next word), long options
/// without and with a value (`--x=v` or `--x v`), and whether `-NUM` is a
/// count.
struct Options {
    flags: &'static str,
    valued: &'static str,
    long: &'static [&'static str],
    long_valued: &'static [&'static str],
    count: bool,
}

const fn opts(flags: &'static str, valued: &'static str) -> Options {
    Options {
        flags,
        valued,
        long: &[],
        long_valued: &[],
        count: false,
    }
}

/// The programs that read and print, by bare name, with what they take.
/// `sed`, `git` and `find` have checks of their own.
fn options(program: &str) -> Option<Options> {
    Some(match program {
        "cat" => opts("nbAvEsT", ""),
        "head" | "tail" => Options {
            count: true,
            ..opts("qv", "nc")
        },
        "wc" => opts("lwcmL", ""),
        "ls" => opts("lahrtRS1dFinogpQG", ""),
        "pwd" | "true" | "basename" | "dirname" => opts("", ""),
        "echo" => opts("neE", ""),
        "file" => opts("biL", ""),
        "stat" => opts("L", ""),
        "du" => opts("shack", "d"),
        "tree" => opts("adf", "LI"),
        "which" => opts("a", ""),
        "realpath" | "readlink" => opts("fem", ""),
        "cut" => opts("s", "dfcb"),
        "tr" => opts("dsc", ""),
        "nl" => opts("", "b"),
        "sort" => opts("nruhVfbs", "kt"),
        // No `diff`: two folders print files no path names (`diff -N . src`).
        "cmp" => opts("sl", ""),
        "grep" | "egrep" | "fgrep" => Options {
            long: &["--color", "--line-number", "--recursive", "--ignore-case"],
            long_valued: &["--include", "--exclude", "--exclude-dir", "--color"],
            count: true,
            ..opts("rniIlLcvwxoqsEFHha", "emABC")
        },
        "rg" => Options {
            long: &[
                "--hidden",
                "--files",
                "--count",
                "--no-heading",
                "--line-number",
            ],
            long_valued: &["--type", "--glob"],
            ..opts("niIlcvwxoqsFHu", "tgemABC")
        },
        "cd" | "sed" | "git" | "find" => opts("", ""),
        _ => return None,
    })
}

/// `find`'s tests that only look, and whether each takes a value. No
/// actions but `-print`; no `-L` or `-H`, which follow links.
const FIND_TESTS: [(&str, bool); 15] = [
    ("-name", true),
    ("-iname", true),
    ("-path", true),
    ("-ipath", true),
    ("-type", true),
    ("-maxdepth", true),
    ("-mindepth", true),
    ("-size", true),
    ("-mtime", true),
    ("-empty", false),
    ("-print", false),
    ("-not", false),
    ("-o", false),
    ("-a", false),
    ("-prune", false),
];

/// Long options git must never see, in any shortened form: they write a
/// file, run a program or print files no path names.
const GIT_REFUSED: [&str; 6] = [
    // Diffs whole folders, untracked and ignored files too.
    "--no-index",
    "--output",
    "--open-files-in-pager",
    "--ext-diff",
    "--textconv",
    "--exec",
];

/// Whether `command` only reads inside `work_dir`.
#[cfg(test)]
pub(crate) fn only_reads(work_dir: &Path, command: &str) -> bool {
    read_paths(work_dir, command).is_some()
}

/// One path a reading command may reach, relative to the work dir as
/// written; `operand` when the shell may expand it: every word but the
/// value of a `--name=value` option, which stays an option however the
/// shell expands it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReadPath {
    pub(crate) path: String,
    pub(crate) operand: bool,
}

/// What `command` may read (every word that is not an option, patterns
/// included, so a deny or ask rule on a path holds), or `None` when it is
/// not a command that only reads inside `work_dir`.
pub(crate) fn read_paths(work_dir: &Path, command: &str) -> Option<Vec<ReadPath>> {
    let parts = parts(command)?;
    if parts.is_empty() {
        return None;
    }
    let mut paths = Vec::new();
    for words in &parts {
        for (word, operand) in part_words(words)? {
            for part in word.split('=') {
                let path = path_inside(work_dir, part)?;
                paths.push(ReadPath { path, operand });
            }
        }
        // These may walk the whole folder with no path named (`grep -r x`,
        // `rg x`, `find`): the folder itself is read too.
        if ["grep", "egrep", "fgrep", "rg", "find", "tree", "du", "ls"].contains(&words[0].as_str())
        {
            paths.push(ReadPath {
                path: String::new(),
                operand: true,
            });
        }
    }
    Some(paths)
}

/// Whether `command` reads only named files inside `work_dir`: a reading
/// command ([`read_paths`]) that neither searches a folder's contents
/// ([`searches_contents`]) nor names files by a glob the shell expands
/// (`cat *` would reach `credentials.json`, which the key-file check sees
/// only by name). What a task's lead runs below Auto.
pub(crate) fn reads_named(work_dir: &Path, command: &str) -> bool {
    read_paths(work_dir, command).is_some_and(|paths| {
        !paths
            .iter()
            .any(|p| p.operand && p.path.contains(['*', '?', '[']))
    }) && !searches_contents(command)
}

/// Whether `command` searches files' contents through a whole folder
/// (`rg`, `grep -r`, `git grep`): key files in it are not named, so the
/// person's key-file check cannot see them.
pub(crate) fn searches_contents(command: &str) -> bool {
    let Some(parts) = parts(command) else {
        return true;
    };
    parts
        .iter()
        .any(|words| match words.first().map(String::as_str) {
            Some("rg") => true,
            Some("grep" | "egrep" | "fgrep") => words[1..].iter().any(|w| {
                w == "--recursive"
                    || (w.starts_with('-') && !w.starts_with("--") && w.contains(['r', 'R']))
            }),
            Some("git") => words[1..]
                .iter()
                .find(|w| *w != "--no-pager" && *w != "-P")
                .is_some_and(|sub| sub == "grep"),
            _ => false,
        })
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

/// The words of one part that may name a path (operands and option
/// values), or `None` when the part is not one of the readers above as
/// they are allowed to run.
fn part_words(words: &[String]) -> Option<Vec<(&str, bool)>> {
    let (program, args) = words.split_first()?;
    // By bare name: a program at a path may be one the agent wrote.
    let options = options(program)?;
    match program.as_str() {
        // Only the folder itself: a bare `cd` goes home, `cd -` back,
        // `cd sub` through `CDPATH` or a link.
        "cd" => return (args.len() == 1 && args[0] == ".").then(Vec::new),
        "sed" => {
            return sed_prints(args).then(|| args.iter().map(|a| (a.as_str(), true)).collect());
        }
        "git" => return git_words(args),
        "find" => return find_words(args),
        _ => {}
    }
    let mut kept = Vec::new();
    let mut iter = args.iter();
    let mut operands = false;
    while let Some(arg) = iter.next() {
        if operands || arg == "-" || !arg.starts_with('-') {
            kept.push((operand(arg)?, true));
        } else if arg == "--" {
            operands = true;
        } else if let Some(long) = arg.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((name, value)) => (format!("--{name}"), Some(value)),
                None => (arg.clone(), None),
            };
            if options.long_valued.contains(&name.as_str()) {
                match value {
                    Some(value) => kept.push((value, false)),
                    None if options.long.contains(&name.as_str()) => {}
                    // A value of its own word the shell may expand.
                    None => kept.push((iter.next()?, true)),
                }
            } else if !(options.long.contains(&name.as_str()) && value.is_none()) {
                return None;
            }
        } else {
            let letters = &arg[1..];
            if options.count && letters.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            for (i, c) in letters.char_indices() {
                if options.flags.contains(c) {
                    continue;
                }
                if !options.valued.contains(c) {
                    return None;
                }
                let value = &letters[i + c.len_utf8()..];
                kept.push((
                    if value.is_empty() {
                        iter.next()?
                    } else {
                        value
                    },
                    // The shell may expand it, attached or not.
                    true,
                ));
                break;
            }
        }
    }
    Some(kept)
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

/// `git` with a reading subcommand (`--no-pager` or `-P` before it), and
/// none of [`GIT_REFUSED`] or `-O` in any spelling; its other words.
fn git_words(args: &[String]) -> Option<Vec<(&str, bool)>> {
    let mut rest = args.iter().skip_while(|a| *a == "--no-pager" || *a == "-P");
    let sub = rest.next()?;
    // `help` may open a browser.
    if sub == "help" || !super::quiet::GIT_READS.contains(&sub.as_str()) {
        return None;
    }
    let mut kept = Vec::new();
    // Outside a repository `git diff a b` (or `a -- b`, `-- a b`) diffs
    // two folders as `--no-index` does: a second word is refused.
    let mut words = 0;
    for arg in rest {
        if arg != "--" && !arg.starts_with('-') {
            words += 1;
            if sub == "diff" && words > 1 {
                return None;
            }
        }
        if let Some(long) = arg.strip_prefix("--") {
            let name = format!("--{}", long.split('=').next().unwrap_or_default());
            // Git takes any unique start of a long option.
            if name.len() > 2 && GIT_REFUSED.iter().any(|r| r.starts_with(&name)) {
                return None;
            }
            if let Some((_, value)) = long.split_once('=') {
                kept.push((value, false));
            }
        } else if let Some(short) = arg.strip_prefix('-') {
            // One letter only (`-p`, not `-S/file` or `-lOsh`), or a count;
            // `-O` opens files in a program, `-c` sets configuration.
            let count = short.bytes().all(|b| b.is_ascii_digit());
            if !count && (short.chars().count() != 1 || short.contains(['O', 'c'])) {
                return None;
            }
        } else if arg.contains(':') {
            // `HEAD:.env`, `:.env` and magic pathspecs (`:/`, `:(top)`)
            // name files from the repository's root, past the path checks.
            return None;
        } else {
            kept.push((operand(arg)?, true));
        }
    }
    Some(kept)
}

/// `find`'s paths and test values, when it takes only [`FIND_TESTS`].
fn find_words(args: &[String]) -> Option<Vec<(&str, bool)>> {
    let mut kept = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg.starts_with('-') {
            let (_, valued) = FIND_TESTS.iter().find(|(name, _)| name == arg)?;
            if *valued {
                kept.push((iter.next()?.as_str(), true));
            }
        } else {
            kept.push((operand(arg)?, true));
        }
    }
    Some(kept)
}

/// A word the shell may expand: one whose folder names start with a glob
/// character may match a hidden folder (`*/config` is `.git/config` under
/// bash's `dotglob`), so it is refused; a file name may (the person's
/// file rules hold for any glob, `quiet.rs`). Option values (`--include=*.rs`)
/// are patterns for the program, not expanded names.
fn operand(word: &str) -> Option<&str> {
    let folders = word.rsplit_once('/').map_or("", |(folders, _)| folders);
    let hidden = folders
        .split('/')
        .any(|seg| seg.starts_with(['*', '?', '[']));
    (!hidden).then_some(word)
}

/// `part` relative to `work_dir` if it stays inside and names nothing kept
/// out of agents' reach; `None` otherwise.
fn path_inside(work_dir: &Path, part: &str) -> Option<String> {
    // The home folder (`~` starts a word or follows `=`), a drive, a
    // Windows share: outside, or unknown.
    if part.starts_with('~') || part.starts_with('\\') || part.as_bytes().get(1) == Some(&b':') {
        return None;
    }
    // A climb, as the kernel takes it after a link: from where the link
    // leads, which the text cannot tell. Quotes are already off here.
    if part.split('/').any(|seg| seg == "..") {
        return None;
    }
    let glob = part.contains(['*', '?', '[']);
    // A glob in a name that starts with `.` may match `..` (bash 5.1 and
    // older, the Mac's own) or a hidden folder the check cannot see.
    if glob
        && part
            .split('/')
            .any(|seg| seg.starts_with('.') && seg.contains(['*', '?', '[']))
    {
        return None;
    }
    let relative = if part.starts_with('/') || part.contains("..") {
        // A glob there may match folders beside the work dir.
        if glob {
            return None;
        }
        let below = super::as_written(work_dir, &Path::new(part).join("x"))?;
        below
            .strip_suffix('x')
            .unwrap_or_default()
            .trim_end_matches('/')
            .to_owned()
    } else if part == "." {
        String::new()
    } else {
        part.strip_prefix("./")
            .unwrap_or(part)
            .trim_end_matches('/')
            .to_owned()
    };
    (!super::quiet::kept_out(&super::fold(&relative))).then_some(relative)
}

#[cfg(test)]
mod tests;
