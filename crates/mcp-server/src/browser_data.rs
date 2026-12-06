//! The `browser_*` tools that read and set what a page keeps and believes:
//! full requests, a HAR of them, conditions and storage. Everything from
//! the page reaches the agent wrapped as untrusted data from its origin.

use ovra_core::Core;
use ovra_core::protocol::browser::PageId;
use ovra_core::services::{
    Body, ColorScheme, Conditions, Profiling, RequestDetail, StorageKind, StorageOp, Throttle,
    ToolCaller,
};
use ovra_core::untrusted::untrusted;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::browser::{content, origin, page_json};
use crate::calls::{failed, parse};

/// The most requests `browser_har` lists, and how many without a `limit`.
const MAX_HAR: usize = 500;
const DEFAULT_HAR: usize = 100;
/// The longest storage key and value `browser_storage` takes.
const MAX_KEY: usize = 1000;
const MAX_VALUE: usize = 100_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    page_id: String,
    n: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Har {
    page_id: String,
    #[serde(default)]
    since: u64,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionsArgs {
    page_id: String,
    network: Option<Throttle>,
    cpu: Option<u8>,
    color_scheme: Option<ColorScheme>,
    #[serde(default)]
    reduced_motion: bool,
    locale: Option<String>,
    timezone: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Action {
    Get,
    Set,
    Clear,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Storage {
    page_id: String,
    action: Action,
    kind: StorageKind,
    key: Option<String>,
    value: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileArgs {
    page_id: String,
    kind: Profiling,
    seconds: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ComponentsArgs {
    page_id: String,
    query: Option<String>,
    depth: Option<u32>,
}

/// How deep `browser_components` goes without `depth`, and at most; the
/// longest `query`.
const DEFAULT_DEPTH: u32 = 30;
const MAX_DEPTH: u32 = 100;
const MAX_QUERY: usize = 100;

/// How long `browser_profile` watches without `seconds`, and at most.
const DEFAULT_SECONDS: u32 = 3;
const MAX_SECONDS: u32 = 30;

/// Runs the tool `name` if it is one of these.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<Vec<Value>, String>> {
    Some(match name {
        "browser_request" => request(core, caller, arguments).await,
        "browser_har" => har(core, caller, arguments).await,
        "browser_conditions" => conditions(core, caller, arguments).await,
        "browser_storage" => storage(core, caller, arguments).await,
        "browser_profile" => profile(core, caller, arguments).await,
        "browser_components" => components(core, caller, arguments).await,
        _ => return None,
    })
}

fn headers(list: &[(String, String)]) -> Value {
    let mut map = Map::new();
    for (name, value) in list {
        // A repeated header keeps every value, as HTTP joins them.
        match map.get_mut(name) {
            Some(Value::String(was)) => {
                was.push_str(", ");
                was.push_str(value);
            }
            _ => {
                map.insert(name.clone(), json!(value));
            }
        }
    }
    Value::Object(map)
}

fn body(body: Option<&Body>) -> Value {
    match body {
        None => Value::Null,
        Some(b) if b.binary => json!({"binary": true, "bytes": b.bytes}),
        Some(b) => json!({"text": b.text, "bytes": b.bytes, "cut": b.cut}),
    }
}

async fn request(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Request = parse(arguments)?;
    let page = PageId(args.page_id);
    let found = core
        .browser_request(caller, &page, args.n)
        .await
        .map_err(failed)?;
    let e = &found.entry;
    let detail = json!({
        "method": e.method,
        "url": e.url,
        "status": e.status,
        "error": e.error,
        "resource": found.resource,
        "sent_by": found.sender,
        "mime_type": found.mime_type,
        "took_ms": found.took_ms,
        "request_headers": headers(&found.request_headers),
        "response_headers": headers(&found.response_headers),
        "request_body": body(found.request_body.as_ref()),
        "response_body": body(found.response_body.as_ref()),
    });
    let shown = serde_json::to_string_pretty(&detail).unwrap_or_default();
    Ok(content(&json!({
        "n": e.n,
        // Data from where it went, not from where the page is now.
        "request": untrusted(&origin(&found.entry.url), &shown),
    })))
}

/// One HAR 1.2 entry, without bodies.
fn har_entry(r: &RequestDetail) -> Value {
    let pairs = |list: &[(String, String)]| -> Vec<Value> {
        list.iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect()
    };
    let started = r
        .started_ms
        .and_then(|ms| i64::try_from(ms).ok())
        .map(iso)
        .unwrap_or_default();
    json!({
        "startedDateTime": started,
        "time": r.took_ms.unwrap_or_default(),
        "request": {
            "method": r.entry.method,
            "url": r.entry.url,
            "headers": pairs(&r.request_headers),
        },
        "response": {
            "status": r.entry.status.unwrap_or_default(),
            "headers": pairs(&r.response_headers),
            "content": {"mimeType": r.mime_type},
            "_error": r.entry.error,
        },
        "_resourceType": r.resource,
        "_sentBy": r.sender,
    })
}

/// Milliseconds since the Unix epoch as an ISO 8601 UTC time.
fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        ms.rem_euclid(1000)
    )
}

async fn har(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Har = parse(arguments)?;
    let limit = args.limit.unwrap_or(DEFAULT_HAR);
    if !(1..=MAX_HAR).contains(&limit) {
        return Err(format!("limit is 1 to {MAX_HAR}"));
    }
    let page = PageId(args.page_id);
    let info = core.browser_page(caller, &page).map_err(failed)?;
    let found = core
        .browser_requests(caller, &page, args.since, limit)
        .await
        .map_err(failed)?;
    let next = found.last().map_or(args.since, |r| r.entry.n);
    let har = json!({"log": {
        "version": "1.2",
        "creator": {"name": "Ovra", "version": env!("CARGO_PKG_VERSION")},
        "entries": found.iter().map(har_entry).collect::<Vec<_>>(),
    }});
    let shown = serde_json::to_string(&har).unwrap_or_default();
    Ok(content(&json!({
        "har": untrusted(&origin(&info.url), &shown),
        "next": next,
    })))
}

/// A BCP 47 tag or an IANA zone: letters, digits and a few joiners.
fn plain(value: &str, joiners: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || joiners.contains(c))
}

async fn conditions(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let args: ConditionsArgs = parse(arguments)?;
    if args.cpu.is_some_and(|cpu| !(2..=20).contains(&cpu)) {
        return Err("cpu is 2 to 20 times slower".to_owned());
    }
    if args.locale.as_deref().is_some_and(|l| !plain(l, "-_", 35)) {
        return Err("locale is a language tag such as de-DE".to_owned());
    }
    if args
        .timezone
        .as_deref()
        .is_some_and(|t| !plain(t, "/_+-", 64))
    {
        return Err("timezone is an IANA name such as Asia/Tokyo".to_owned());
    }
    let geolocation = match (args.latitude, args.longitude) {
        (None, None) => None,
        (Some(lat), Some(lon))
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) =>
        {
            Some((lat, lon))
        }
        (Some(_), Some(_)) => return Err("latitude is -90 to 90, longitude -180 to 180".to_owned()),
        _ => return Err("give latitude and longitude together".to_owned()),
    };
    let wanted = Conditions {
        network: args.network,
        cpu: args.cpu,
        color_scheme: args.color_scheme,
        reduced_motion: args.reduced_motion,
        locale: args.locale,
        timezone: args.timezone,
        geolocation,
    };
    let page = core
        .browser_conditions(caller, &PageId(args.page_id), wanted)
        .await
        .map_err(failed)?;
    let mut answer = page_json(&page);
    answer["conditions"] = json!(page.conditions);
    Ok(content(&answer))
}

