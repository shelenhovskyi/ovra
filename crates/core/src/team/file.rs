//! A project template's file, `.ovra/agents/<name>.md`: a `---` header like
//! a Claude subagent's, the instructions as the body.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::catalog::frontmatter;
use crate::protocol::ProtocolError;
use crate::protocol::agents::AgentKind;
use crate::protocol::team::{Does, Template};

/// A template with nothing set.
pub(super) fn empty() -> Template {
    Template {
        name: String::new(),
        agent: AgentKind::Claude,
        model: None,
        effort: None,
        does: Does::Builds,
        access: None,
        when: String::new(),
        instructions: String::new(),
        skills: Vec::new(),
        fallback: None,
    }
}

/// The template in `text`, named by its file `name`.
pub(super) fn parse(name: &str, text: &str) -> Result<Template, ProtocolError> {
    let (fields, body) = frontmatter::split(text);
    let mut template = Template {
        name: name.to_owned(),
        instructions: body.trim().to_owned(),
        ..empty()
    };
    for (key, value) in fields {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.as_str() {
            "agent" => template.agent = word(&key, value)?,
            "model" => template.model = Some(word(&key, value)?),
            "effort" => template.effort = Some(word(&key, value)?),
            "does" => template.does = word(&key, value)?,
            "access" => template.access = Some(word(&key, value)?),
            // `description` as Claude subagents write it.
            "when" | "description" => value.clone_into(&mut template.when),
            "skills" => {
                template.skills = value
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "fallback" => template.fallback = Some(value.to_owned()),
            _ => {}
        }
    }
    Ok(template)
}

fn word<T: DeserializeOwned>(key: &str, value: &str) -> Result<T, ProtocolError> {
    serde_json::from_value(serde_json::Value::String(value.to_owned())).map_err(|_| {
        ProtocolError::new(
            crate::protocol::ErrorCode::BadRequest,
            format!("{key}: \"{value}\" is not one Ovra knows"),
        )
    })
}

fn text_of<T: Serialize>(value: T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The file's text for `template`.
pub(super) fn render(template: &Template) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("agent: {}\n", text_of(template.agent)));
    out.push_str(&format!("does: {}\n", text_of(template.does)));
    if let Some(model) = template.model {
        out.push_str(&format!("model: {}\n", text_of(model)));
    }
    if let Some(effort) = template.effort {
        out.push_str(&format!("effort: {}\n", text_of(effort)));
    }
    if let Some(access) = template.access {
        out.push_str(&format!("access: {}\n", text_of(access)));
    }
    if !template.when.is_empty() {
        out.push_str(&format!("when: {}\n", quoted(&template.when)));
    }
    if !template.skills.is_empty() {
        out.push_str(&format!("skills: [{}]\n", template.skills.join(", ")));
    }
    if let Some(fallback) = &template.fallback {
        out.push_str(&format!("fallback: {fallback}\n"));
    }
    out.push_str("---\n");
    if !template.instructions.is_empty() {
        out.push('\n');
        out.push_str(&template.instructions);
        out.push('\n');
    }
    out
}

/// A one-line value that reads back as written: plain, unless the header's
/// reader would take its first character for something else.
fn quoted(value: &str) -> String {
    if !value.starts_with(['"', '\'', '[', '>', '|', '-', '#']) {
        return value.to_owned();
    }
    let quote = if value.contains('"') { '\'' } else { '"' };
    format!("{quote}{value}{quote}")
}
