//! A script's `secret()` (`code::secret`): a key typed only on its own
//! site, only when the session may use it unasked, and never read back.

use serde_json::{Value, json};

use super::{Fx, fx, next, ok, open};
use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::PageId;
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::{SecretInfo, SecretValue};
use crate::services::{BoxFuture, CodeHost, PageAction, Secrets, ToolCaller, ToolRole};

const KEY: &str = "ghp_value";

fn me() -> ToolCaller {
    ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

/// Types for `browser_type` as the MCP tool would, and answers what the
/// page shows after it; reads the page for `browser_snapshot`.
struct Browser(Core);

impl CodeHost for Browser {
    fn call<'a>(&'a self, name: &'a str, arguments: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let page = PageId(arguments["page_id"].as_str().unwrap_or("").to_owned());
            match name {
                "browser_type" => {
                    let text = arguments["text"].as_str().unwrap_or("").to_owned();
                    let action = PageAction::Type {
                        target: "e1".into(),
                        text: text.clone(),
                        submit: false,
                    };
                    let done = self.0.browser_act(&me(), &page, action).await;
                    done.map_err(|e| e.message)?;
                    // As the MCP tool answers: cleaned for the session.
                    let items = vec![json!({"type": "text", "text": format!("typed {text}")})];
                    let items = self.0.browser_clean(&me(), items).await;
                    Ok(items[0]["text"].clone())
                }
                _ => Err(format!("{name} is not in this test")),
            }
        })
    }
}

/// A worker `s1` with the GitHub key for `api.github.com`, used unasked
/// when `unasked`, and a page of `url` it opened (asked and allowed).
async fn world(url: &str, unasked: bool) -> (Fx, PageId) {
    let f = fx(true).await;
    let key = SecretInfo {
        simulator: false,
        name: "github".into(),
        host: "api.github.com".into(),
        header: "Authorization".into(),
        prefix: "Bearer ".into(),
        variable: None,
    };
    let p1 = ProjectId("p1".into());
    f.secrets
        .set(&p1, key, SecretValue::new(KEY))
        .unwrap_or_else(|e| panic!("{e}"));
    if unasked {
        let got = ok(
            &f.core,
            json!({"method": "policy.get", "params": {"project": "p1"}}),
        )
        .await;
        let mut policy = serde_json::to_value(got).unwrap_or_else(|e| panic!("{e}"));
        let mut policy = policy.get_mut("data").map(Value::take).unwrap_or(policy);
        if let Some(rules) = policy["rules"].as_array_mut() {
            rules.push(json!({"tool": "UseKey", "match": "github", "action": "auto"}));
        }
        let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}});
        ok(&f.core, set).await;
    }
    password_field(&f, true);
    let launched = f.core.sessions().find(&me().session, |s| {
        let cwd = s.launch().map(|l| l.cwd).unwrap_or_default();
        s.set_launch(crate::agents::Launch {
            cwd,
            tools: Some(ToolRole::Worker),
        });
    });
    assert!(launched.is_ok());
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let url = url.to_owned();
    let opening = tokio::spawn(async move { open(&core, &url).await });
    let (page, origin) = next(&mut rx, super::asked).await;
    let allow = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": origin, "allow": true}});
    ok(&f.core, allow).await;
    let page = opening
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| panic!("not opened"))
        .id;
    (f, page)
}

/// The fake page's elements are a password field, or a text box.
fn password_field(f: &Fx, password: bool) {
    let mut element = super::pick("", "");
    element["tag"] = json!("input");
    element["attributes"] = json!({"type": if password { "password" } else { "text" }});
    *crate::browser::lock(&f.browser.element) = serde_json::from_value(element).ok();
}

async fn run(f: &Fx, code: &str) -> Result<Value, String> {
    let functions = ["browser_type".to_owned(), "browser_snapshot".to_owned()];
    let host = Browser(f.core.clone());
    f.core.run_code(&me(), code, &functions, &host).await.result
}

