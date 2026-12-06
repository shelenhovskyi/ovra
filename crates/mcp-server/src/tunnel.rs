//! The `tunnel_*` tools (`docs/specs/tunnels.md`): a public link to one of
//! the agent's running dev servers, through the person's own `cloudflared`
//! or `ngrok`. `Core::tunnel_open` asks the person unless the project's
//! switch (the `PublicLink` rule) is on.

use ovra_core::Core;
use ovra_core::services::ToolCaller;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{failed, parse};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Server {
    server: String,
}

/// Runs the tunnel tool `name`; `None` when there is no such tool.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "tunnel_open" => open(core, caller, arguments).await,
        "tunnel_close" => close(core, caller, arguments).await,
        _ => return None,
    })
}

async fn open(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Server { server } = parse(arguments)?;
    let link = core.tunnel_open(caller, &server).await.map_err(failed)?;
    Ok(json!({"server": link.name, "url": link.url}).to_string())
}

async fn close(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Server { server } = parse(arguments)?;
    core.tunnel_close(caller, &server).await.map_err(failed)?;
    Ok(json!({"closed": server}).to_string())
}