async fn storage(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: Storage = parse(arguments)?;
    if args
        .key
        .as_ref()
        .is_some_and(|k| k.is_empty() || k.chars().count() > MAX_KEY)
    {
        return Err(format!("a key is 1 to {MAX_KEY} characters"));
    }
    if args
        .value
        .as_ref()
        .is_some_and(|v| v.chars().count() > MAX_VALUE)
    {
        return Err(format!("a value is {MAX_VALUE} characters at most"));
    }
    let kind = args.kind;
    let op = match (args.action, args.key, args.value) {
        (Action::Get, key, None) => StorageOp::Get { kind, key },
        (Action::Set, Some(key), Some(value))
            if matches!(
                kind,
                StorageKind::Cookies | StorageKind::LocalStorage | StorageKind::SessionStorage
            ) =>
        {
            StorageOp::Set { kind, key, value }
        }
        (Action::Set, Some(_), Some(_)) => {
            return Err("set works for cookies, local_storage and session_storage".to_owned());
        }
        (Action::Set, _, _) => return Err("set needs a key and a value".to_owned()),
        (Action::Clear, None, None) => StorageOp::Clear { kind },
        _ => return Err("only set takes a value; clear takes no key".to_owned()),
    };
    let page = PageId(args.page_id);
    let info = core.browser_page(caller, &page).map_err(failed)?;
    let read = core
        .browser_storage(caller, &page, op)
        .await
        .map_err(failed)?;
    if read.is_empty() {
        return Ok(content(&json!({"done": true})));
    }
    Ok(content(
        &json!({ "stored": untrusted(&origin(&info.url), &read) }),
    ))
}

