//! Profiles an agent's command gave (`docs/specs/profiler.md`): the
//! profilers' files read into one shape, call stacks with a weight, and the
//! short summary the agent gets instead of the file.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::profiles::{
    Profile, ProfileStack, ProfilesEvent, ProfilesRequest, ProfilesResponse,
};
use crate::protocol::{ProtocolError, Response};

/// The profiles kept for the person, newest last, across all sessions.
const KEPT: usize = 30;
/// The heaviest stacks of a profile the person's flame graph gets.
const KEPT_STACKS: usize = 2_000;

/// The last profiles, for `profiles.list` (in memory: a restart forgets
/// them; the agent had its summary).
#[derive(Debug, Default)]
pub(crate) struct Kept(Mutex<VecDeque<Profile>>);

impl Kept {
    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<Profile>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Keeps what run `id` of `session` measured and tells the person's window.
pub(crate) fn keep(
    core: &Core,
    id: &str,
    session: &SessionId,
    description: &str,
    profiler: Profiler,
    stacks: Stacks,
) {
    let mut stacks = stacks.stacks;
    stacks.sort_by_key(|s| std::cmp::Reverse(s.1));
    stacks.truncate(KEPT_STACKS);
    let profile = Profile {
        id: id.to_owned(),
        session: session.clone(),
        description: description.to_owned(),
        profiler: profiler.name().to_owned(),
        ended_ms: crate::agents::now_ms(),
        stacks: stacks
            .into_iter()
            .map(|(frames, weight)| ProfileStack { frames, weight })
            .collect(),
    };
    {
        let mut kept = core.profiles().lock();
        kept.push_back(profile);
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }
    core.emit(ProfilesEvent::Changed {
        session: session.clone(),
    });
}

pub(crate) fn handle(core: &Core, request: ProfilesRequest) -> Result<Response, ProtocolError> {
    match request {
        ProfilesRequest::List { session } => {
            // A task's profiles are its parts' too.
            let task =
                crate::orchestration::with_task_sessions(core, &session, <[SessionId]>::to_vec);
            let profiles = core
                .profiles()
                .lock()
                .iter()
                .rev()
                .filter(|p| p.session == session || task.contains(&p.session))
                .cloned()
                .collect();
            Ok(Response::Profiles(ProfilesResponse::List { profiles }))
        }
    }
}

/// The line a wrapped command prints between its own output and the
/// profile, in the run's log.
pub(crate) const MARKER: &str = "@@ovra-profile@@";

/// The profiler for a command, told by how the command starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Profiler {
    PySpy,
    Node,
    Go,
}

impl Profiler {
    /// The profiler for `command`, or why there is none.
    pub(crate) fn of(command: &str) -> Result<Self, String> {
        // Leading `NAME=value` settings are not the program.
        let words: Vec<&str> = command
            .split_whitespace()
            .skip_while(|w| w.contains('=') && !w.starts_with('-'))
            .collect();
        let program = words
            .first()
            .map_or("", |w| w.rsplit('/').next().unwrap_or(w));
        let second = words.get(1).copied().unwrap_or("");
        let python = program.starts_with("python")
            || program == "pytest"
            || (matches!(program, "uv" | "poetry" | "pipenv" | "hatch") && second == "run");
        if python {
            return Ok(Self::PySpy);
        }
        if matches!(program, "node" | "npm" | "npx" | "pnpm" | "yarn") {
            return Ok(Self::Node);
        }
        if program == "go" && second == "test" {
            return Ok(Self::Go);
        }
        Err(match program {
            "bun" | "deno" => {
                format!("{program} takes no CPU profile flag: run the code with node instead")
            }
            "go" => "only go test is profiled: profile a test or benchmark".to_owned(),
            _ => "Ovra profiles Python (python, pytest, uv run), Node (node, npm, npx, pnpm, \
                  yarn) and go test; native programs are not profiled yet"
                .to_owned(),
        })
    }

