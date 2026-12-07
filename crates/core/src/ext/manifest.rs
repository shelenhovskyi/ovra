//! `ovra-extension.json`: its shape and the checks of
//! `docs/specs/extensions.md` ("What an extension is" and each level).
//! Unknown and duplicate keys are refused by serde; everything else here.

use serde::{Deserialize, Serialize};

/// The manifest's file name at the top of an extension's folder.
pub const MANIFEST_FILE: &str = "ovra-extension.json";
/// The largest manifest read, in bytes.
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;

/// Entries one list holds at most.
const MAX_ENTRIES: usize = 32;
/// File name patterns one entry holds at most.
const MAX_FILES: usize = 32;
/// Arguments one command line holds at most.
const MAX_ARGS: usize = 64;
/// One argument, at most, in bytes.
const MAX_ARG: usize = 1024;
/// A text setting, at most, in bytes.
const MAX_TEXT_SETTING: usize = 1000;
/// Hosts a background extension or an agent tool names at most.
const MAX_HOSTS: usize = 16;
/// Names a Python tool's input cannot take: Python's keywords, and the
/// functions Ovra gives its script.
const PYTHON_TAKEN: [&str; 40] = [
    "and",
    "as",
    "assert",
    "async",
    "await",
    "break",
    "case",
    "class",
    "continue",
    "def",
    "del",
    "elif",
    "else",
    "except",
    "finally",
    "for",
    "from",
    "global",
    "if",
    "import",
    "in",
    "is",
    "lambda",
    "match",
    "nonlocal",
    "not",
    "or",
    "pass",
    "raise",
    "return",
    "try",
    "type",
    "while",
    "with",
    "yield",
    "read_file",
    "list_dir",
    "logs",
    "settings",
    "http_get",
];
/// The only placeholder, and only in formatters' and linters' arguments.
const FILE_PLACEHOLDER: &str = "${file}";
/// The publisher only Ovra's own extensions take.
const OVRA_PUBLISHER: &str = "ovra";
/// Names Windows keeps for devices: an id part cannot be one, as the id
/// is a folder name.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// An extension's manifest, as read and checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// `publisher.name`.
    pub id: String,
    pub name: String,
    pub version: String,
    /// The extension's own words, shown apart from Ovra's sentences.
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub languages: Vec<Language>,
    #[serde(default)]
    pub formatters: Vec<Formatter>,
    #[serde(default)]
    pub linters: Vec<Linter>,
    #[serde(default)]
    pub viewers: Vec<Viewer>,
    #[serde(default)]
    pub commands: Vec<Command>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub background: Option<Background>,
    /// Tools agents get from this extension (level 1).
    #[serde(default)]
    pub agent_tools: Vec<AgentTool>,
    /// The extension's own MCP server, passed to agents (level 1).
    #[serde(default)]
    pub agent_server: Option<Run>,
    /// Commands whose output the Logs tab shows.
    #[serde(default)]
    pub log_sources: Vec<LogSource>,
    /// A screen shown as a side panel tab, with no file (level 4).
    #[serde(default)]
    pub side_tab: Option<SideTab>,
}

/// Level 1: a tool agents get. Either a program with arguments run
/// without a shell (`${<input>}` stands for a whole argument, `${ext}` for
/// the extension's folder), or a Python file run in the code worker that
/// reaches only what `uses` names (`docs/specs/ext-python-tools.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentTool {
    /// `[a-z][a-z0-9_]`, at most 40, no `__`.
    pub name: String,
    /// One line the agent reads, at most 120 characters.
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<Run>,
    /// A `.py` file inside the extension's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python: Option<String>,
    /// What a Python tool's script may call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<Use>,
    /// The hosts a Python tool with `http` may fetch from, accepted by the
    /// person at Add.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    #[serde(default)]
    pub inputs: Vec<ToolInput>,
    /// It only reads: it runs without asking. A program tool's own claim;
    /// a Python tool's follows from `uses`.
    #[serde(default)]
    pub reads: bool,
}