async fn profile(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let args: ProfileArgs = parse(arguments)?;
    let seconds = args.seconds.unwrap_or(DEFAULT_SECONDS);
    if !(1..=MAX_SECONDS).contains(&seconds) {
        return Err(format!("seconds is 1 to {MAX_SECONDS}"));
    }
    let page = PageId(args.page_id);
    // The page's origin as it was profiled, should it move on meanwhile.
    let info = core.browser_page(caller, &page).map_err(failed)?;
    let found = core
        .browser_profile(caller, &page, args.kind, seconds)
        .await
        .map_err(failed)?;
    let unit = match found.kind {
        Profiling::Cpu => "ms",
        Profiling::Heap => "bytes",
    };
    let mut lines = vec![format!("own {unit}, with calls {unit}, function (place)")];
    for line in &found.top {
        let place = match &line.source {
            Some(s) => format!("{}:{}:{}", s.path, s.line, s.column),
            None => format!("{}:{}:{}", line.url, line.line, line.column),
        };
        let function = if line.function.is_empty() {
            "(anonymous)"
        } else {
            &line.function
        };
        lines.push(format!(
            "{}, {}, {function} ({place})",
            line.own, line.total
        ));
    }
    let mut answer = json!({
        "took_ms": found.took_ms,
        "functions": untrusted(&origin(&info.url), &lines.join("\n")),
    });
    if let Some((used, total)) = found.heap {
        answer["heap"] = json!({"used_bytes": used, "total_bytes": total});
    }
    Ok(content(&answer))
}

async fn components(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let args: ComponentsArgs = parse(arguments)?;
    let depth = args.depth.unwrap_or(DEFAULT_DEPTH);
    if !(1..=MAX_DEPTH).contains(&depth) {
        return Err(format!("depth is 1 to {MAX_DEPTH}"));
    }
    if args
        .query
        .as_ref()
        .is_some_and(|q| q.chars().count() > MAX_QUERY)
    {
        return Err(format!("a query is {MAX_QUERY} characters at most"));
    }
    let page = PageId(args.page_id);
    let info = core.browser_page(caller, &page).map_err(failed)?;
    let from = origin(&info.url);
    match core
        .browser_components(caller, &page, args.query.as_deref(), depth)
        .await
    {
        Ok(tree) => Ok(content(&json!({ "components": untrusted(&from, &tree) }))),
        // What the page made the script throw comes from the page.
        Err(e) if e.code == ovra_core::protocol::ErrorCode::BadRequest => {
            Err(untrusted(&from, &failed(e)))
        }
        Err(e) => Err(failed(e)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn epoch_milliseconds_become_iso_times() {
        assert_eq!(super::iso(1_765_044_000_123), "2025-12-06T18:00:00.123Z");
        assert_eq!(super::iso(0), "1970-01-01T00:00:00.000Z");
    }
}