    /// `command` run under the profiler, printing [`MARKER`] and the
    /// profile after its own output, with its own exit code.
    pub(crate) fn wrap(self, command: &str) -> String {
        let run = match self {
            Self::PySpy => format!(
                "command -v py-spy >/dev/null || {{ echo 'py-spy is not installed: pipx install \
                 py-spy'; exit 127; }}; D=$(mktemp -d) || exit 1; OVRA_CODE=\"$D/code\" py-spy \
                 record --format speedscope --subprocesses --output \"$D/p.json\" -- /bin/sh -c \
                 '/bin/sh -c \"$1\"; echo $? >\"$OVRA_CODE\"' sh {}; c=$?; [ -s \"$D/code\" ] && \
                 c=$(cat \"$D/code\")",
                quote(command)
            ),
            Self::Node => format!(
                "D=$(mktemp -d) || exit 1; case \"$D\" in *' '*) echo 'node cannot write a \
                 profile to a folder with a space: set TMPDIR'; rmdir \"$D\"; exit 1;; esac; NODE_OPTIONS=\"${{NODE_OPTIONS:+$NODE_OPTIONS \
                 }}--cpu-prof --cpu-prof-dir=$D\" /bin/sh -c {}; c=$?",
                quote(command)
            ),
            Self::Go => {
                // The flags go right after `go test`, settings and the path
                // to `go` stay; the agent's words run in a shell of their own.
                let at = after_go_test(command).unwrap_or(command.len());
                let inner = format!(
                    "{} -cpuprofile \"$OVRA_PROFILE\" -o \"$OVRA_TEST\"{}",
                    &command[..at],
                    &command[at..]
                );
                format!(
                    "D=$(mktemp -d) || exit 1; OVRA_PROFILE=\"$D/cpu.out\" \
                     OVRA_TEST=\"$D/test.bin\" /bin/sh -c {}; c=$?",
                    quote(&inner)
                )
            }
        };
        // Reads the profile, then removes only the files the profiler wrote.
        let (profile, files) = match self {
            // py-spy exits 0 whatever its child did: the child's own code
            // was kept in `code`.
            Self::PySpy => ("cat \"$D/p.json\"", "\"$D/p.json\" \"$D/code\""),
            Self::Node => ("cat \"$D\"/*.cpuprofile", "\"$D\"/*.cpuprofile"),
            Self::Go => (
                "go tool pprof -traces \"$D/test.bin\" \"$D/cpu.out\"",
                "\"$D/cpu.out\" \"$D/test.bin\"",
            ),
        };
        format!(
            "{run}; printf '\\n{MARKER}\\n'; {profile} 2>/dev/null; rm -f {files}; rmdir \"$D\"; \
             exit $c"
        )
    }

    /// The profile's stacks from what followed [`MARKER`].
    pub(crate) fn read(self, profile: &str) -> Stacks {
        match self {
            Self::PySpy => speedscope(profile),
            Self::Node => cpuprofiles(profile),
            Self::Go => pprof_traces(profile),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::PySpy => "py-spy",
            Self::Node => "node --cpu-prof",
            Self::Go => "go pprof",
        }
    }
}

/// Where `go test` ends in `command`, after any `NAME=value` settings.
/// Words are split on spaces only: a quoted setting holding "go test"
/// misplaces the flags, which only spoils the agent's own run (the whole
/// line is decided as it is).
fn after_go_test(command: &str) -> Option<usize> {
    let mut words = command
        .split_whitespace()
        .skip_while(|w| w.contains('=') && !w.starts_with('-'));
    let go = words.next()?;
    let test = words.next()?;
    (go.rsplit('/').next() == Some("go") && test == "test")
        .then(|| test.as_ptr() as usize - command.as_ptr() as usize + test.len())
}

/// `text` as one word for `/bin/sh`.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A run's log split at its last [`MARKER`]: the command's own output and
/// the profile; `None` when the wrapper never got there.
pub(crate) fn split(log: &str) -> Option<(&str, &str)> {
    let at = log.rfind(MARKER)?;
    Some((
        &log[..at],
        log[at + MARKER.len()..].trim_start_matches(['\r', '\n']),
    ))
}