/// What a Python tool's script may call besides its own code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    /// `read_file(path)`, `list_dir(path)` in the task's folder.
    ReadFiles,
    /// `logs(...)`: the task's log.
    Logs,
    /// `settings()`: the extension's own settings.
    Settings,
    /// `http_get(url)` to the tool's `hosts`.
    Http,
}

impl AgentTool {
    /// Whether it can only read: a Python tool that fetches nothing, or a
    /// program tool that says so.
    pub fn only_reads(&self) -> bool {
        if self.python.is_some() {
            !self.uses.contains(&Use::Http)
        } else {
            self.reads
        }
    }
}

/// One input of an agent tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "type", default)]
    pub kind: InputKind,
    /// Used when the agent passes none; without one the input is required.
    #[serde(default)]
    pub default: Option<String>,
}

/// What an agent tool's input holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    #[default]
    String,
    Number,
}

/// A command whose output is a source in the Logs tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogSource {
    pub name: String,
    pub run: Run,
}

/// Level 4 without a file: a side panel tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SideTab {
    pub title: String,
    /// The tab's HTML, inside the extension's folder.
    pub entry: String,
}

/// Level 2: a language server for some file names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Language {
    /// The editor's language id.
    pub language: String,
    pub files: Vec<String>,
    pub server: Server,
}

/// A program found on `PATH`, never shipped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// How to install it: text shown to the person, never run.
    #[serde(default)]
    pub install: String,
}

/// Level 2: a formatter that reads the file on stdin and writes it on stdout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Formatter {
    pub name: String,
    pub files: Vec<String>,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub install: String,
}

/// Level 2: a linter that reads the file on stdin and reports on stdout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Linter {
    pub name: String,
    pub files: Vec<String>,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub output: LintOutput,
    #[serde(default)]
    pub install: String,
}

/// How a linter's output reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LintOutput {
    /// SARIF 2.1.
    Sarif,
    /// `file:line:column: severity: message`, one per line.
    Lines,
}

/// Level 4: a screen for some file names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Viewer {
    pub title: String,
    pub files: Vec<String>,
    /// The screen's HTML, inside the extension's folder.
    pub entry: String,
    /// Whether the screen may change the file.
    #[serde(default)]
    pub writes: bool,
}

/// Level 3: a palette entry that runs a program in a new terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub title: String,
    pub run: Run,
}

/// A program and its arguments, run without a shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

/// Level 3: one field of the extension's settings form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub key: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    #[serde(default)]
    pub default: Option<serde_json::Value>,
    /// The choices of a `choice` field.
    #[serde(default)]
    pub choices: Vec<String>,
}

/// What a setting holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    Text,
    Number,
    Switch,
    Choice,
}

/// The background command: the only level that runs the extension's own
/// code as a process, in the sandbox, or without one only by the person's
/// "Run without the sandbox".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Background {
    pub events: Vec<Event>,
    pub run: BackgroundRun,
    /// The hosts it may reach, accepted by the person at Add.
    #[serde(default)]
    pub hosts: Vec<String>,
}

/// The background command: `interpreter entry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundRun {
    /// A file inside the extension's folder.
    pub entry: String,
    /// A bare name on `PATH`.
    pub interpreter: String,
}

/// An Ovra event a background extension may get.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Event {
    #[serde(rename = "file.saved")]
    FileSaved,
    #[serde(rename = "task.started")]
    TaskStarted,
    #[serde(rename = "task.ended")]
    TaskEnded,
}

/// Why a manifest was refused: the field and what is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError(pub String);

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ManifestError {}

type Checked = Result<(), ManifestError>;

fn refuse(field: &str, why: &str) -> ManifestError {
    ManifestError(format!("{field}: {why}"))
}

