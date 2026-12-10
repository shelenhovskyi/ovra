//! Instruments recordings (`xcrun xctrace`) of an app on a simulator, read
//! back from `xctrace export`'s XML. The export names each value once,
//! with an `id`, and points back at it with `ref` after that.

use std::collections::HashMap;
use std::io::BufRead;
use std::path::Path;
use std::time::Instant;

use ovra_services::protocol::simulator::{DeviceId, SimHotFunction, SimProfileKind, SimTable};
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};

/// The most tables the other kinds read, and first rows of each.
const MAX_TABLES: usize = 8;
const MAX_FIRST: usize = 5;
/// The most functions a time recording answers.
const MAX_HOT: usize = 15;
/// The most characters kept of one value: the core cuts rows shorter.
const MAX_TEXT: usize = 300;
/// The most values with an id remembered: a later ref to one more shows
/// empty.
const MAX_VALUES: usize = 1 << 16;
/// The most frames kept of one stack, innermost first.
const MAX_DEPTH: usize = 512;
/// How many XML events pass between looks at the clock.
const CLOCK_EVERY: u32 = 256;
const TOO_LONG: &str = "reading the recording took too long";
/// The schema of Time Profiler's samples.
const TIME: &str = "time-profile";

fn path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Lists the simulator's running services, apps among them.
pub(crate) fn services(device: &DeviceId) -> Vec<String> {
    ["simctl", "spawn", device.as_str(), "launchctl", "list"]
        .map(str::to_owned)
        .to_vec()
}

/// Records process `pid` on `device`; `--no-prompt` so it never waits for
/// a person at a terminal.
pub(crate) fn record(
    device: &DeviceId,
    kind: SimProfileKind,
    pid: u32,
    seconds: u32,
    to: &Path,
) -> Vec<String> {
    vec![
        "xctrace".into(),
        "record".into(),
        "--template".into(),
        kind.template().into(),
        "--device".into(),
        device.as_str().into(),
        "--attach".into(),
        pid.to_string(),
        "--time-limit".into(),
        format!("{seconds}s"),
        "--output".into(),
        path(to),
        "--no-prompt".into(),
    ]
}

/// The recording's table of contents, on stdout.
pub(crate) fn toc(trace: &Path) -> Vec<String> {
    vec![
        "xctrace".into(),
        "export".into(),
        "--input".into(),
        path(trace),
        "--toc".into(),
    ]
}

/// The program process `pid` runs, as a full path (macOS `ps`).
pub(crate) fn program(pid: u32) -> Vec<String> {
    vec!["-p".into(), pid.to_string(), "-o".into(), "comm=".into()]
}

/// When process `pid` started (macOS `ps`): the same answer before and
/// after a recording means the pid was not given to another process.
pub(crate) fn started(pid: u32) -> Vec<String> {
    vec!["-p".into(), pid.to_string(), "-o".into(), "lstart=".into()]
}

/// Whether `program` (as [`program`] answers it) lies inside `container`,
/// the app's folder on the device (`simctl get_app_container … app`), so a
/// recording never attaches to a process of the Mac itself.
pub(crate) fn in_container(program: &str, container: &str) -> bool {
    let (program, container) = (program.trim(), container.trim().trim_end_matches('/'));
    let parts = |p: &str| !p.split('/').any(|part| part == ".." || part == ".");
    container.starts_with('/')
        && container.contains("/data/Containers/Bundle/Application/")
        && parts(container)
        && parts(program)
        && program
            .strip_prefix(container)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The first run's tables of `schema` (checked by [`schemas`]) into `to`.
pub(crate) fn table(trace: &Path, schema: &str, to: &Path) -> Vec<String> {
    vec![
        "xctrace".into(),
        "export".into(),
        "--input".into(),
        path(trace),
        "--xpath".into(),
        format!("/trace-toc/run[@number=\"1\"]/data/table[@schema=\"{schema}\"]"),
        "--output".into(),
        path(to),
    ]
}

/// The pid of app `bundle` in `launchctl list`'s lines
/// (`PID Status Label`, the label `UIKitApplication:<bundle>[…]`).
pub(crate) fn pid(listed: &str, bundle: &str) -> Option<u32> {
    let label = format!("UIKitApplication:{bundle}[");
    listed.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let pid = fields.next()?.parse().ok()?;
        let _status = fields.next()?;
        fields.next()?.starts_with(&label).then_some(pid)
    })
}