/// Call stacks and how much each weighed, callers first. One sample is one
/// unit, except for Go, whose weights are microseconds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Stacks {
    pub(crate) stacks: Vec<(Vec<String>, u64)>,
}

impl Stacks {
    fn add(&mut self, frames: Vec<String>, weight: u64) {
        if !frames.is_empty() && weight > 0 {
            let frames = frames.into_iter().map(short).collect();
            self.stacks.push((frames, weight));
        }
    }

    /// The sum of all weights; a program's made-up counts cannot overflow it.
    fn total(&self) -> u128 {
        self.stacks.iter().map(|(_, w)| u128::from(*w)).sum()
    }
}

/// The longest frame name kept: the program names its own functions, and
/// a name may be a whole script.
const MAX_NAME: usize = 200;

fn short(name: String) -> String {
    if name.chars().count() <= MAX_NAME {
        return name;
    }
    let cut: String = name.chars().take(MAX_NAME).collect();
    format!("{cut}...")
}

/// py-spy's `--format speedscope`: shared frames and, for each thread of
/// each process, its samples as frame indices, callers first.
pub(crate) fn speedscope(text: &str) -> Stacks {
    let mut out = Stacks::default();
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(text) else {
        return out;
    };
    let frames: Vec<Option<String>> = doc["shared"]["frames"]
        .as_array()
        .map(|frames| frames.iter().map(speedscope_frame).collect())
        .unwrap_or_default();
    // The same stack sampled again adds up rather than repeating.
    let mut counts: BTreeMap<Vec<usize>, u64> = BTreeMap::new();
    for profile in doc["profiles"].as_array().into_iter().flatten() {
        for sample in profile["samples"].as_array().into_iter().flatten() {
            let stack = sample
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_u64)
                .filter_map(|at| usize::try_from(at).ok())
                .collect();
            *counts.entry(stack).or_default() += 1;
        }
    }
    for (stack, count) in counts {
        let names = stack
            .iter()
            .filter_map(|at| frames.get(*at).cloned().flatten())
            .collect();
        out.add(names, count);
    }
    out
}

/// A speedscope frame's name with its file and line; `None` for the frame
/// `--subprocesses` adds for each process, which is no function.
fn speedscope_frame(frame: &serde_json::Value) -> Option<String> {
    let name = frame["name"].as_str().unwrap_or("");
    let file = frame["file"].as_str().unwrap_or("");
    if file.is_empty() && name.starts_with("process ") {
        return None;
    }
    Some(match frame["line"].as_u64() {
        Some(line) if !file.is_empty() && line > 0 => format!("{name} ({file}:{line})"),
        _ if !file.is_empty() => format!("{name} ({file})"),
        _ => name.to_owned(),
    })
}

/// Node's `.cpuprofile` JSON, one or more one after another (each process
/// writes its own).
pub(crate) fn cpuprofiles(text: &str) -> Stacks {
    let mut out = Stacks::default();
    let values = serde_json::Deserializer::from_str(text).into_iter::<serde_json::Value>();
    for profile in values.map_while(Result::ok) {
        cpuprofile(&profile, &mut out);
    }
    out
}

fn cpuprofile(profile: &serde_json::Value, out: &mut Stacks) {
    let Some(nodes) = profile["nodes"].as_array() else {
        return;
    };
    // Each node's name and parent, by id.
    let mut names: BTreeMap<u64, String> = BTreeMap::new();
    let mut parents: BTreeMap<u64, u64> = BTreeMap::new();
    for node in nodes {
        let Some(id) = node["id"].as_u64() else {
            continue;
        };
        names.insert(id, node_name(&node["callFrame"]));
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(child) = child.as_u64() {
                parents.insert(child, id);
            }
        }
    }
    let mut counts: BTreeMap<u64, u64> = BTreeMap::new();
    for sample in profile["samples"].as_array().into_iter().flatten() {
        if let Some(id) = sample.as_u64() {
            *counts.entry(id).or_default() += 1;
        }
    }
    for (id, count) in counts {
        let mut frames = Vec::new();
        let mut at = Some(id);
        // A cycle in a broken file ends after as many steps as nodes.
        for _ in 0..=names.len() {
            let Some(node) = at else { break };
            match names.get(&node).map(String::as_str) {
                None | Some("(root)") => {}
                Some(name) => frames.push(name.to_owned()),
            }
            at = parents.get(&node).copied();
        }
        frames.reverse();
        if frames.last().is_some_and(|f| f == "(idle)") {
            continue;
        }
        out.add(frames, count);
    }
}