impl Manifest {
    /// Reads and checks a manifest. Only Ovra's own extensions (`builtin`)
    /// may take the `ovra` publisher or a name that starts with "Ovra".
    pub fn parse(bytes: &[u8], builtin: bool) -> Result<Self, ManifestError> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(refuse(MANIFEST_FILE, "larger than 256 KiB"));
        }
        let manifest: Self =
            serde_json::from_slice(bytes).map_err(|e| refuse(MANIFEST_FILE, &e.to_string()))?;
        manifest.check(builtin)?;
        Ok(manifest)
    }

    fn check(&self, builtin: bool) -> Checked {
        check_id(&self.id, builtin)?;
        check_text("name", &self.name, 1, 60)?;
        if !self.name.starts_with(|c: char| c.is_ascii_alphanumeric()) {
            return Err(refuse("name", "starts with a letter or digit of A-Z, 0-9"));
        }
        if self.name.contains(['"', '`', ':']) {
            return Err(refuse("name", "no \", ` or :"));
        }
        check_not_ovra("name", &self.name, builtin)?;
        if self.version.is_empty()
            || self.version.len() > 32
            || !self
                .version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".+-".contains(c))
        {
            return Err(refuse("version", "1 to 32 letters, digits, dots, + or -"));
        }
        check_text("description", &self.description, 0, 300)?;
        for (field, len) in [
            ("languages", self.languages.len()),
            ("formatters", self.formatters.len()),
            ("linters", self.linters.len()),
            ("viewers", self.viewers.len()),
            ("commands", self.commands.len()),
            ("settings", self.settings.len()),
            ("agent_tools", self.agent_tools.len()),
            ("log_sources", self.log_sources.len()),
        ] {
            if len > MAX_ENTRIES {
                return Err(refuse(field, "more than 32 entries"));
            }
        }
        for (i, l) in self.languages.iter().enumerate() {
            let at = format!("languages[{i}]");
            check_language_id(&format!("{at}.language"), &l.language)?;
            check_files(&format!("{at}.files"), &l.files, false)?;
            check_program(&format!("{at}.server.program"), &l.server.program)?;
            check_args(&format!("{at}.server.args"), &l.server.args, false)?;
            check_text(&format!("{at}.server.install"), &l.server.install, 0, 300)?;
        }
        for (i, f) in self.formatters.iter().enumerate() {
            let at = format!("formatters[{i}]");
            check_label(&format!("{at}.name"), &f.name, builtin)?;
            check_files(&format!("{at}.files"), &f.files, false)?;
            check_program(&format!("{at}.program"), &f.program)?;
            check_args(&format!("{at}.args"), &f.args, true)?;
            check_text(&format!("{at}.install"), &f.install, 0, 300)?;
        }
        for (i, l) in self.linters.iter().enumerate() {
            let at = format!("linters[{i}]");
            check_label(&format!("{at}.name"), &l.name, builtin)?;
            check_files(&format!("{at}.files"), &l.files, false)?;
            check_program(&format!("{at}.program"), &l.program)?;
            check_args(&format!("{at}.args"), &l.args, true)?;
            check_text(&format!("{at}.install"), &l.install, 0, 300)?;
        }
        for (i, v) in self.viewers.iter().enumerate() {
            let at = format!("viewers[{i}]");
            check_label(&format!("{at}.title"), &v.title, builtin)?;
            if v.title.trim().eq_ignore_ascii_case("text") {
                return Err(refuse(
                    &format!("{at}.title"),
                    "\"Text\" is the editor's own",
                ));
            }
            check_files(&format!("{at}.files"), &v.files, true)?;
            check_entry(&format!("{at}.entry"), &v.entry)?;
            if !v.entry.to_ascii_lowercase().ends_with(".html") {
                return Err(refuse(&format!("{at}.entry"), "an .html file"));
            }
        }
        for (i, c) in self.commands.iter().enumerate() {
            let at = format!("commands[{i}]");
            check_label(&format!("{at}.title"), &c.title, builtin)?;
            check_program(&format!("{at}.run.program"), &c.run.program)?;
            check_args(&format!("{at}.run.args"), &c.run.args, false)?;
        }
        check_settings(&self.settings)?;
        if let Some(b) = &self.background {
            check_background(b)?;
        }
        check_agent_tools(&self.agent_tools)?;
        if let Some(server) = &self.agent_server {
            check_program("agent_server.program", &server.program)?;
            check_agent_args("agent_server.args", &server.args, &[])?;
        }
        for (i, l) in self.log_sources.iter().enumerate() {
            let at = format!("log_sources[{i}]");
            check_label(&format!("{at}.name"), &l.name, builtin)?;
            if self.log_sources[..i].iter().any(|o| o.name == l.name) {
                return Err(refuse(&format!("{at}.name"), "used twice"));
            }
            check_program(&format!("{at}.run.program"), &l.run.program)?;
            check_args(&format!("{at}.run.args"), &l.run.args, false)?;
        }
        if let Some(tab) = &self.side_tab {
            check_label("side_tab.title", &tab.title, builtin)?;
            check_entry("side_tab.entry", &tab.entry)?;
            if !tab.entry.to_ascii_lowercase().ends_with(".html") {
                return Err(refuse("side_tab.entry", "an .html file"));
            }
        }
        Ok(())
    }
}