fn typed(f: &Fx, page: &PageId) -> Vec<String> {
    f.browser
        .page(page)
        .map(|p| p.actions)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| match a {
            PageAction::Type { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

fn script_asked(event: crate::protocol::Event) -> Option<String> {
    match event {
        crate::protocol::Event::Browser(
            crate::protocol::browser::BrowserEvent::NavigationAsked {
                origin,
                script: true,
                ..
            },
        ) => Some(origin),
        _ => None,
    }
}

fn type_key(page: &PageId) -> String {
    format!(
        "browser_type {}",
        json!({"page_id": page.0, "ref": "e1", "text": "<ovra-secret:github>"})
    )
}

#[tokio::test]
async fn a_key_is_typed_on_its_own_site_and_never_read_back() {
    let (f, page) = world("https://api.github.com/login", true).await;
    // The script gets a handle, not the value.
    assert_eq!(
        run(&f, "secret {\"name\": \"github\"}").await,
        Ok(json!("<ovra-secret:github>"))
    );
    let typed_back = run(&f, &type_key(&page)).await;
    assert_eq!(typed(&f, &page), [KEY]);
    // What the tool answers the script is cleaned of the value.
    assert_eq!(typed_back, Ok(json!("typed [redacted]")));
    // The agent's own browser tools answer without it from now on.
    let items = vec![json!({"type": "text", "text": format!("value={KEY}")})];
    let cleaned = f.core.browser_clean(&me(), items).await;
    assert!(!cleaned[0]["text"].to_string().contains(KEY), "{cleaned:?}");
    // The page counts as typed on: a script there asks the person.
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let p = page.clone();
    let eval = tokio::spawn(async move { core.browser_eval(&me(), &p, "return 1".into()).await });
    let asked = next(&mut rx, script_asked).await;
    assert_eq!(asked, "https://api.github.com");
    eval.abort();
}

#[tokio::test]
async fn a_key_goes_nowhere_but_its_site_and_browser_type() {
    let (f, page) = world("https://evil.example.com/", true).await;
    let elsewhere = run(&f, &type_key(&page)).await;
    assert!(
        elsewhere
            .as_ref()
            .is_err_and(|e| e.contains("only to a page of https://api.github.com")),
        "{elsewhere:?}"
    );
    // A handle in any other argument or tool is refused before it runs.
    let in_url = format!(
        "browser_type {}",
        json!({"page_id": page.0, "ref": "e1", "text": "x <ovra-secret:github>"})
    );
    let other = format!(
        "browser_snapshot {}",
        json!({"page_id": page.0, "ref": "<ovra-secret:github>"})
    );
    for code in [in_url, other] {
        let refused = run(&f, &code).await;
        assert!(
            refused
                .as_ref()
                .is_err_and(|e| e.contains("only as the whole text of browser_type")),
            "{refused:?}"
        );
    }
    assert!(typed(&f, &page).is_empty());
}

#[tokio::test]
async fn a_key_the_person_would_be_asked_about_is_not_typed() {
    let (f, page) = world("https://api.github.com/login", false).await;
    let mut rx = f.core.subscribe();
    let refused = run(&f, &type_key(&page)).await;
    assert_eq!(
        refused,
        Err(format!("ToolError: {}", crate::code::NEEDS_THE_PERSON))
    );
    assert!(typed(&f, &page).is_empty());
    while let Ok(event) = rx.try_recv() {
        assert!(
            !matches!(
                event,
                crate::protocol::Event::Permissions(
                    crate::protocol::permissions::PermissionsEvent::Requested(_)
                )
            ),
            "{event:?}"
        );
    }
}

#[tokio::test]
async fn no_key_is_typed_where_the_agents_own_code_ran() {
    let (f, page) = world("https://api.github.com/login", true).await;
    let ran = f.core.browser_eval(&me(), &page, "return 1".into()).await;
    assert!(ran.is_ok(), "{ran:?}");
    let refused = run(&f, &type_key(&page)).await;
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.contains("your own code ran on https://api.github.com")),
        "{refused:?}"
    );
    assert!(typed(&f, &page).is_empty());
}

#[tokio::test]
async fn a_picture_of_a_page_a_key_was_typed_on_asks_the_person() {
    let (f, page) = world("https://api.github.com/login", true).await;
    assert!(run(&f, &type_key(&page)).await.is_ok());
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let p = page.clone();
    let shot = tokio::spawn(async move { core.browser_screenshot(&me(), &p, None, false).await });
    let asked = next(&mut rx, script_asked).await;
    assert_eq!(asked, "https://api.github.com");
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": asked, "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let refused = shot.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(refused.is_err());
}

#[tokio::test]
async fn a_key_inside_json_inside_json_is_cleaned_too() {
    let (f, page) = world("https://api.github.com/login", true).await;
    let odd = SecretInfo {
        simulator: false,
        name: "odd".into(),
        host: "api.github.com".into(),
        header: "Authorization".into(),
        prefix: String::new(),
        variable: None,
    };
    let p1 = ProjectId("p1".into());
    f.secrets
        .set(&p1, odd, SecretValue::new("a\"b\\c"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(run(&f, &type_key(&page)).await.is_ok());
    let body = json!({"body": json!({"token": "a\"b\\c"}).to_string()}).to_string();
    let items = vec![json!({"type": "text", "text": body})];
    let cleaned = f.core.browser_clean(&me(), items).await;
    let text = cleaned[0]["text"].as_str().unwrap_or_default();
    let once = serde_json::to_string("a\"b\\c").unwrap_or_default();
    let twice = serde_json::to_string(&once).unwrap_or_default();
    let twice = &twice[1..twice.len() - 1];
    assert!(text.contains("[redacted]") && !twice.contains("[redacted]"));
    assert!(!text.contains(twice) && !text.contains("a\\\"b"), "{text}");
    assert!(text.contains("[redacted]"), "{text}");
}

#[tokio::test]
async fn a_picture_of_an_element_a_key_was_typed_on_asks_too() {
    use crate::services::ElementRef;
    let (f, page) = world("https://api.github.com/login", true).await;
    let element = ElementRef::Ref("e1".into());
    let before = f
        .core
        .browser_inspect(&me(), Some(page.clone()), element)
        .await;
    assert!(before.is_ok_and(|found| !found.png.is_empty()));
    assert!(run(&f, &type_key(&page)).await.is_ok());
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let p = page.clone();
    let inspect = tokio::spawn(async move {
        core.browser_inspect(&me(), Some(p), ElementRef::Ref("e1".into()))
            .await
    });
    let asked = next(&mut rx, script_asked).await;
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": asked, "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let found = inspect.await.unwrap_or_else(|e| panic!("{e}"));
    // The element, without what could show the key.
    assert!(found.is_ok_and(|found| {
        found.png.is_empty()
            && found.element.html.is_empty()
            && found.element.text.is_empty()
            && !found.element.attributes.contains_key("value")
    }));
}

#[tokio::test]
async fn a_key_in_a_url_or_a_form_body_is_cleaned_too() {
    let (f, page) = world("https://api.github.com/login", true).await;
    let odd = SecretInfo {
        simulator: false,
        name: "odd".into(),
        host: "api.github.com".into(),
        header: "Authorization".into(),
        prefix: String::new(),
        variable: None,
    };
    let p1 = ProjectId("p1".into());
    f.secrets
        .set(&p1, odd, SecretValue::new("a b+c/d!"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(run(&f, &type_key(&page)).await.is_ok());
    for form in ["?k=a%20b%2Bc%2Fd!", "k=a+b%2Bc%2Fd%21"] {
        let items = vec![json!({"type": "text", "text": form})];
        let cleaned = f.core.browser_clean(&me(), items).await;
        assert_eq!(
            cleaned[0]["text"]
                .as_str()
                .map(|t| t.contains("[redacted]")),
            Some(true),
            "{form}: {cleaned:?}"
        );
    }
}

#[tokio::test]
async fn the_log_reads_a_pages_console_without_the_key() {
    use crate::protocol::logs::LogQuery;
    let (f, page) = world("https://api.github.com/login", true).await;
    assert!(run(&f, &type_key(&page)).await.is_ok());
    f.browser.with_page(&page, |p| {
        p.console.push(crate::services::ConsoleEntry {
            n: 1,
            level: "log".into(),
            text: format!("token {KEY}"),
            stack: Vec::new(),
        });
    });
    let read = |grep: Option<&str>| {
        let query = LogQuery {
            grep: grep.map(str::to_owned),
            ..LogQuery::default()
        };
        let core = f.core.clone();
        async move {
            let page = core
                .logs_read(&me(), &query, std::time::Duration::ZERO)
                .await;
            page.unwrap_or_else(|e| panic!("{e}"))
                .entries
                .into_iter()
                .map(|e| e.text)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(read(None).await, ["token [redacted]"]);
    // A search for part of the key finds nothing.
    assert!(read(Some("ghp_v")).await.is_empty());
}

#[tokio::test]
async fn no_key_is_typed_where_the_agent_set_storage() {
    use crate::services::{StorageKind, StorageOp};
    let (f, page) = world("https://api.github.com/login", true).await;
    let set = StorageOp::Set {
        kind: StorageKind::LocalStorage,
        key: "k".into(),
        value: "v".into(),
    };
    let done = f.core.browser_storage(&me(), &page, set).await;
    assert!(done.is_ok(), "{done:?}");
    let refused = run(&f, &type_key(&page)).await;
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.contains("your own code ran on https://api.github.com")),
        "{refused:?}"
    );
    assert!(typed(&f, &page).is_empty());
}

#[tokio::test]
async fn a_key_is_typed_only_into_a_password_field() {
    let (f, page) = world("https://api.github.com/login", true).await;
    password_field(&f, false);
    let refused = run(&f, &type_key(&page)).await;
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.contains("only into a password field")),
        "{refused:?}"
    );
    assert!(typed(&f, &page).is_empty());
}

#[tokio::test]
async fn no_copy_or_text_wait_where_a_key_was_typed_unless_allowed() {
    use std::time::Duration;
    let (f, page) = world("https://api.github.com/login", true).await;
    assert!(run(&f, &type_key(&page)).await.is_ok());
    let wait = PageAction::WaitFor {
        text: Some("ghp".into()),
        text_gone: None,
        timeout: Duration::ZERO,
    };
    let copy = PageAction::Press {
        key: "Control+c".into(),
    };
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let p = page.clone();
    let acting = tokio::spawn(async move { core.browser_act(&me(), &p, copy).await });
    let asked = next(&mut rx, script_asked).await;
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": asked, "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let done = acting.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(done.is_err_and(|e| e.message.contains("did not allow scripts")));
    // The answer stands for the origin: a wait, an edit, more typing and
    // a drag there are refused at once.
    let edits = [
        wait,
        PageAction::Press {
            key: "Backspace".into(),
        },
        PageAction::Type {
            target: "e1".into(),
            text: "x".into(),
            submit: false,
        },
        PageAction::Drag {
            from: "e2".into(),
            to: "e1".into(),
        },
    ];
    for action in edits {
        let done = f.core.browser_act(&me(), &page, action).await;
        assert!(done.is_err_and(|e| e.message.contains("did not allow scripts")));
    }
    // Other keys go as before.
    for key in ["Tab", "Enter"] {
        let press = PageAction::Press { key: key.into() };
        assert!(f.core.browser_act(&me(), &page, press).await.is_ok());
    }
}

#[tokio::test]
async fn request_rows_are_cleaned_before_a_filter_sees_them() {
    let (f, page) = world("https://api.github.com/login", true).await;
    assert!(run(&f, &type_key(&page)).await.is_ok());
    let rows = vec![format!("https://api.github.com/s?q={KEY}"), String::new()];
    let cleaned = f.core.browser_clean_texts(&me(), rows).await;
    assert_eq!(
        cleaned.ok(),
        Some(vec![
            "https://api.github.com/s?q=[redacted]".to_owned(),
            String::new()
        ])
    );
}

#[tokio::test(start_paused = true)]
async fn a_log_wait_does_not_end_on_a_line_only_the_key_matches() {
    use crate::protocol::logs::LogQuery;
    let (f, page) = world("https://api.github.com/login", true).await;
    assert!(run(&f, &type_key(&page)).await.is_ok());
    f.browser.with_page(&page, |p| {
        p.console.push(crate::services::ConsoleEntry {
            n: 1,
            level: "log".into(),
            text: format!("token {KEY}"),
            stack: Vec::new(),
        });
    });
    let query = LogQuery {
        grep: Some("ghp_v".into()),
        since: Some(0),
        ..LogQuery::default()
    };
    let started = tokio::time::Instant::now();
    let wait = std::time::Duration::from_secs(5);
    let read = f.core.logs_read(&me(), &query, wait).await;
    assert!(read.is_ok_and(|page| page.entries.is_empty()));
    assert!(started.elapsed() >= wait);
}

#[tokio::test]
async fn a_snapshot_where_a_key_was_typed_hides_the_fields_values() {
    let (f, page) = world("https://api.github.com/login", true).await;
    let tree = "textbox \"Password\" [ref=e1] [value=\"ghp_valu\\\"e]\"] [focused]\nbutton \"[value=\\\"x\\\"]\" [ref=e2]";
    f.browser.with_page(&page, |p| p.snapshot = tree.into());
    let before = f
        .core
        .browser_snapshot(&me(), &page, None, None, None)
        .await;
    assert_eq!(before.ok().as_deref(), Some(tree));
    assert!(run(&f, &type_key(&page)).await.is_ok());
    let after = f
        .core
        .browser_snapshot(&me(), &page, None, None, None)
        .await;
    assert_eq!(
        after.ok().as_deref(),
        Some(
            "textbox \"Password\" [ref=e1] [value hidden] [focused]\nbutton \"[value=\\\"x\\\"]\" [ref=e2]"
        )
    );
}

#[test]
fn a_name_ending_like_a_value_does_not_hide_the_real_one() {
    let tree = "- textbox \"Pw [value=\" [value=\"hunter2\"] [ref=e3]\n- textbox [value=\"a\\\"]b\"] [ref=e4]";
    assert_eq!(
        super::super::tools::tests_without_values(tree),
        "- textbox \"Pw [value=\" [value hidden] [ref=e3]\n- textbox [value hidden] [ref=e4]"
    );
}

#[tokio::test]
async fn a_secret_type_with_an_odd_field_leaves_no_way_to_type_unasked() {
    let (f, page) = world("https://api.github.com/login", true).await;
    let odd = format!(
        "browser_type {}",
        json!({"page_id": page.0, "ref": "e1", "text": "<ovra-secret:github>", "x": 1})
    );
    let refused = run(&f, &odd).await;
    assert!(
        refused.as_ref().is_err_and(|e| e.contains("takes no x")),
        "{refused:?}"
    );
    assert!(typed(&f, &page).is_empty());
}

#[tokio::test]
async fn a_query_cannot_test_guesses_at_a_key_the_page_shows() {
    let (f, page) = world("https://api.github.com/login", true).await;
    assert!(run(&f, &type_key(&page)).await.is_ok());
    let tree = format!("- text \"Your token: {KEY}\"\n- button \"Copy\" [ref=e2]");
    f.browser.with_page(&page, |p| p.snapshot = tree);
    let ask = |query: &'static str| {
        let f = &f;
        let page = &page;
        async move {
            f.core
                .browser_snapshot(&me(), page, None, None, Some(query))
                .await
                .unwrap_or_else(|e| panic!("{e}"))
        }
    };
    let guess = ask(&KEY[..6]).await;
    assert_eq!(
        guess,
        format!("Nothing on the page holds {:?}.\n", &KEY[..6])
    );
    assert_eq!(ask("Your token").await.contains(KEY), false);
}

#[test]
fn a_masked_password_keeps_its_ref_where_values_are_hidden() {
    let tree = "- textbox \"New\" [value=\"(password, filled)\"] [ref=e5]";
    assert_eq!(
        super::super::tools::tests_without_values(tree),
        "- textbox \"New\" [value hidden] [ref=e5]"
    );
}