/// The first run's table schemas in the table of contents, in order, each
/// once: only names of lowercase letters, digits and dashes, so one goes
/// into an XPath as it is.
pub(crate) fn schemas(toc: &[u8]) -> Vec<String> {
    let mut reader = quick_xml::Reader::from_reader(toc);
    let mut buf = Vec::new();
    let mut run = None;
    let mut found: Vec<String> = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "run" => run = attr(&e, "number"),
                "table" if run.as_deref() == Some("1") => {
                    if let Some(schema) = attr(&e, "schema")
                        && schema_name(&schema)
                        && !found.contains(&schema)
                    {
                        found.push(schema);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    found
}

fn schema_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The schemas a recording of `kind` reads: Time Profiler's samples, or
/// every table of the other kinds, up to [`MAX_TABLES`].
pub(crate) fn wanted(kind: SimProfileKind, all: Vec<String>) -> Vec<String> {
    match kind {
        SimProfileKind::Time => all.into_iter().filter(|s| s == TIME).collect(),
        _ => all.into_iter().take(MAX_TABLES).collect(),
    }
}

/// An attribute's value, at most [`MAX_TEXT`] characters.
fn capped(value: Option<String>) -> String {
    let mut value = value.unwrap_or_default();
    if let Some((at, _)) = value.char_indices().nth(MAX_TEXT) {
        value.truncate(at);
    }
    value
}

fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .and_then(|a| {
            a.normalized_value(XmlVersion::default())
                .ok()
                .map(|v| v.into_owned())
        })
}

/// One row of an exported table.
#[derive(Debug, Default)]
pub(crate) struct Row {
    /// Each column's element and shown value.
    cells: Vec<(String, String)>,
    /// The sample's weight in nanoseconds (Time Profiler).
    weight: Option<u64>,
    /// The sample's stack, innermost first: indexes into [`Table::frames`].
    pub(crate) stack: Vec<u32>,
}

/// An open element of a row.
#[derive(Debug)]
struct Open {
    tag: String,
    id: Option<String>,
    fmt: Option<String>,
    text: String,
}

/// What an export said so far: each id's value, each frame once.
#[derive(Debug, Default)]
struct Table {
    /// id -> (shown value, raw text).
    values: HashMap<String, (String, String)>,
    /// Functions, as (name, binary), each once.
    frames: Vec<(String, String)>,
    frame_index: HashMap<(String, String), u32>,
    /// Frame and binary ids.
    frame_ids: HashMap<String, u32>,
    binaries: HashMap<String, String>,
    /// Backtrace ids.
    stacks: HashMap<String, Vec<u32>>,
}

impl Table {
    /// The function's index; past [`MAX_VALUES`] functions, one shared
    /// "(other)".
    fn frame(&mut self, name: String, binary: String) -> u32 {
        let key = (name, binary);
        if let Some(&at) = self.frame_index.get(&key) {
            return at;
        }
        let key = if self.frames.len() >= MAX_VALUES {
            let other = ("(other)".to_owned(), String::new());
            if let Some(&at) = self.frame_index.get(&other) {
                return at;
            }
            other
        } else {
            key
        };
        let at = u32::try_from(self.frames.len()).unwrap_or(u32::MAX);
        self.frames.push(key.clone());
        self.frame_index.insert(key, at);
        at
    }
}

/// What [`rows`] read: how many rows, and the functions rows' stacks
/// point into.
#[derive(Debug, Default)]
pub(crate) struct Read {
    pub(crate) rows: u64,
    pub(crate) frames: Vec<(String, String)>,
}

/// Reads an exported table, handing each row to `each`; gives up at
/// `until`.
pub(crate) fn rows<R: BufRead>(
    input: R,
    until: Instant,
    mut each: impl FnMut(&Row),
) -> Result<Read, String> {
    let mut reader = quick_xml::Reader::from_reader(input);
    let mut buf = Vec::new();
    let mut table = Table::default();
    let mut row: Option<Row> = None;
    // Elements open inside the row, the row's own children first.
    let mut open: Vec<Open> = Vec::new();
    // The backtrace being read: its id and frames; the frame being read:
    // its id and name.
    let mut stack: Option<(Option<String>, Vec<u32>)> = None;
    let mut frame: Option<(Option<String>, String, String)> = None;
    let mut count = 0u64;
    let mut events = 0u32;
    loop {
        events = events.wrapping_add(1);
        if events.is_multiple_of(CLOCK_EVERY) && Instant::now() >= until {
            return Err(TOO_LONG.to_owned());
        }
        let event = reader
            .read_event_into(&mut buf)
            .map_err(|e| format!("Instruments' export is not XML: {e}"))?;
        match event {
            Event::Eof => break,
            Event::Start(ref e) | Event::Empty(ref e) if e.local_name().as_ref() == "row" => {
                row = Some(Row::default());
                open.clear();
                if matches!(event, Event::Empty(_))
                    && let Some(done) = row.take()
                {
                    count += 1;
                    each(&done);
                }
            }
            Event::Start(ref e) | Event::Empty(ref e) if row.is_some() => {
                let empty = matches!(event, Event::Empty(_));
                let tag = e.local_name().as_ref().to_owned();
                let id = attr(e, "id");
                let refers = attr(e, "ref");
                match tag.as_str() {
                    "backtrace" => {
                        if let Some(r) = &refers {
                            let found = table.stacks.get(r).cloned().unwrap_or_default();
                            if let Some(row) = &mut row {
                                row.stack = found;
                            }
                        } else if !empty {
                            stack = Some((id, Vec::new()));
                        }
                    }
                    "frame" => {
                        let at = match &refers {
                            Some(r) => table.frame_ids.get(r).copied(),
                            None if empty => {
                                let at = table.frame(capped(attr(e, "name")), String::new());
                                if let Some(id) = id
                                    && table.frame_ids.len() < MAX_VALUES
                                {
                                    table.frame_ids.insert(id, at);
                                }
                                Some(at)
                            }
                            None => {
                                frame = Some((id, capped(attr(e, "name")), String::new()));
                                None
                            }
                        };
                        if let (Some(at), Some((_, frames))) = (at, &mut stack)
                            && frames.len() < MAX_DEPTH
                        {
                            frames.push(at);
                        }
                    }
                    "binary" if frame.is_some() => {
                        let name = match &refers {
                            Some(r) => table.binaries.get(r).cloned().unwrap_or_default(),
                            None => {
                                let name = capped(attr(e, "name"));
                                if let Some(id) = id
                                    && table.binaries.len() < MAX_VALUES
                                {
                                    table.binaries.insert(id, name.clone());
                                }
                                name
                            }
                        };
                        if let Some((_, _, binary)) = &mut frame {
                            *binary = name;
                        }
                    }
                    _ if frame.is_some() || stack.is_some() => {}
                    _ => cell(&mut table, &mut row, &mut open, tag.clone(), e, empty),
                }
            }
            Event::Text(t) if row.is_some() => {
                if let Some(top) = open.last_mut() {
                    push_capped(&mut top.text, &t.xml10_content());
                }
            }
            Event::GeneralRef(r) if row.is_some() => {
                if let Some(top) = open.last_mut() {
                    let named = match r.as_ref() {
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "amp" => Some('&'),
                        "apos" => Some('\''),
                        "quot" => Some('"'),
                        _ => r.resolve_char_ref().ok().flatten(),
                    };
                    if let Some(c) = named {
                        push_capped(&mut top.text, c.encode_utf8(&mut [0; 4]));
                    }
                }
            }
            Event::End(e) if row.is_some() => match e.local_name().as_ref() {
                "row" => {
                    if let Some(done) = row.take() {
                        count += 1;
                        each(&done);
                    }
                    open.clear();
                    if Instant::now() >= until {
                        return Err(TOO_LONG.to_owned());
                    }
                }
                "backtrace" => {
                    if let Some((id, frames)) = stack.take() {
                        // The nearest wrapper with an id (a tagged
                        // backtrace) points at the same stack when a later
                        // row refers to it.
                        let wrapper = open.last().and_then(|o| o.id.clone());
                        for id in id.into_iter().chain(wrapper) {
                            if table.stacks.len() < MAX_VALUES {
                                table.stacks.insert(id, frames.clone());
                            }
                        }
                        if let Some(row) = &mut row {
                            row.stack = frames;
                        }
                    }
                }
                "frame" => {
                    if let Some((id, name, binary)) = frame.take() {
                        let at = table.frame(name, binary);
                        if let Some(id) = id
                            && table.frame_ids.len() < MAX_VALUES
                        {
                            table.frame_ids.insert(id, at);
                        }
                        if let Some((_, frames)) = &mut stack
                            && frames.len() < MAX_DEPTH
                        {
                            frames.push(at);
                        }
                    }
                }
                _ if frame.is_some() || stack.is_some() => {}
                _ => {
                    if let Some(done) = open.pop() {
                        close(&mut table, &mut row, &open, done);
                    }
                }
            },
            _ => {}
        }
        buf.clear();
    }
    Ok(Read {
        rows: count,
        frames: table.frames,
    })
}

/// Starts a column's element (or one inside it) at `e`, `tag` its name.
fn cell(
    table: &mut Table,
    row: &mut Option<Row>,
    open: &mut Vec<Open>,
    tag: String,
    e: &BytesStart<'_>,
    empty: bool,
) {
    let id = attr(e, "id");
    if let Some(r) = attr(e, "ref") {
        if let (Some(found), Some(row)) = (table.stacks.get(&r), row.as_mut()) {
            row.stack.clone_from(found);
        }
        let (shown, raw) = table.values.get(&r).cloned().unwrap_or_default();
        if open.is_empty()
            && let Some(row) = row
        {
            add_cell(row, tag, shown, &raw);
        }
        if !empty {
            // A ref with content: its end closes nothing new.
            open.push(Open {
                tag: String::new(),
                id: None,
                fmt: None,
                text: String::new(),
            });
        }
        return;
    }
    let opened = Open {
        tag,
        id,
        fmt: attr(e, "fmt"),
        text: String::new(),
    };
    if empty {
        close(table, row, open, opened);
    } else {
        open.push(opened);
    }
}

/// Ends element `done`: remembers its value by id, and makes it a cell
/// when it is a child of the row itself (`open` is what is still open).
fn close(table: &mut Table, row: &mut Option<Row>, open: &[Open], done: Open) {
    if done.tag.is_empty() {
        return;
    }
    let raw = done.text.trim().to_owned();
    let mut shown = done.fmt.unwrap_or_else(|| raw.clone());
    if let Some((at, _)) = shown.char_indices().nth(MAX_TEXT) {
        shown.truncate(at);
    }
    if let Some(id) = done.id
        && table.values.len() < MAX_VALUES
    {
        table.values.insert(id, (shown.clone(), raw.clone()));
    }
    if open.is_empty()
        && let Some(row) = row
    {
        add_cell(row, done.tag, shown, &raw);
    }
}

/// Adds `more` to `text` up to [`MAX_TEXT`] characters.
fn push_capped(text: &mut String, more: &str) {
    let room = MAX_TEXT.saturating_sub(text.chars().count());
    text.extend(more.chars().take(room));
}

fn add_cell(row: &mut Row, tag: String, shown: String, raw: &str) {
    if tag == "weight" {
        row.weight = raw.parse().ok();
    }
    if tag != "sentinel" && !shown.is_empty() {
        row.cells.push((tag, shown));
    }
}

/// Time Profiler's samples, summed by function: the heaviest by time in
/// the function itself, then with what it called; and the whole weight,
/// in milliseconds. A sample without a weight counts one millisecond.
pub(crate) fn hot<R: BufRead>(
    input: R,
    until: Instant,
) -> Result<(Vec<SimHotFunction>, f64), String> {
    let mut own: HashMap<u32, u64> = HashMap::new();
    let mut with: HashMap<u32, u64> = HashMap::new();
    let mut total = 0u64;
    let mut seen = Vec::new();
    let read = rows(input, until, |row| {
        let weight = row.weight.unwrap_or(1_000_000);
        total = total.saturating_add(weight);
        if let Some(&leaf) = row.stack.first() {
            *own.entry(leaf).or_default() += weight;
        }
        seen.clone_from(&row.stack);
        seen.sort_unstable();
        seen.dedup();
        for &at in &seen {
            *with.entry(at).or_default() += weight;
        }
    })?;
    let mut hot: Vec<(u32, u64, u64)> = with
        .iter()
        .map(|(&at, &w)| (at, own.get(&at).copied().unwrap_or(0), w))
        .collect();
    hot.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    hot.truncate(MAX_HOT);
    let ms = |ns: u64| ns as f64 / 1e6;
    let hot = hot
        .into_iter()
        .filter_map(|(at, own, with)| {
            let (name, binary) = read.frames.get(usize::try_from(at).ok()?)?.clone();
            Some(SimHotFunction {
                name,
                binary,
                self_ms: ms(own),
                total_ms: ms(with),
            })
        })
        .collect();
    Ok((hot, ms(total)))
}

/// Another kind's table: how many rows and the first few, as
/// "column: value" pairs.
pub(crate) fn summary<R: BufRead>(
    schema: &str,
    input: R,
    until: Instant,
) -> Result<SimTable, String> {
    let mut first = Vec::new();
    let read = rows(input, until, |row| {
        if first.len() < MAX_FIRST {
            let cells: Vec<String> = row
                .cells
                .iter()
                .map(|(tag, shown)| format!("{tag}: {shown}"))
                .collect();
            first.push(cells.join("; "));
        }
    })?;
    Ok(SimTable {
        schema: schema.to_owned(),
        rows: read.rows,
        first,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_limit_functions_share_one_other() {
        let mut table = Table::default();
        for i in 0..MAX_VALUES {
            table.frame(format!("f{i}"), String::new());
        }
        let other = table.frame("late".into(), String::new());
        assert_eq!(table.frame("later".into(), String::new()), other);
        assert_eq!(table.frames[other as usize].0, "(other)");
        assert_eq!(
            table.frame("f7".into(), String::new()),
            7,
            "known ones stay"
        );
    }
}