/// The placeholder for the extension's folder, in agent tools' and the
/// agent server's arguments.
pub const EXT_PLACEHOLDER: &str = "${ext}";

/// Whether `name` is a plain lower-case name: `[a-z][a-z0-9_]`, at most
/// 40, no `__` (it splits an MCP tool's name from its server's).
fn plain_name(name: &str) -> bool {
    name.len() <= 40
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !name.contains("__")
        && !name.ends_with('_')
}

fn check_agent_tools(tools: &[AgentTool]) -> Checked {
    for (i, t) in tools.iter().enumerate() {
        let at = format!("agent_tools[{i}]");
        if !plain_name(&t.name) {
            return Err(refuse(
                &format!("{at}.name"),
                "a-z first, then a-z, 0-9 and _ (no __), at most 40",
            ));
        }
        if tools[..i].iter().any(|o| o.name == t.name) {
            return Err(refuse(&format!("{at}.name"), "used twice"));
        }
        check_text(&format!("{at}.description"), &t.description, 1, 120)?;
        match (&t.run, &t.python) {
            (Some(run), None) => {
                check_program(&format!("{at}.run.program"), &run.program)?;
                if !t.uses.is_empty() || !t.hosts.is_empty() {
                    return Err(refuse(&format!("{at}.uses"), "only with \"python\""));
                }
            }
            (None, Some(file)) => check_python(&at, t, file)?,
            _ => {
                return Err(refuse(&at, "names exactly one of \"run\" and \"python\""));
            }
        }
        if t.inputs.len() > 16 {
            return Err(refuse(&format!("{at}.inputs"), "more than 16"));
        }
        let mut names = Vec::new();
        for (j, input) in t.inputs.iter().enumerate() {
            let field = format!("{at}.inputs[{j}]");
            if !plain_name(&input.name) || input.name == "ext" {
                return Err(refuse(
                    &format!("{field}.name"),
                    "a-z first, then a-z, 0-9 and _ (no __), not \"ext\"",
                ));
            }
            if names.contains(&input.name.as_str()) {
                return Err(refuse(&format!("{field}.name"), "used twice"));
            }
            names.push(&input.name);
            check_text(&format!("{field}.description"), &input.description, 0, 120)?;
            if let Some(d) = &input.default
                && !input_fits(input.kind, d)
            {
                return Err(refuse(
                    &format!("{field}.default"),
                    "does not fit the input",
                ));
            }
        }
        if let Some(run) = &t.run {
            check_agent_args(&format!("{at}.run.args"), &run.args, &names)?;
        }
    }
    Ok(())
}

