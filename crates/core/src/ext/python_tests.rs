use super::*;

fn tool(uses: serde_json::Value) -> AgentTool {
    serde_json::from_value(serde_json::json!({
        "name": "t", "description": "d", "python": "t.py", "uses": uses,
        "inputs": [{"name": "limit", "type": "number"}, {"name": "q"}]
    }))
    .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn the_preamble_gives_only_the_used_functions_then_the_inputs() {
    let (names, lines) = preamble(&tool(serde_json::json!(["logs"])));
    assert_eq!(names, ["ovra_inputs", "ovra_logs"]);
    insta::assert_snapshot!(lines, @r#"
    def logs(source=None, level=None, grep=None, limit=100):
        return ovra_logs(source=source, level=level, grep=grep, limit=limit)
    ovra_in = ovra_inputs()
    limit = ovra_in["limit"]
    q = ovra_in["q"]
    "#);
}

#[test]
fn a_number_input_reaches_the_script_as_a_number() {
    let t = tool(serde_json::json!([]));
    let values = [("limit", "7"), ("q", "7")]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    assert_eq!(
        input_values(&t, &values),
        serde_json::json!({"limit": 7, "q": "7"})
    );
}
