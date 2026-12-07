//! Values between JSON (what Ovra's tools take and give) and Monty.

use monty_types::{MontyObject, ObjectRef};
use serde_json::Value;

/// A JSON value as a Python value: objects become dicts, arrays lists.
pub(crate) fn from_json(value: &Value) -> MontyObject {
    match value {
        Value::Null => MontyObject::none(),
        Value::Bool(b) => MontyObject::bool(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => MontyObject::int(i),
            None => MontyObject::float(n.as_f64().unwrap_or(f64::NAN)),
        },
        Value::String(s) => MontyObject::string(s.clone()),
        Value::Array(items) => MontyObject::list(items.iter().map(from_json)),
        Value::Object(fields) => MontyObject::dict(
            fields
                .iter()
                .map(|(k, v)| (MontyObject::string(k.clone()), from_json(v))),
        ),
    }
}

/// A Python value as JSON: lists, tuples and sets become arrays, dicts
/// objects (keys as text); anything without a JSON form, its `repr`.
pub(crate) fn to_json(value: &ObjectRef<'_>) -> Value {
    to_json_at(value, 0)
}

/// Deeper than this, a value is given as its `repr`.
const MAX_DEPTH: usize = 64;

fn to_json_at(value: &ObjectRef<'_>, depth: usize) -> Value {
    if depth > MAX_DEPTH {
        return Value::String(value.py_repr());
    }
    if value.type_name() == "NoneType" {
        return Value::Null;
    }
    if let Some(b) = value.as_bool() {
        return Value::Bool(b);
    }
    if let Some(i) = value.as_int() {
        return Value::from(i);
    }
    if value.type_name() == "float"
        && let Some(f) = value.as_float()
    {
        return serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number);
    }
    if let Some(s) = value.as_str() {
        return Value::String(s.to_owned());
    }
    if value.type_name() == "dict"
        && let Some(pairs) = value.pairs()
    {
        return Value::Object(
            pairs
                .iter()
                .map(|(k, v)| {
                    let key = k.as_str().map_or_else(|| k.py_repr(), str::to_owned);
                    (key, to_json_at(v, depth + 1))
                })
                .collect(),
        );
    }
    if let Some(items) = value.items() {
        return Value::Array(items.iter().map(|v| to_json_at(v, depth + 1)).collect());
    }
    Value::String(value.py_repr())
}