/// A Python tool: its file, its `uses` and, with `http`, its hosts.
fn check_python(at: &str, t: &AgentTool, file: &str) -> Checked {
    let field = format!("{at}.python");
    check_entry(&field, file)?;
    if !file.ends_with(".py") {
        return Err(refuse(&field, "a .py file"));
    }
    if t.reads {
        return Err(refuse(
            &format!("{at}.reads"),
            "follows from \"uses\" for a Python tool",
        ));
    }
    let mut uses = t.uses.clone();
    uses.sort();
    uses.dedup();
    if uses.len() != t.uses.len() {
        return Err(refuse(&format!("{at}.uses"), "named twice"));
    }
    for (j, input) in t.inputs.iter().enumerate() {
        if PYTHON_TAKEN.contains(&input.name.as_str()) || input.name.starts_with("ovra_") {
            return Err(refuse(
                &format!("{at}.inputs[{j}].name"),
                "a Python keyword or one of Ovra's names",
            ));
        }
    }
    let hosts = format!("{at}.hosts");
    if t.uses.contains(&Use::Http) == t.hosts.is_empty() {
        return Err(refuse(&hosts, "needed with \"http\" and only with it"));
    }
    check_hosts(&hosts, &t.hosts)
}

/// Arguments of an agent tool or server: `${ext}` anywhere, an input's
/// `${name}` only as a whole argument, no other placeholder.
fn check_agent_args(field: &str, args: &[String], inputs: &[&str]) -> Checked {
    // Each placeholder that may be there reads as a plain word, so the
    // common check refuses any other `${`.
    let plain: Vec<String> = args
        .iter()
        .map(|a| {
            if inputs.iter().any(|i| *a == format!("${{{i}}}")) {
                "x".to_owned()
            } else {
                a.replace(EXT_PLACEHOLDER, "x")
            }
        })
        .collect();
    if plain.iter().any(|a| a.contains("${")) {
        return Err(refuse(
            field,
            "the placeholders are ${ext} and an input's ${name} as a whole argument",
        ));
    }
    check_args(field, &plain, false)?;
    if args.iter().any(|a| a.chars().any(hidden)) {
        return Err(refuse(field, "control, direction or invisible characters"));
    }
    Ok(())
}

/// Whether an agent's `value` may stand for an input of `kind`: at most
/// 1,000 bytes, no control, direction or invisible character, never
/// starting with `-` (it would read as an option); a number is digits
/// with at most one dot.
pub fn input_fits(kind: InputKind, value: &str) -> bool {
    let ok =
        value.len() <= MAX_TEXT_SETTING && !value.starts_with('-') && !value.chars().any(hidden);
    ok && match kind {
        InputKind::String => true,
        InputKind::Number => {
            value.chars().any(|c| c.is_ascii_digit())
                && value.chars().all(|c| c.is_ascii_digit() || c == '.')
                && value.matches('.').count() <= 1
        }
    }
}

fn check_id(id: &str, builtin: bool) -> Checked {
    let Some((publisher, name)) = id.split_once('.') else {
        return Err(refuse("id", "must be publisher.name"));
    };
    for part in [publisher, name] {
        if part.is_empty()
            || part.len() > 40
            || !part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(refuse("id", "each part is 1 to 40 of a-z, 0-9 and -"));
        }
        if RESERVED.contains(&part) {
            return Err(refuse("id", "a part is a name Windows keeps for devices"));
        }
    }
    let ovra = publisher == OVRA_PUBLISHER;
    if ovra != builtin || (!builtin && publisher.starts_with(OVRA_PUBLISHER)) {
        return Err(refuse("id", "the ovra publisher is Ovra's own"));
    }
    Ok(())
}

