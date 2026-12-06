//! Level 3's settings form: the fields an extension's manifest names, the
//! values the person set, and the values its screens and background run
//! get. A value is checked against its field when it is set and again
//! when it is read, so one an update no longer fits falls back to the
//! default and a field the update dropped is gone.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{Manifest, Setting, SettingKind};
use crate::protocol::ext::{ExtSetting, ExtSettingKind};
use crate::protocol::{ErrorCode, ProtocolError};

/// The value of `field` now: the person's, else the default.
fn value<'a>(field: &'a Setting, set: &'a BTreeMap<String, Value>) -> Option<&'a Value> {
    set.get(&field.key)
        .filter(|v| field.fits(v))
        .or(field.default.as_ref())
}

/// The form on the extension's page.
pub(super) fn form(m: &Manifest, set: &BTreeMap<String, Value>) -> Vec<ExtSetting> {
    m.settings
        .iter()
        .map(|s| ExtSetting {
            key: s.key.clone(),
            title: s.title.clone(),
            kind: match s.kind {
                SettingKind::Text => ExtSettingKind::Text,
                SettingKind::Number => ExtSettingKind::Number,
                SettingKind::Switch => ExtSettingKind::Switch,
                SettingKind::Choice => ExtSettingKind::Choice,
            },
            choices: s.choices.clone(),
            value: value(s, set).cloned().unwrap_or(Value::Null),
        })
        .collect()
}

/// What the extension's screens get: each field that has a value.
pub(super) fn values(
    m: &Manifest,
    set: &BTreeMap<String, Value>,
) -> serde_json::Map<String, Value> {
    m.settings
        .iter()
        .filter_map(|s| Some((s.key.clone(), value(s, set)?.clone())))
        .collect()
}

/// Sets `key` to `value` in `set`, keeping only the fields `m` names.
pub(super) fn set(
    m: &Manifest,
    set: &mut BTreeMap<String, Value>,
    key: &str,
    value: Value,
) -> Result<(), ProtocolError> {
    let Some(field) = m.settings.iter().find(|s| s.key == key) else {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("{} has no setting {key}", m.name),
        ));
    };
    if !field.fits(&value) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("\"{}\" does not take that value", field.title),
        ));
    }
    set.retain(|k, _| m.settings.iter().any(|s| &s.key == k));
    set.insert(key.to_owned(), value);
    Ok(())
}
