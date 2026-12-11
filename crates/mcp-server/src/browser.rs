//! The `browser_*` tools: the caller's own session's browser
//! (`Core::browser_open` and its siblings). Everything a page produces
//! (titles, URLs it went to, snapshots, console, network, elements)
//! reaches the agent wrapped as untrusted data from the page's origin.

use std::time::Duration;

use base64::Engine as _;
use ovra_core::Core;
use ovra_core::protocol::browser::{MouseButton, PageId, PageInfo};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{ElementRef, PageAction, Route, ToolCaller, Viewport};
use ovra_core::untrusted::untrusted;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{failed, parse, text};

/// The longest `browser_wait_for`.
const MAX_WAIT_MS: u64 = 30_000;
/// The most entries `browser_console` and `browser_network` return, and
/// how many without a `limit`.
const MAX_ENTRIES: usize = 500;
const DEFAULT_ENTRIES: usize = 100;
/// The longest note `browser_point` shows.
const MAX_NOTE: usize = 280;
/// The most options `browser_select` names, and the longest of them.
const MAX_VALUES: usize = 100;
const MAX_VALUE: usize = 1000;
/// The farthest one `browser_scroll` turns the wheel, either way.
const MAX_SCROLL: i32 = 20_000;
/// The longest script `browser_eval` runs.
const MAX_SCRIPT: usize = 20_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    url: String,
    width: Option<u32>,
    height: Option<u32>,
    device: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    page_id: String,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Step {
    Back,
    Forward,
    Reload,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Navigate {
    page_id: String,
    url: Option<String>,
    action: Option<Step>,
}

#[derive(Deserialize, Clone, Copy)]
enum Modifier {
    Alt,
    Control,
    Meta,
    Shift,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Click {
    page_id: String,
    #[serde(rename = "ref")]
    target: String,
    button: Option<MouseButton>,
    #[serde(default)]
    double: bool,
    #[serde(default)]
    modifiers: Vec<Modifier>,
    /// The label of the control the agent means to press.
    expect: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Type {
    page_id: String,
    #[serde(rename = "ref")]
    target: String,
    text: String,
    #[serde(default)]
    submit: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Press {
    page_id: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WaitFor {
    page_id: String,
    text: Option<String>,
    text_gone: Option<String>,
    timeout_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    page_id: String,
    #[serde(rename = "ref")]
    target: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tap {
    page_id: String,
    #[serde(rename = "ref")]
    target: String,
    expect: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scroll {
    page_id: String,
    #[serde(rename = "ref")]
    target: Option<String>,
    #[serde(default)]
    dx: i32,
    #[serde(default)]
    dy: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Drag {
    page_id: String,
    from: String,
    to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Select {
    page_id: String,
    #[serde(rename = "ref")]
    target: String,
    values: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    page_id: String,
    #[serde(rename = "ref")]
    target: Option<String>,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resize {
    page_id: String,
    device: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Eval {
    page_id: String,
    script: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    page_id: String,
    #[serde(rename = "ref")]
    target: Option<String>,
    depth: Option<u32>,
    query: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Console {
    page_id: String,
    level: Option<String>,
    #[serde(default)]
    since: u64,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Network {
    page_id: String,
    #[serde(default)]
    since: u64,
    limit: Option<usize>,
    #[serde(rename = "filter")]
    condition: Option<String>,
}

/// The names a `filter` sees for each request.
const NETWORK_FIELDS: [&str; 5] = ["n", "method", "url", "status", "error"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Routes {
    page_id: String,
    routes: Vec<RouteArg>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteArg {
    url: String,
    #[serde(default = "ok_status")]
    status: u16,
    content_type: Option<String>,
    #[serde(default)]
    body: String,
}

fn ok_status() -> u16 {
    200
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    page_id: String,
    on: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Diff {
    page_id: String,
    shot: u64,
    #[serde(default)]
    full_page: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sizes {
    page_id: String,
    #[serde(default)]
    full_page: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Screenshot {
    page_id: String,
    #[serde(rename = "ref")]
    target: Option<String>,
    #[serde(default)]
    full_page: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inspect {
    page_id: Option<String>,
    #[serde(rename = "ref")]
    target: Option<String>,
    pick_id: Option<String>,
}

/// Runs the browser tool `name`: the MCP content of its answer, or the
/// text of a tool error. `None` when there is no such tool.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<Vec<Value>, String>> {
    let answer = match name {
        "browser_open" => open(core, caller, arguments).await,
        "browser_navigate" => navigate(core, caller, arguments).await,
        "browser_click" | "browser_type" | "browser_press_key" | "browser_wait_for" => {
            act(core, caller, name, arguments).await
        }
        "browser_hover" | "browser_tap" | "browser_scroll" | "browser_drag" | "browser_select"
        | "browser_point" | "browser_resize" => more(core, caller, name, arguments).await,
        "browser_eval" => eval(core, caller, arguments).await,
        "browser_close" => close(core, caller, arguments).await,
        "browser_snapshot" => snapshot(core, caller, arguments).await,
        "browser_console" => console(core, caller, arguments),
        "browser_network" => network(core, caller, arguments).await,
        "browser_screenshot" => screenshot(core, caller, arguments).await,
        "browser_sizes" => sizes(core, caller, arguments).await,
        "browser_metrics" => metrics(core, caller, arguments).await,
        "browser_audit" => audit(core, caller, arguments).await,
        "browser_diff" => diff(core, caller, arguments).await,
        "browser_record" => record(core, caller, arguments),
        "browser_route" => route(core, caller, arguments).await,
        "browser_inspect" => inspect(core, caller, arguments).await,
        _ => return crate::browser_data::call(core, caller, name, arguments).await,
    };
    Some(answer)
}

async fn open(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Open {
        url,
        width,
        height,
        device,
    } = parse(arguments)?;
    let device = device
        .map(|d| viewport(Some(&d), width, height))
        .transpose()?;
    let size = match (device, width, height) {
        (Some(d), _, _) => Some((d.width, d.height)),
        (None, None, None) => None,
        (None, w, h) => Some((w.unwrap_or(1280), h.unwrap_or(800))),
    };
    let mut page = core.browser_open(caller, url, size).await.map_err(failed)?;
    if let Some(device) = device {
        let emulate = PageAction::Emulate(device);
        page = match core.browser_act(caller, &page.id, emulate).await {
            Ok(page) => page,
            Err(e) => {
                // A page without its device is not the one asked for.
                let _ = core.browser_close(caller, &page.id).await;
                return Err(failed(e));
            }
        };
    }
    acted(core, caller, &page).await
}

/// The named device, with `width` and `height` over its own; without a
/// name, a desktop of that size.
fn viewport(
    device: Option<&str>,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<Viewport, String> {
    let named = device.unwrap_or("desktop");
    let mut viewport = Viewport::named(named)
        .ok_or_else(|| format!("{named} is not a device: phone, tablet or desktop"))?;
    viewport.width = width.unwrap_or(viewport.width);
    viewport.height = height.unwrap_or(viewport.height);
    if !(1..=4096).contains(&viewport.width) || !(1..=4096).contains(&viewport.height) {
        return Err("width and height are 1 to 4096".to_owned());
    }
    Ok(viewport)
}

/// `browser_hover`, `browser_tap`, `browser_scroll`, `browser_drag`,
/// `browser_select`, `browser_point` and `browser_resize`.
async fn more(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let mut expect = None;
    let (page, action) = match name {
        "browser_hover" => {
            let Target { page_id, target } = parse(arguments)?;
            (page_id, PageAction::Hover { target })
        }
        "browser_tap" => {
            let Tap {
                page_id,
                target,
                expect: said,
            } = parse(arguments)?;
            expect = said;
            (page_id, PageAction::Tap { target })
        }
        "browser_scroll" => {
            let Scroll {
                page_id,
                target,
                dx,
                dy,
            } = parse(arguments)?;
            let within = -MAX_SCROLL..=MAX_SCROLL;
            if !within.contains(&dx) || !within.contains(&dy) {
                return Err(format!("dx and dy are within {MAX_SCROLL} pixels"));
            }
            (page_id, PageAction::Scroll { target, dx, dy })
        }
        "browser_drag" => {
            let Drag { page_id, from, to } = parse(arguments)?;
            (page_id, PageAction::Drag { from, to })
        }
        "browser_select" => {
            let Select {
                page_id,
                target,
                values,
            } = parse(arguments)?;
            if values.is_empty() || values.len() > MAX_VALUES {
                return Err(format!("name 1 to {MAX_VALUES} values"));
            }
            if values.iter().any(|v| v.chars().count() > MAX_VALUE) {
                return Err(format!("a value is {MAX_VALUE} characters at most"));
            }
            (page_id, PageAction::Select { target, values })
        }
        "browser_point" => {
            let Point {
                page_id,
                target,
                note,
            } = parse(arguments)?;
            if note.chars().count() > MAX_NOTE {
                return Err(format!("a note is {MAX_NOTE} characters at most"));
            }
            if note.chars().any(ovra_core::untrusted::hides_text) {
                return Err("a note may not hold characters that hide text".to_owned());
            }
            (page_id, PageAction::Point { target, note })
        }
        _ => {
            let args: Resize = parse(arguments)?;
            let viewport = viewport(args.device.as_deref(), args.width, args.height)?;
            (args.page_id, PageAction::Emulate(viewport))
        }
    };
    let after = core
        .browser_press(caller, &PageId(page), action, expect.as_deref())
        .await
        .map_err(failed)?;
    acted(core, caller, &after).await
}

async fn navigate(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let args: Navigate = parse(arguments)?;
    let action = match (args.url, args.action) {
        (Some(url), None) => PageAction::Navigate { url },
        (None, Some(Step::Back)) => PageAction::Back,
        (None, Some(Step::Forward)) => PageAction::Forward,
        (None, Some(Step::Reload)) => PageAction::Reload,
        _ => return Err("name exactly one of url or action".to_owned()),
    };
    let page = PageId(args.page_id);
    let after = core
        .browser_act(caller, &page, action)
        .await
        .map_err(failed)?;
    acted(core, caller, &after).await
}

async fn act(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let mut expect = None;
    let (page, action) = match name {
        "browser_click" => {
            let args: Click = parse(arguments)?;
            expect = args.expect;
            let modifiers = args.modifiers.iter().fold(0, |bits, m| {
                bits | match m {
                    Modifier::Alt => 1,
                    Modifier::Control => 2,
                    Modifier::Meta => 4,
                    Modifier::Shift => 8,
                }
            });
            let action = PageAction::Click {
                target: args.target,
                button: args.button.unwrap_or(MouseButton::Left),
                double: args.double,
                modifiers,
            };
            (args.page_id, action)
        }
        "browser_type" => {
            let args: Type = parse(arguments)?;
            let action = PageAction::Type {
                target: args.target,
                text: args.text,
                submit: args.submit,
            };
            (args.page_id, action)
        }
        "browser_press_key" => {
            let Press { page_id, key } = parse(arguments)?;
            (page_id, PageAction::Press { key })
        }
        _ => {
            let args: WaitFor = parse(arguments)?;
            if args.timeout_ms > MAX_WAIT_MS {
                return Err(format!("timeout_ms is at most {MAX_WAIT_MS}"));
            }
            let action = PageAction::WaitFor {
                text: args.text,
                text_gone: args.text_gone,
                timeout: Duration::from_millis(args.timeout_ms),
            };
            (args.page_id, action)
        }
    };
    let after = core
        .browser_press(caller, &PageId(page), action, expect.as_deref())
        .await
        .map_err(failed)?;
    acted(core, caller, &after).await
}

async fn eval(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Eval { page_id, script } = parse(arguments)?;
    if !(1..=MAX_SCRIPT).contains(&script.chars().count()) {
        return Err(format!("a script is 1 to {MAX_SCRIPT} characters"));
    }
    let page = PageId(page_id);
    let info = core.browser_page(caller, &page).map_err(failed)?;
    let from = origin(&info.url);
    match core.browser_eval(caller, &page, script).await {
        Ok(answer) => Ok(content(&json!({ "result": untrusted(&from, &answer) }))),
        // What a script threw comes from the page; Ovra's own refusals do not.
        Err(e) if e.code == ErrorCode::BadRequest => Err(untrusted(&from, &failed(e))),
        Err(e) => Err(failed(e)),
    }
}

async fn close(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Page { page_id } = parse(arguments)?;
    let page = PageId(page_id);
    core.browser_close(caller, &page).await.map_err(failed)?;
    Ok(vec![text_block(format!("Closed {}.", page.0))])
}

async fn snapshot(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let args: Snapshot = parse(arguments)?;
    let page = PageId(args.page_id);
    let info = core.browser_page(caller, &page).map_err(failed)?;
    if args.query.as_ref().is_some_and(|q| q.len() > 200) {
        return Err("query is at most 200 bytes".to_owned());
    }
    let tree = core
        .browser_snapshot(
            caller,
            &page,
            args.target,
            args.depth,
            args.query.as_deref(),
        )
        .await
        .map_err(failed)?;
    let answer = json!({"page_id": page, "snapshot": untrusted(&origin(&info.url), &tree)});
    Ok(content(&answer))
}

fn console(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Console = parse(arguments)?;
    let page = PageId(args.page_id);
    let found = core
        .browser_console(caller, &page, args.since, limit(args.limit)?)
        .map_err(failed)?;
    let next = found.last().map_or(args.since, |e| e.n);
    let level = args.level.as_deref();
    let lines: Vec<String> = found
        .iter()
        .filter(|e| level.is_none_or(|l| e.level == l))
        .map(|e| {
            let mut line = format!("{} [{}] {}", e.n, e.level, e.text);
            for frame in e.stack.iter().take(STACK_SHOWN) {
                line.push_str("\n    at ");
                line.push_str(&at(frame));
            }
            line
        })
        .collect();
    entries(core, caller, &page, "messages", &lines, next)
}

/// The calls of a stack `browser_console` shows, innermost first.
const STACK_SHOWN: usize = 5;

/// One call as `function (src/cart.ts:42:7)`: the original file where a
/// source map says it, else the script as it ran.
fn at(frame: &ovra_core::protocol::browser::StackFrame) -> String {
    let place = match &frame.source {
        Some(s) => format!("{}:{}:{}", s.path, s.line, s.column),
        None => format!("{}:{}:{}", frame.url, frame.line, frame.column),
    };
    match frame.function.as_str() {
        "" => place,
        name => format!("{name} ({place})"),
    }
}

async fn network(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Network = parse(arguments)?;
    let page = PageId(args.page_id);
    let limit = limit(args.limit)?;
    // A filter reads further and keeps `limit` of what it holds for.
    let read = if args.condition.is_some() {
        crate::filter::SCANNED
    } else {
        limit
    };
    let mut found = core
        .browser_network(caller, &page, args.since, read)
        .map_err(failed)?;
    // Cleaned before the filter sees them: it could tell a key apart.
    let texts = found
        .iter()
        .flat_map(|e| [e.url.clone(), e.error.clone().unwrap_or_default()])
        .collect();
    let mut texts = core
        .browser_clean_texts(caller, texts)
        .await
        .map_err(failed)?
        .into_iter();
    for entry in &mut found {
        entry.url = texts.next().unwrap_or_default();
        let error = texts.next().unwrap_or_default();
        if entry.error.is_some() {
            entry.error = Some(error);
        }
    }
    let mut next = found.last().map_or(args.since, |e| e.n);
    let mut found = crate::filter::keep(
        core,
        args.condition.as_deref(),
        &NETWORK_FIELDS,
        found,
        |e| json!({"n": e.n, "method": e.method, "url": e.url, "status": e.status, "error": e.error}),
    )
    .await?;
    if found.len() > limit {
        found.truncate(limit);
        next = found.last().map_or(next, |e| e.n);
    }
    let lines: Vec<String> = found
        .iter()
        .map(|e| {
            let outcome = match (e.status, &e.error) {
                (_, Some(error)) => format!("failed: {error}"),
                (Some(status), None) => status.to_string(),
                (None, None) => "running".to_owned(),
            };
            format!("{} {} {} {outcome}", e.n, e.method, e.url)
        })
        .collect();
    entries(core, caller, &page, "requests", &lines, next)
}

fn limit(limit: Option<usize>) -> Result<usize, String> {
    let limit = limit.unwrap_or(DEFAULT_ENTRIES);
    if (1..=MAX_ENTRIES).contains(&limit) {
        Ok(limit)
    } else {
        Err(format!("limit is 1 to {MAX_ENTRIES}"))
    }
}

/// Console or network lines, one per entry, as data from the page.
fn entries(
    core: &Core,
    caller: &ToolCaller,
    page: &PageId,
    key: &str,
    lines: &[String],
    next: u64,
) -> Result<Vec<Value>, String> {
    let info = core.browser_page(caller, page).map_err(failed)?;
    let wrapped = untrusted(&origin(&info.url), &lines.join("\n"));
    Ok(content(&json!({ key: wrapped, "next": next })))
}

async fn screenshot(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let args: Screenshot = parse(arguments)?;
    let page = PageId(args.page_id);
    let (png, kept) = core
        .browser_screenshot(caller, &page, args.target, args.full_page)
        .await
        .map_err(failed)?;
    // The id lets the person's conversation show the same picture.
    let mut answer = kept
        .map(|id| content(&json!({ "shot": id })))
        .unwrap_or_default();
    answer.push(image_block(&png));
    Ok(answer)
}

/// `browser_route`: the page's made-up answers, checked here.
async fn route(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Routes = parse(arguments)?;
    if args.routes.len() > 20 {
        return Err("a page has 20 routes at most".to_owned());
    }
    let mut routes = Vec::new();
    for r in args.routes {
        if r.url.is_empty() || r.url.chars().count() > 2000 {
            return Err("a route's url is 1 to 2000 characters".to_owned());
        }
        if !(200..=599).contains(&r.status) {
            return Err("status is 200 to 599".to_owned());
        }
        if r.body.chars().count() > 100_000 {
            return Err("a body is 100000 characters at most".to_owned());
        }
        let content_type = r
            .content_type
            .unwrap_or_else(|| "application/json".to_owned());
        if !["application/json", "text/plain"].contains(&content_type.as_str()) {
            return Err("content_type is application/json or text/plain".to_owned());
        }
        routes.push(Route {
            url: r.url,
            status: r.status,
            content_type,
            body: r.body,
        });
    }
    let count = routes.len();
    core.browser_route(caller, &PageId(args.page_id), routes)
        .await
        .map_err(failed)?;
    Ok(content(&json!({ "routes": count })))
}

/// `browser_diff`: a new screenshot against an earlier one of the caller's.
async fn diff(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Diff = parse(arguments)?;
    let before = core.browser_kept_shot(caller, args.shot).map_err(failed)?;
    let page = PageId(args.page_id);
    let (png, kept) = core
        .browser_screenshot(caller, &page, None, args.full_page)
        .await
        .map_err(failed)?;
    let (was, now) = (crate::diff::size(&before)?, crate::diff::size(&png)?);
    if was != now {
        let sizes = json!({ "shot": kept, "before": [was.0, was.1], "after": [now.0, now.1],
            "note": "the sizes differ: take both at the same size to compare" });
        let mut answer = content(&sizes);
        answer.push(image_block(&png));
        return Ok(answer);
    }
    // Decoding and comparing take long for a large page: off the runtime.
    let (picture, areas, share) = tokio::task::spawn_blocking(move || {
        let (before, after) = (crate::diff::decode(&before)?, crate::diff::decode(&png)?);
        let (areas, share) = crate::diff::changed(&before, &after);
        let picture = if areas.is_empty() {
            png
        } else {
            crate::diff::outlined(after, &areas)?
        };
        Ok::<_, String>((picture, areas, share))
    })
    .await
    .map_err(|e| format!("the comparison stopped: {e}"))??;
    let changed = (share * 1000.0).round() / 10.0;
    let mut answer = content(&json!({ "shot": kept, "changed_percent": changed, "areas": areas }));
    answer.push(image_block(&picture));
    Ok(answer)
}

/// `browser_record`: starts or stops a recording for the person.
fn record(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Record = parse(arguments)?;
    let done = core
        .browser_record(caller, &PageId(args.page_id), args.on)
        .map_err(failed)?;
    Ok(content(&match done {
        None => json!({ "recording": true }),
        Some(info) => {
            json!({ "recording": false, "frames": info.frames, "ms": info.ms })
        }
    }))
}

/// `browser_audit`: the problems found, where and what as page data.
async fn audit(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Page = parse(arguments)?;
    let page = PageId(args.page_id);
    let info = core.browser_page(caller, &page).map_err(failed)?;
    let found = core.browser_audit(caller, &page).await.map_err(failed)?;
    let lines: Vec<String> = found
        .iter()
        .map(|f| match (f.element.is_empty(), f.text.is_empty()) {
            (true, _) => f.rule.clone(),
            (false, true) => format!("{} {}", f.rule, f.element),
            (false, false) => format!("{} {}: {}", f.rule, f.element, f.text),
        })
        .collect();
    let mut answer = json!({ "problems": found.len() });
    if !lines.is_empty() {
        answer["found"] = json!(untrusted(&origin(&info.url), &lines.join("\n")));
    }
    Ok(content(&answer))
}

/// `browser_metrics`: numbers the browser measured, so nothing to wrap.
async fn metrics(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Page = parse(arguments)?;
    let measured = core
        .browser_metrics(caller, &PageId(args.page_id))
        .await
        .map_err(failed)?;
    Ok(content(&json!(measured)))
}

/// `browser_sizes`: the page as each device, its last the desktop it stays at.
async fn sizes(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Sizes = parse(arguments)?;
    let page = PageId(args.page_id);
    let mut answer = Vec::new();
    let mut after = None;
    for device in ["phone", "tablet", "desktop"] {
        let size = viewport(Some(device), None, None)?;
        let shown = async {
            let page = core
                .browser_act(caller, &page, PageAction::Emulate(size))
                .await?;
            let shot = core
                .browser_screenshot(caller, &page.id, None, args.full_page)
                .await?;
            Ok::<_, ProtocolError>((page, shot))
        };
        let (now, (png, kept)) = match shown.await {
            Ok(shown) => shown,
            Err(e) if device == "desktop" => return Err(failed(e)),
            Err(e) => {
                // Back to the size the description promises, if it can.
                let desktop = viewport(Some("desktop"), None, None)?;
                let back = core.browser_act(caller, &page, PageAction::Emulate(desktop));
                let left = if back.await.is_ok() {
                    "desktop"
                } else {
                    device
                };
                return Err(format!(
                    "{}; the page is left at the {left} size",
                    failed(e)
                ));
            }
        };
        after = Some(now);
        answer.extend(content(&json!({ "device": device, "shot": kept })));
        answer.push(image_block(&png));
    }
    if let Some(after) = after {
        answer.extend(acted(core, caller, &after).await?);
    }
    Ok(answer)
}

async fn inspect(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Inspect = parse(arguments)?;
    let element = match (args.target, args.pick_id) {
        (Some(target), None) => ElementRef::Ref(target),
        (None, Some(pick)) => ElementRef::Pick(pick),
        _ => return Err("name exactly one of ref or pick_id".to_owned()),
    };
    if matches!(element, ElementRef::Ref(_)) && args.page_id.is_none() {
        return Err("a ref needs its page_id".to_owned());
    }
    let found = core
        .browser_inspect(caller, args.page_id.map(PageId), element)
        .await
        .map_err(failed)?;
    let shown = serde_json::to_string_pretty(&found.element).unwrap_or_default();
    let wrapped = untrusted(&origin(&found.element.url), &shown);
    let mut answer = content(&json!({ "element": wrapped }));
    if !found.png.is_empty() {
        answer.push(image_block(&found.png));
    }
    Ok(answer)
}

/// `scheme://host[:port]` of the page: the origin its content is from.
pub(crate) fn origin(url: &str) -> String {
    let start = url.find("://").map_or(0, |i| i + 3);
    let end = url[start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| start + i);
    url[..end].to_owned()
}

/// The page after an action, with the errors it logged since the agent
/// last heard of them and what changed in its tree since the agent last
/// read it, as data from the page: what the step did and may have broken.
async fn acted(core: &Core, caller: &ToolCaller, page: &PageInfo) -> Result<Vec<Value>, String> {
    let mut answer = page_json(page);
    // The action ran: a page closed meanwhile answers it without errors.
    if let Ok((errors, count)) = core.browser_new_errors(caller, &page.id)
        && count > 0
    {
        let lines: Vec<String> = errors
            .iter()
            .map(|e| format!("{} {}", e.n, e.text))
            .collect();
        answer["new_errors"] = json!(count);
        answer["errors"] = json!(untrusted(&origin(&page.url), &lines.join("\n")));
    }
    if let Some(changes) = core.browser_changes(caller, &page.id).await {
        answer["tree_changes"] = json!(untrusted(&origin(&page.url), &changes));
    }
    Ok(content(&answer))
}

/// A page's id, and its address and title as data from it.
pub(crate) fn page_json(page: &PageInfo) -> Value {
    let shown = format!("url: {}\ntitle: {}", page.url, page.title);
    json!({"page_id": page.id, "page": untrusted(&origin(&page.url), &shown)})
}

pub(crate) fn content(value: &Value) -> Vec<Value> {
    vec![text_block(text(value))]
}

fn text_block(text: String) -> Value {
    json!({"type": "text", "text": text})
}

/// A PNG as MCP image content.
pub(crate) fn image_block(png: &[u8]) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(png);
    json!({"type": "image", "data": data, "mimeType": "image/png"})
}