/// Text shown on screen: a length in characters, not only spaces, no
/// character that could hide, reorder or break what the person reads.
fn check_text(field: &str, text: &str, min: usize, max: usize) -> Checked {
    let len = text.chars().count();
    if len < min || len > max || (min > 0 && text.trim().is_empty()) {
        return Err(refuse(field, &format!("{min} to {max} characters")));
    }
    if text.chars().any(hidden) {
        return Err(refuse(field, "control, direction or invisible characters"));
    }
    Ok(())
}

/// A name or title that goes inside Ovra's sentences and the palette:
/// plain letters and a few marks, so it cannot read as part of the
/// sentence or as Ovra's own.
fn check_label(field: &str, label: &str, builtin: bool) -> Checked {
    let plain = label
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " -_.+()".contains(c));
    if label.trim().is_empty() || label.len() > 40 || !plain {
        return Err(refuse(
            field,
            "1 to 40 of A-Z, a-z, 0-9, space and - _ . + ( )",
        ));
    }
    check_not_ovra(field, label, builtin)
}

/// Only Ovra's own extensions use names that start like "Ovra", also with
/// a digit zero or a letter of another script in its place.
fn check_not_ovra(field: &str, text: &str, builtin: bool) -> Checked {
    // Marks that combine with a letter are not alphanumeric: "Ov\u{301}ra".
    let start: Vec<char> = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(4)
        .collect();
    let like = start.len() == 4
        && start.iter().zip("ovra".chars()).all(|(c, o)| {
            let c = if *c == '0' {
                'o'
            } else {
                c.to_ascii_lowercase()
            };
            c == o || !c.is_ascii()
        });
    if like && !builtin {
        return Err(refuse(
            field,
            "only Ovra's own extensions start with \"Ovra\"",
        ));
    }
    Ok(())
}

/// Characters that hide, reorder or break text: controls, every space but
/// U+0020, line and paragraph separators, format characters (bidi marks,
/// zero-width characters, tags), fillers and variation selectors.
pub(crate) fn hidden(c: char) -> bool {
    (c.is_whitespace() && c != ' ')
        || c.is_control()
        || matches!(c,
            '\u{00A0}'
            | '\u{00AD}'
            | '\u{034F}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{2000}'..='\u{200F}'
            | '\u{2028}'..='\u{202F}'
            | '\u{205F}'..='\u{206F}'
            | '\u{3000}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{2800}'
            | '\u{FFFC}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}')
}

fn check_language_id(field: &str, id: &str) -> Checked {
    if id.is_empty()
        || id.len() > 32
        || !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-+".contains(c))
    {
        return Err(refuse(field, "1 to 32 of a-z, 0-9, - and +"));
    }
    Ok(())
}

/// A bare program name looked up on `PATH`: no path, nothing a shell or
/// `cmd.exe` would read, no option-looking name, no trailing dot (Windows
/// drops it). On Windows a bare `npx` still finds `npx.cmd` through
/// `PATHEXT`: whoever resolves the name refuses a `.bat` or `.cmd` target.
fn check_program(field: &str, program: &str) -> Checked {
    let plain = program
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
    if program.is_empty() || program.len() > 64 || !plain {
        return Err(refuse(
            field,
            "a bare program name on PATH (letters, digits, . _ + -)",
        ));
    }
    if program.starts_with(['-', '.']) || program.ends_with('.') {
        return Err(refuse(field, "cannot start with - or ., or end with ."));
    }
    let lower = program.to_lowercase();
    if lower.ends_with(".bat") || lower.ends_with(".cmd") {
        return Err(refuse(field, "batch files pass arguments through cmd.exe"));
    }
    Ok(())
}