fn node_name(frame: &serde_json::Value) -> String {
    let name = match frame["functionName"].as_str().unwrap_or("") {
        "" => "(anonymous)",
        name => name,
    };
    let url = frame["url"].as_str().unwrap_or("");
    let url = url.strip_prefix("file://").unwrap_or(url);
    match frame["lineNumber"].as_i64() {
        Some(line) if !url.is_empty() && line >= 0 => format!("{name} ({url}:{})", line + 1),
        _ if !url.is_empty() => format!("{name} ({url})"),
        _ => name.to_owned(),
    }
}

/// `go tool pprof -traces`: blocks between dashed lines, the first line
/// with the time and the innermost function, then its callers.
pub(crate) fn pprof_traces(text: &str) -> Stacks {
    let mut out = Stacks::default();
    for block in text.split("-----------+") {
        let mut lines = block.lines().skip(1).filter(|l| !l.trim().is_empty());
        // Label lines (`key: value`) may come before the time.
        let Some((weight, leaf)) = lines.by_ref().find_map(|line| {
            let (value, leaf) = line.trim().split_once(char::is_whitespace)?;
            Some((micros(value)?, leaf))
        }) else {
            continue;
        };
        let mut frames: Vec<String> = std::iter::once(leaf)
            .chain(lines)
            .map(|f| f.trim().trim_end_matches(" (inline)").to_owned())
            .filter(|f| !f.is_empty() && !f.starts_with("bytes:"))
            .collect();
        frames.reverse();
        out.add(frames, weight);
    }
    out
}

/// A pprof duration such as `40ms` or `1.20s`, in microseconds.
fn micros(value: &str) -> Option<u64> {
    let split = value.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (number, unit) = value.split_at(split);
    let number: f64 = number.parse().ok()?;
    let scale = match unit {
        "ns" => 0.001,
        "us" | "\u{b5}s" => 1.0,
        "ms" => 1_000.0,
        "s" => 1_000_000.0,
        "min" => 60_000_000.0,
        "hrs" => 3_600_000_000.0,
        _ => return None,
    };
    // Rounded, never negative: the cast keeps whole microseconds.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((number * scale).round() as u64)
}

/// How many functions the summary names by their own time, and in all.
const TOP_OWN: usize = 20;
const TOP_ALL: usize = 10;

/// The agent's short read of `stacks`: where the time went, as shares.
pub(crate) fn summary(stacks: &Stacks) -> String {
    let total = stacks.total();
    if total == 0 {
        return "It took no samples: the command may have ended at once.".to_owned();
    }
    let mut own: BTreeMap<&str, u128> = BTreeMap::new();
    let mut all: BTreeMap<&str, u128> = BTreeMap::new();
    for (frames, weight) in &stacks.stacks {
        if let Some(leaf) = frames.last() {
            *own.entry(leaf).or_default() += u128::from(*weight);
        }
        // A recursive function counts once a stack.
        let mut seen: Vec<&str> = Vec::new();
        for frame in frames {
            if !seen.contains(&frame.as_str()) {
                seen.push(frame);
                *all.entry(frame).or_default() += u128::from(*weight);
            }
        }
    }
    let mut text = String::from("Most time of their own:\n");
    top(&mut text, own, total, TOP_OWN);
    text.push_str("Most time with what they call:\n");
    top(&mut text, all, total, TOP_ALL);
    text
}

