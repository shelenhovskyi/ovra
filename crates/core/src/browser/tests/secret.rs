//! A script's `secret()` (`code::secret`): a key typed only on its own
//! site, only when the session may use it unasked, and never read back.

use serde_json::{Value, json};

use super::{Fx, fx, next, ok, open};
use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::PageId;
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::{SecretInfo, SecretValue};
use crate::services::{BoxFuture, CodeHost, ElementRef, PageAction, Secrets, ToolCaller, ToolRole};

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
                    done.map(|_| json!({"typed": text})).map_err(|e| e.message)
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
    // What comes back to the script is cleaned of the value.
    assert!(
        typed_back
            .as_ref()
            .is_ok_and(|v| !v.to_string().contains(KEY)),
        "{typed_back:?}"
    );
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
    assert!(refused.is_err(), "{refused:?}");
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