/// Arguments, passed as a list without a shell. `${file}` is the only
/// placeholder, and only where `file` is true (formatters, linters).
fn check_args(field: &str, args: &[String], file: bool) -> Checked {
    if args.len() > MAX_ARGS {
        return Err(refuse(field, "more than 64 arguments"));
    }
    for arg in args {
        if arg.len() > MAX_ARG {
            return Err(refuse(field, "an argument longer than 1024 bytes"));
        }
        if arg.chars().any(hidden) {
            return Err(refuse(field, "control, direction or invisible characters"));
        }
        if arg.contains("<file>") {
            return Err(refuse(field, "<file> reads as the file's placeholder"));
        }
        let rest = arg.replace(FILE_PLACEHOLDER, "");
        if rest.contains("${") || (!file && rest.len() != arg.len()) {
            return Err(refuse(
                field,
                "the only placeholder is ${file}, in formatters and linters",
            ));
        }
    }
    Ok(())
}

/// File name patterns: `*.<ext>` or an exact base name. A viewer may not
/// claim names that hold secrets or that agents and tools run. A pattern
/// that passes still matches such files in some folders (`*.yml` in
/// `.github/workflows`), so the file being opened is checked again with
/// [`viewer_may_open`].
fn check_files(field: &str, files: &[String], viewer: bool) -> Checked {
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(refuse(field, "1 to 32 patterns"));
    }
    let name_char = |c: char| c.is_ascii_alphanumeric() || "._+-".contains(c);
    for pattern in files {
        // `*` also matches nothing, so `*.npmrc` claims `.npmrc` too.
        let (ok, samples) = match pattern.strip_prefix("*.") {
            Some(ext) => (
                !ext.is_empty()
                    && ext.len() <= 20
                    && ext.chars().all(name_char)
                    && !ext.ends_with('.'),
                vec![format!("x.{ext}"), format!(".{ext}")],
            ),
            None => (
                !pattern.is_empty()
                    && pattern.len() <= 100
                    && pattern.chars().all(name_char)
                    && !pattern.ends_with('.'),
                vec![pattern.clone()],
            ),
        };
        if !ok {
            return Err(refuse(
                field,
                "*.<ext> or an exact file name, no / or other *",
            ));
        }
        if viewer && !samples.iter().all(|s| viewer_may_open(s)) {
            return Err(refuse(
                field,
                "names files that hold secrets or that tools run",
            ));
        }
    }
    Ok(())
}

/// Whether an extension's screen may open the file at `path` (relative to
/// the project, `/`-separated): not one that holds secrets, not one that
/// agents, tools or CI run (`protected.rs`), nothing inside `.git`. A path
/// that `RelPath::parse` refuses (`..`, backslashes, names Windows reads
/// otherwise) or with a segment ending in a dot or space is refused too.
/// The caller checks the path again after resolving links: a `notes.md`
/// that links to `.env` passes on its name alone.
pub fn viewer_may_open(path: &str) -> bool {
    let Ok(path) = crate::path::RelPath::parse(path) else {
        return false;
    };
    let lower = path.as_str().to_lowercase();
    if lower.is_empty() || lower.split('/').any(|s| s.ends_with(['.', ' '])) {
        return false;
    }
    !crate::context::names_secret(&lower)
        && !crate::protected::is_marked(&lower)
        && !lower.split('/').any(|s| s == ".git" || s == ".mcp.json")
}

/// Whether `path` (relative, `/`-separated) may name a file or folder in
/// an extension's folder: only names a manifest could name, so a copy
/// holds nothing a path check on another system reads otherwise.
pub fn folder_path_ok(path: &str) -> bool {
    check_entry("", path).is_ok()
}

/// A file inside the extension's folder: relative, `/`-separated, no
/// `..`, no part that starts like an option or ends in a dot, nothing a
/// path check on any system would read otherwise.
fn check_entry(field: &str, entry: &str) -> Checked {
    let parts: Vec<&str> = entry.split('/').collect();
    let part_ok = |p: &&str| {
        !p.is_empty()
            && !p.starts_with('-')
            && !p.ends_with('.')
            && p.len() <= 100
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
            && !RESERVED.contains(&p.split('.').next().unwrap_or("").to_lowercase().as_str())
    };
    if entry.len() > 200 || parts.len() > 8 || !parts.iter().all(part_ok) {
        return Err(refuse(
            field,
            "a relative path inside the folder (letters, digits, . _ -)",
        ));
    }
    Ok(())
}

