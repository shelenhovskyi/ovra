//! `secret("NAME")` in a script (`docs/specs/code-mode.md`, owner's choice
//! of 2026-12-07): a handle for one of the project's keys, never its value.
//! Ovra puts the value in place of the handle only as the text of a
//! `browser_type` on a page of the key's own host, over HTTPS, and only
//! when the session may use the key without asking. The page's origin then
//! counts as typed on by the person: scripts there ask first.

use serde_json::Value;

use crate::Core;
use crate::agents::AgentHost;
use crate::protocol::browser::PageId;
use crate::protocol::secrets::{SecretInfo, SecretValue};
use crate::services::ToolCaller;

/// The function a script calls for a handle.
pub(crate) const SECRET: &str = "secret";
/// The one tool a handle may go to.
pub(crate) const TYPES_IT: &str = "browser_type";

const OPEN: &str = "<ovra-secret:";
const CLOSE: char = '>';

/// The handle `secret(name="NAME")` returns for the project's key `NAME`.
pub(super) async fn handle(
    core: &Core,
    caller: &ToolCaller,
    arguments: &Value,
) -> Result<Value, String> {
    let name = arguments["name"]
        .as_str()
        .ok_or("secret takes name=\"NAME\", the key's name in Settings > Keys")?;
    find(core, caller, name).await?;
    Ok(Value::String(format!("{OPEN}{name}{CLOSE}")))
}

/// Whether any string in `value` holds a handle.
pub(super) fn holds_handle(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains(OPEN),
        Value::Array(items) => items.iter().any(holds_handle),
        Value::Object(fields) => fields
            .iter()
            .any(|(k, v)| k.contains(OPEN) || holds_handle(v)),
        _ => false,
    }
}

/// `arguments` of a `browser_type` call with the key in place of the
/// handle that is its whole `text`, once the key may go there; why not
/// otherwise. Runs as the script's call, so a key the person would be
/// asked about is refused.
pub(super) async fn put_in(
    core: &Core,
    caller: &ToolCaller,
    tool: &str,
    mut arguments: Value,
) -> Result<Value, String> {
    let only = || {
        format!(
            "a secret() handle goes only as the whole text of {TYPES_IT}, on a page of its key's own host"
        )
    };
    let name = match (tool, arguments["text"].as_str()) {
        (TYPES_IT, Some(text)) => text
            .strip_prefix(OPEN)
            .and_then(|rest| rest.strip_suffix(CLOSE))
            .filter(|name| !name.contains(OPEN))
            .map(str::to_owned)
            .ok_or_else(only)?,
        _ => return Err(only()),
    };
    if let Some(fields) = arguments.as_object()
        && fields.iter().any(|(k, v)| k != "text" && holds_handle(v))
    {
        return Err(only());
    }
    // Checked here, not only by the tool: a call that fails after the
    // page is marked for the key would leave that mark for other typing.
    if let Some(fields) = arguments.as_object()
        && let Some((odd, _)) = fields
            .iter()
            .find(|(k, _)| !["page_id", "ref", "text", "submit"].contains(&k.as_str()))
    {
        return Err(format!("{TYPES_IT} takes no {odd}"));
    }
    let page = PageId(
        arguments["page_id"]
            .as_str()
            .ok_or("page_id is missing")?
            .to_owned(),
    );
    let secret = find(core, caller, &name).await?;
    core.browser_may_type_key(caller, &page, &secret.host)
        .map_err(|e| e.message)?;
    let target = arguments["ref"].as_str().unwrap_or_default();
    if !core.browser_is_password(&page, target).await {
        return Err(format!(
            "a key is typed only into a password field; {target} is not one"
        ));
    }
    let host = AgentHost::new(
        caller.session.clone(),
        caller.project.clone(),
        core.sessions().clone(),
        core.sink(),
    );
    if !host.use_key(core, &secret).await {
        return Err(format!(
            "the {name} key is not allowed here without asking; have the person allow it, or type it directly"
        ));
    }
    let value = value(core, caller, &secret).await?;
    // Again, right before it is typed: the page may have moved meanwhile.
    core.browser_may_type_key(caller, &page, &secret.host)
        .map_err(|e| e.message)?;
    core.browser_typed_key(caller, &page).await;
    arguments["text"] = Value::String(value.expose().to_owned());
    Ok(arguments)
}

/// The project's key `name` that a page can take (not a simulator's).
async fn find(core: &Core, caller: &ToolCaller, name: &str) -> Result<SecretInfo, String> {
    let store = core.secrets_store();
    let project = caller.project.clone();
    let keys = crate::secrets::blocking(move || store.list(&project))
        .await
        .map_err(|e| e.message)?;
    keys.into_iter()
        .find(|k| k.name == name && !k.simulator && !k.host.is_empty())
        .ok_or_else(|| format!("the project has no key named {name} for a website"))
}

async fn value(
    core: &Core,
    caller: &ToolCaller,
    secret: &SecretInfo,
) -> Result<SecretValue, String> {
    let store = core.secrets_store();
    let (project, name) = (caller.project.clone(), secret.name.clone());
    crate::secrets::blocking(move || store.value(&project, &name))
        .await
        .map_err(|e| e.message)
}