fn top(text: &mut String, by: BTreeMap<&str, u128>, total: u128, count: usize) {
    let mut by: Vec<(&str, u128)> = by.into_iter().collect();
    by.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (name, weight) in by.into_iter().take(count) {
        let tenths = weight * 1000 / total;
        text.push_str(&format!("{:>3}.{}%  {name}\n", tenths / 10, tenths % 10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What py-spy 0.4.4 wrote for `python3 a.py` under `/bin/sh -c`.
    const SPEEDSCOPE: &str = r#"{"shared":{"frames":[
        {"name":"slow","file":"/p/a.py","line":3,"col":null},
        {"name":"main","file":"/p/a.py","line":6,"col":null},
        {"name":"<module>","file":"/p/a.py","line":7,"col":null},
        {"name":"process 10:\"/bin/sh -c python3 a.py; \"x\";\n exit 3\"","file":"","line":0,"col":null}
    ]},"profiles":[{"type":"sampled","name":"Process 11 Thread 11","unit":"seconds",
        "samples":[[3,2,1,0],[3,2,1,0],[3,2,1],[3,2,1,0],[3,2,1,0],[3,2,1,0],[3,2,1,0],[3,2,1,0],[3,2,1,0],[3,2,1,0]],
        "weights":[0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01,0.01]}]}"#;

    #[test]
    fn py_spy_stacks_and_their_summary() {
        let stacks = speedscope(SPEEDSCOPE);
        // The process frame, whatever its command line holds, is no function.
        assert_eq!(stacks.stacks.len(), 2);
        insta::assert_snapshot!(summary(&stacks), @r"
        Most time of their own:
         90.0%  slow (/p/a.py:3)
         10.0%  main (/p/a.py:6)
        Most time with what they call:
        100.0%  <module> (/p/a.py:7)
        100.0%  main (/p/a.py:6)
         90.0%  slow (/p/a.py:3)
        ");
    }

    #[test]
    fn node_profiles_one_after_another_add_up() {
        let one = r#"{"nodes":[
            {"id":1,"callFrame":{"functionName":"(root)","url":"","lineNumber":-1},"children":[2,3,5]},
            {"id":2,"callFrame":{"functionName":"(idle)","url":"","lineNumber":-1}},
            {"id":3,"callFrame":{"functionName":"main","url":"file:///p/b.js","lineNumber":1},"children":[4]},
            {"id":4,"callFrame":{"functionName":"slow","url":"file:///p/b.js","lineNumber":0}},
            {"id":5,"callFrame":{"functionName":"","url":"node:internal/x","lineNumber":3}}
        ],"samples":[4,4,4,2,3,5]}"#;
        let stacks = cpuprofiles(&format!("{one}\n{one}"));
        let slow = stacks
            .stacks
            .iter()
            .filter(|(f, _)| f == &["main (/p/b.js:2)", "slow (/p/b.js:1)"])
            .map(|(_, w)| w)
            .sum::<u64>();
        assert_eq!(slow, 6);
        // Idle time is no one's.
        assert_eq!(stacks.total(), 10);
        assert!(summary(&stacks).contains(" 60.0%  slow (/p/b.js:1)"));
        assert!(summary(&stacks).contains("(anonymous) (node:internal/x:4)"));
    }

    #[test]
    fn go_traces_weigh_by_time() {
        let text = "File: x.test\nType: cpu\n\
            -----------+-------------------------------------------------------\n\
            \x20     40ms   x.slow (inline)\n\
            \x20            x.TestSlow\n\
            \x20            testing.tRunner\n\
            -----------+-------------------------------------------------------\n\
            \x20    1.20s   runtime.memmove\n\
            \x20            x.TestSlow\n\
            -----------+-------------------------------------------------------\n";
        let stacks = pprof_traces(text);
        assert_eq!(
            stacks.stacks,
            [
                (
                    vec![
                        "testing.tRunner".into(),
                        "x.TestSlow".into(),
                        "x.slow".into()
                    ],
                    40_000
                ),
                (
                    vec!["x.TestSlow".into(), "runtime.memmove".into()],
                    1_200_000
                ),
            ]
        );
        assert!(summary(&stacks).starts_with("Most time of their own:\n 96.7%  runtime.memmove"));
    }

    #[test]
    fn the_command_picks_its_profiler() {
        assert_eq!(Profiler::of("python3 bench.py"), Ok(Profiler::PySpy));
        assert_eq!(
            Profiler::of("PYTHONPATH=. uv run pytest -k slow"),
            Ok(Profiler::PySpy)
        );
        assert_eq!(Profiler::of("/usr/bin/node app.js"), Ok(Profiler::Node));
        assert_eq!(Profiler::of("pnpm test"), Ok(Profiler::Node));
        assert_eq!(
            Profiler::of("go test -run TestSlow ./cart"),
            Ok(Profiler::Go)
        );
        assert!(Profiler::of("bun x.ts").is_err_and(|e| e.contains("node instead")));
        assert!(Profiler::of("go run .").is_err());
        assert!(Profiler::of("./target/release/app").is_err());
    }

    #[test]
    fn the_wrapped_command_keeps_its_own_words_and_exit_code() {
        let wrapped = Profiler::PySpy.wrap("python3 -c 'print(1)'");
        // The agent's words are one argument of a shell of their own,
        // which keeps their exit code, as py-spy does not.
        assert!(
            wrapped.contains(
                r#"-- /bin/sh -c '/bin/sh -c "$1"; echo $? >"$OVRA_CODE"' sh 'python3 -c '\''print(1)'\'''; c=$?; [ -s "$D/code" ] && c=$(cat "$D/code")"#
            ),
            "{wrapped}"
        );
        assert!(wrapped.ends_with("rm -f \"$D/p.json\" \"$D/code\"; rmdir \"$D\"; exit $c"));
        let go = Profiler::Go.wrap("go test -run TestSlow ./cart");
        assert!(
            go.contains(
                r#"/bin/sh -c 'go test -cpuprofile "$OVRA_PROFILE" -o "$OVRA_TEST" -run TestSlow ./cart'; c=$?"#
            ),
            "{go}"
        );
        // Settings and a path to go stay in front of the flags.
        let set = Profiler::Go.wrap("GOFLAGS=-count=1 /usr/local/go/bin/go test ./x");
        assert!(
            set.contains(r#"'GOFLAGS=-count=1 /usr/local/go/bin/go test -cpuprofile "$OVRA_PROFILE" -o "$OVRA_TEST" ./x'"#),
            "{set}"
        );
        let node = Profiler::Node.wrap("npm test");
        assert!(
            node.contains(r#"--cpu-prof-dir=$D" /bin/sh -c 'npm test'"#),
            "{node}"
        );
    }

    #[test]
    fn the_log_splits_at_the_last_marker() {
        let log = format!("ok\n{MARKER}\nfake 1\nmore output\n{MARKER}\nmain 3\n");
        assert_eq!(split(&log).map(|(_, p)| p), Some("main 3\n"));
        assert_eq!(split("no profile"), None);
    }

    #[test]
    fn made_up_counts_and_names_stay_small() {
        let mut stacks = Stacks::default();
        stacks.add(vec!["a".into()], u64::MAX);
        stacks.add(vec!["b".into()], u64::MAX);
        stacks.add(vec!["x".repeat(5_000)], 1);
        let text = summary(&stacks);
        assert!(text.contains(" 49.9%  a\n"), "{text}");
        assert!(text.len() < 1_000, "{}", text.len());
        assert!(text.contains(&format!("{}...", "x".repeat(200))));
    }

    #[test]
    fn a_trace_may_have_labels() {
        let traces = "-----------+--------\n\
            \x20      bytes:  64B\n\
            \x20     20ms   main.work\n\
            \x20            main.main\n";
        assert_eq!(
            pprof_traces(traces).stacks,
            [(vec!["main.main".to_owned(), "main.work".to_owned()], 20_000)]
        );
    }

    #[test]
    fn nothing_sampled_says_so() {
        assert!(summary(&speedscope("{}")).contains("no samples"));
        assert!(cpuprofiles("not json").stacks.is_empty());
    }
}