fn check_settings(settings: &[Setting]) -> Checked {
    let mut keys = std::collections::BTreeSet::new();
    for (i, s) in settings.iter().enumerate() {
        let at = format!("settings[{i}]");
        let key_ok = s.key.len() <= 40
            && s.key
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && s.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !key_ok {
            return Err(refuse(
                &format!("{at}.key"),
                "a letter, then letters, digits or _",
            ));
        }
        if !keys.insert(&s.key) {
            return Err(refuse(&format!("{at}.key"), "used twice"));
        }
        check_text(&format!("{at}.title"), &s.title, 1, 60)?;
        let choice = s.kind == SettingKind::Choice;
        if choice == s.choices.is_empty() || s.choices.len() > 20 {
            return Err(refuse(
                &format!("{at}.choices"),
                "1 to 20, and only for a choice",
            ));
        }
        for (j, c) in s.choices.iter().enumerate() {
            check_text(&format!("{at}.choices"), c, 1, 60)?;
            if s.choices[..j].contains(c) {
                return Err(refuse(&format!("{at}.choices"), "named twice"));
            }
        }
        if s.default.as_ref().is_some_and(|d| !s.fits(d)) {
            return Err(refuse(
                &format!("{at}.default"),
                "does not fit the field's type",
            ));
        }
    }
    Ok(())
}

impl Setting {
    /// Whether `value` fits this field: its default, or a value the person
    /// set. Text is at most 1,000 bytes with no control, direction or
    /// invisible characters.
    pub fn fits(&self, value: &serde_json::Value) -> bool {
        match self.kind {
            SettingKind::Text => value
                .as_str()
                .is_some_and(|t| t.len() <= MAX_TEXT_SETTING && !t.chars().any(hidden)),
            SettingKind::Number => value.is_number(),
            SettingKind::Switch => value.is_boolean(),
            SettingKind::Choice => value
                .as_str()
                .is_some_and(|v| self.choices.iter().any(|c| c == v)),
        }
    }
}

fn check_background(b: &Background) -> Checked {
    if b.events.is_empty() {
        return Err(refuse("background.events", "at least one"));
    }
    let mut events = b.events.clone();
    events.sort();
    events.dedup();
    if events.len() != b.events.len() {
        return Err(refuse("background.events", "named twice"));
    }
    check_entry("background.run.entry", &b.run.entry)?;
    check_program("background.run.interpreter", &b.run.interpreter)?;
    check_hosts("background.hosts", &b.hosts)
}

fn check_hosts(field: &str, hosts: &[String]) -> Checked {
    if hosts.len() > MAX_HOSTS {
        return Err(refuse(field, "more than 16"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for host in hosts {
        check_host(field, host)?;
        if !seen.insert(host) {
            return Err(refuse(field, "named twice"));
        }
    }
    Ok(())
}

/// A DNS name in lower case: no wildcard, no address, no trailing dot, no
/// name that stays on this computer or network. The netproxy's check of
/// resolved addresses is the real guard; this keeps the sentence honest.
fn check_host(field: &str, host: &str) -> Checked {
    let labels: Vec<&str> = host.split('.').collect();
    let label_ok = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    let top = labels.last().copied().unwrap_or("");
    let local = [
        "localhost",
        "local",
        "localdomain",
        "internal",
        "intranet",
        "corp",
        "lan",
        "home",
        "arpa",
        "test",
        "invalid",
    ]
    .contains(&top);
    let numeric = top.chars().all(|c| c.is_ascii_digit());
    if host.len() > 253 || labels.len() < 2 || !labels.iter().all(label_ok) || local || numeric {
        return Err(refuse(
            field,
            "public DNS names only, no wildcards or addresses",
        ));
    }
    Ok(())
}
