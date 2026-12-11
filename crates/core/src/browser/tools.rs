//! What the `browser_*` IDE tools do, for `ovra-mcp-server` (task B.C).
//! Every role gets them, each for the caller's own session's pages only.
//! What they return comes from the page: the tools wrap it as data.

use super::{Result, navigation, page_not_found, pages, picks};
use crate::Core;
use crate::protocol::browser::{ConsoleLine, RecordingInfo};
use crate::protocol::browser::{PageId, PageInfo};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{
    AuditFinding, Conditions, ConsoleEntry, ElementRef, Inspected, NetworkEntry, PageAction,
    PageMetrics, Profile, Profiling, RequestDetail, Route, StorageKind, StorageOp, ToolCaller,
};

/// The script `browser_components` runs.
const COMPONENTS: &str = include_str!("components.js");

/// The most new errors an action's answer shows.
const NEW_ERRORS: usize = 5;
/// Console messages read at once for them: as many as a page keeps.
const CONSOLE_KEPT: usize = 1000;
/// The errors and warnings the strip under Preview gets at most.
const PROBLEMS_SHOWN: usize = 50;

/// The errors and warnings `page` logged after line `since`, the latest
/// [`PROBLEMS_SHOWN`], for the person (`browser.console`).
pub(super) fn problems(
    browser: &dyn crate::services::Browser,
    page: &PageId,
    since: u64,
) -> Result<Vec<ConsoleLine>> {
    let logged = browser.console(page, since, CONSOLE_KEPT)?;
    let lines: Vec<ConsoleLine> = logged
        .into_iter()
        .filter(|e| e.level == "error" || e.level == "warning")
        .map(|e| ConsoleLine {
            n: e.n,
            level: e.level,
            text: e.text,
            stack: e.stack,
        })
        .collect();
    Ok(lines[lines.len().saturating_sub(PROBLEMS_SHOWN)..].to_vec())
}

/// Words in a header's name that mark its value as a credential: the
/// agent sees that it was sent, never what. `Proxy-Authorization` carries
/// the sandbox bridge's token.
const SECRET_WORDS: [&str; 9] = [
    "auth", "token", "key", "secret", "session", "csrf", "xsrf", "cookie", "password",
];

/// What a hidden value reads as.
const HIDDEN: &str = "(hidden)";

fn secret_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    SECRET_WORDS.iter().any(|w| name.contains(w))
}

/// `detail` with the values of credential headers replaced.
fn hide_credentials(mut detail: RequestDetail) -> RequestDetail {
    for (name, value) in detail
        .request_headers
        .iter_mut()
        .chain(detail.response_headers.iter_mut())
    {
        if secret_header(name) {
            *value = HIDDEN.to_owned();
        }
    }
    detail
}

/// The cookies `storage` read (an array of objects), each value hidden;
/// anything else is refused rather than passed on.
fn hide_cookie_values(read: &str) -> Result<String> {
    let mut cookies: Vec<serde_json::Map<String, serde_json::Value>> = serde_json::from_str(read)
        .map_err(|_| {
        ProtocolError::new(
            ErrorCode::Internal,
            "the browser's cookies could not be read",
        )
    })?;
    for cookie in &mut cookies {
        if cookie.contains_key("value") {
            cookie.insert("value".to_owned(), HIDDEN.into());
        }
    }
    serde_json::to_string(&cookies)
        .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))
}

impl Core {
    /// `browser_open`: a new page of the caller's browser.
    pub async fn browser_open(
        &self,
        caller: &ToolCaller,
        url: String,
        size: Option<(u32, u32)>,
    ) -> Result<PageInfo> {
        // The person's own Open in the agent browser still asks.
        super::navigation::unserved_local(self, &caller.session, &url)?;
        let opened = super::open(self, &caller.session, url.clone(), size).await;
        opened.map_err(|e| super::unreachable(self, &caller.session, &url, e))
    }

    /// The caller's open page, as it is now.
    pub fn browser_page(&self, caller: &ToolCaller, page: &PageId) -> Result<PageInfo> {
        pages(self, &caller.session)
            .into_iter()
            .find(|p| p.id == *page)
            .ok_or_else(|| page_not_found(page))
    }

    /// Whether a key bound to `host` may be typed on the caller's `page`:
    /// only on that very host, over HTTPS (`code::secret`).
    pub(crate) fn browser_may_type_key(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        host: &str,
    ) -> Result<()> {
        let shown = self.browser_page(caller, page)?;
        let origin = super::origin(&shown.url);
        let scripted = self
            .browser_state()
            .lock()
            .sessions
            .get(&caller.session)
            .is_some_and(|pages| pages.scripted.contains(&origin));
        if scripted {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!(
                    "your own code ran on {origin} in this session and could read the key; the person can type it"
                ),
            ));
        }
        if origin == format!("https://{host}") {
            return Ok(());
        }
        Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!(
                "this key goes only to a page of https://{host}, not to {}",
                super::origin(&shown.url)
            ),
        ))
    }

    /// A key was typed on the caller's `page`: as if the person typed it,
    /// and the session's browser tools answer without the keys' values.
    pub(crate) async fn browser_typed_key(&self, caller: &ToolCaller, page: &PageId) {
        let origin = self
            .browser_page(caller, page)
            .map(|p| super::origin(&p.url));
        if let (Ok(origin), Some(pages)) = (
            origin,
            self.browser_state()
                .lock()
                .sessions
                .get_mut(&caller.session),
        ) {
            pages.keyed.insert(origin);
            pages.key_typing = Some(page.clone());
        }
        super::typed_on(self, &caller.session, page).await;
    }

    /// A browser tool's error for the caller, cleaned as [`Self::browser_clean`]
    /// cleans its answer.
    pub async fn browser_clean_error(&self, caller: &ToolCaller, error: String) -> String {
        let item = serde_json::json!({"type": "text", "text": error});
        let cleaned = self.browser_clean(caller, vec![item]).await;
        cleaned[0]["text"].as_str().unwrap_or_default().to_owned()
    }

    /// What a browser tool answers the caller (MCP content items), without
    /// the project's keys' values once Ovra typed one of them in its
    /// browser; unchanged before that.
    pub async fn browser_clean(
        &self,
        caller: &ToolCaller,
        items: Vec<serde_json::Value>,
    ) -> Vec<serde_json::Value> {
        let clean = match self.key_cleaner(caller).await {
            Ok(Some(clean)) => clean,
            Ok(None) => return items,
            Err(e) => return vec![serde_json::json!({"type": "text", "text": e.message})],
        };
        items
            .into_iter()
            .map(|mut item| {
                if let Some(text) = item["text"].as_str() {
                    item["text"] = serde_json::Value::String(clean(text));
                }
                item
            })
            .collect()
    }

    /// What takes the project's keys' values out of a text for the caller,
    /// once Ovra typed one of them in its browser; `None` before that.
    /// Fails when the values cannot be read now: a guess could let one by.
    pub(crate) async fn key_cleaner(
        &self,
        caller: &ToolCaller,
    ) -> Result<Option<impl Fn(&str) -> String + use<>>> {
        let typed = self
            .browser_state()
            .lock()
            .sessions
            .get(&caller.session)
            .is_some_and(|pages| !pages.keyed.is_empty());
        self.cleaner_if(caller, typed).await
    }

    /// As [`Self::key_cleaner`], once a key was typed in any session: a
    /// lead reads its workers' logs.
    pub(crate) async fn any_key_cleaner(
        &self,
        caller: &ToolCaller,
    ) -> Result<Option<impl Fn(&str) -> String + use<>>> {
        let typed = self
            .browser_state()
            .lock()
            .sessions
            .values()
            .any(|pages| !pages.keyed.is_empty());
        self.cleaner_if(caller, typed).await
    }

    async fn cleaner_if(
        &self,
        caller: &ToolCaller,
        typed: bool,
    ) -> Result<Option<impl Fn(&str) -> String + use<>>> {
        if !typed {
            return Ok(None);
        }
        let known = crate::audit::secret_values(self, &caller.project)
            .await
            .map(|known| with_escaped(&known))
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::Unavailable,
                    "the project's keys could not be read just now: try again",
                )
            })?;
        Ok(Some(move |text: &str| {
            crate::audit::without_known(text, &known)
        }))
    }

    /// `texts` without the project's keys' values, as
    /// [`Self::browser_clean`] cleans an answer.
    pub async fn browser_clean_texts(
        &self,
        caller: &ToolCaller,
        texts: Vec<String>,
    ) -> Result<Vec<String>> {
        Ok(match self.key_cleaner(caller).await? {
            Some(clean) => texts.iter().map(|t| clean(t)).collect(),
            None => texts,
        })
    }

    /// `browser_navigate`, `browser_click`, `browser_type`,
    /// `browser_press_key` and `browser_wait_for`; answers the page after.
    pub async fn browser_act(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        action: PageAction,
    ) -> Result<PageInfo> {
        let shown = self.browser_page(caller, page)?;
        let shown_origin = super::origin(&shown.url);
        let url = match &action {
            PageAction::Navigate { url } => url.clone(),
            _ => shown.url,
        };
        if matches!(action, PageAction::Navigate { .. }) {
            super::navigation::refused_for_script(self, &caller.session, &url)?;
            super::navigation::unserved_local(self, &caller.session, &url)?;
        }
        self.refused_where_keyed(caller, page, &shown_origin, &action)
            .await?;
        super::acting::announce(self, caller, page, &action).await;
        let acted = self.browser_state().browser.act(page, action).await;
        acted.map_err(|e| super::unreachable(self, &caller.session, &url, e))?;
        self.browser_page(caller, page)
    }

    /// [`Self::browser_act`] for a click or tap on `target` that the agent
    /// means for the control named `expect`: a control that deletes is
    /// pressed only under its own name (`crate::destructive`). Where the
    /// element cannot be found, the step goes on and fails as it would.
    pub async fn browser_press(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        action: PageAction,
        expect: Option<&str>,
    ) -> Result<PageInfo> {
        if let PageAction::Click { target, .. } | PageAction::Tap { target } = &action {
            self.browser_page(caller, page)?;
            // Pressing scrolls it into view anyway.
            let found = self
                .browser_state()
                .browser
                .locate(page, target, true)
                .await;
            if let Ok(found) = found {
                crate::destructive::check_press(&found.name, expect)?;
            }
        }
        self.browser_act(caller, page, action).await
    }

    /// The errors `page` logged since the caller last heard of them here,
    /// the latest [`NEW_ERRORS`] of them, and how many there were: what an
    /// action's answer adds, so the agent sees what its step broke.
    pub fn browser_new_errors(
        &self,
        caller: &ToolCaller,
        page: &PageId,
    ) -> Result<(Vec<ConsoleEntry>, usize)> {
        self.browser_page(caller, page)?;
        let state = self.browser_state();
        let since = {
            let st = state.lock();
            st.sessions
                .get(&caller.session)
                .and_then(|p| p.heard.get(page).copied())
                .unwrap_or(0)
        };
        let logged = state.browser.console(page, since, CONSOLE_KEPT)?;
        if let Some(last) = logged.last()
            && let Some(pages) = state.lock().sessions.get_mut(&caller.session)
        {
            // Two actions at once must not step it back and repeat errors.
            let heard = pages.heard.entry(page.clone()).or_default();
            *heard = (*heard).max(last.n);
        }
        let errors: Vec<ConsoleEntry> = logged.into_iter().filter(|e| e.level == "error").collect();
        let count = errors.len();
        let latest = errors[count.saturating_sub(NEW_ERRORS)..].to_vec();
        Ok((latest, count))
    }

    /// `browser_snapshot`: the accessibility tree as text with refs, only
    /// the lines holding `query` (and the elements they are in) if given.
    pub async fn browser_snapshot(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        target: Option<String>,
        depth: Option<u32>,
        query: Option<&str>,
    ) -> Result<String> {
        let before = super::origin(&self.browser_page(caller, page)?.url);
        let browser = self.browser_state().browser.clone();
        let tree = browser.snapshot(page, target, depth).await?;
        let tree = self.tree_for(caller, page, &before, tree);
        Ok(match query.filter(|q| !q.is_empty()) {
            // A query sees only what the answer would show: matched before
            // the keys' values are cleaned out, it would tell a guess at a
            // key from a wrong one.
            Some(query) => match self.key_cleaner(caller).await? {
                Some(clean) => only(&clean(&tree), query),
                None => only(&tree, query),
            },
            None => tree,
        })
    }

    /// What changed in `page`'s tree since the caller last read it, for an
    /// action's answer; `None` with nothing to compare with.
    pub async fn browser_changes(&self, caller: &ToolCaller, page: &PageId) -> Option<String> {
        let before = super::origin(&self.browser_page(caller, page).ok()?.url);
        let browser = self.browser_state().browser.clone();
        let changes = browser.changes(page).await.ok()??;
        Some(self.tree_for(caller, page, &before, changes))
    }

    /// Tree lines as the caller may read them: a field's value may hold a
    /// key typed there, changed past what cleaning knows (a site that shows
    /// the password), so values go on an origin a key was typed on (before
    /// or after the read) unless the person allowed scripts there.
    fn tree_for(&self, caller: &ToolCaller, page: &PageId, before: &str, tree: String) -> String {
        let after = self
            .browser_page(caller, page)
            .map_or_else(|_| before.to_owned(), |p| super::origin(&p.url));
        let hidden = {
            let st = self.browser_state().lock();
            st.sessions.get(&caller.session).is_some_and(|pages| {
                [before, after.as_str()].into_iter().any(|o| {
                    pages.keyed.contains(o)
                        && pages.answers.get(&(true, o.to_owned())).copied() != Some(true)
                })
            })
        };
        if hidden { without_values(&tree) } else { tree }
    }

    /// `browser_console`: up to `limit` messages numbered above `since`.
    pub fn browser_console(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        since: u64,
        limit: usize,
    ) -> Result<Vec<ConsoleEntry>> {
        self.browser_page(caller, page)?;
        self.browser_state().browser.console(page, since, limit)
    }

    /// `browser_network`: up to `limit` requests numbered above `since`.
    pub fn browser_network(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        since: u64,
        limit: usize,
    ) -> Result<Vec<NetworkEntry>> {
        self.browser_page(caller, page)?;
        self.browser_state().browser.network(page, since, limit)
    }

    /// `browser_audit`: the page's accessibility problems.
    pub async fn browser_audit(
        &self,
        caller: &ToolCaller,
        page: &PageId,
    ) -> Result<Vec<AuditFinding>> {
        self.browser_page(caller, page)?;
        self.browser_state().browser.audit(page).await
    }

    /// `browser_metrics`: how fast the page loaded and how heavy it is.
    pub async fn browser_metrics(&self, caller: &ToolCaller, page: &PageId) -> Result<PageMetrics> {
        self.browser_page(caller, page)?;
        self.browser_state().browser.metrics(page).await
    }

    /// `browser_screenshot`: a PNG of the viewport, the page or a ref, and
    /// the id it is kept under (`browser.shot`): the session keeps its last
    /// few for the person to see in its conversation and in Reviews.
    pub async fn browser_screenshot(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        target: Option<String>,
        full_page: bool,
    ) -> Result<(Vec<u8>, Option<u64>)> {
        let info = self.browser_page(caller, page)?;
        if let Some(origin) = self.picture_refused(caller, page, &info).await {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!("a key was typed on {origin} and the person did not allow scripts there"),
            ));
        }
        let state = self.browser_state();
        let png = state.browser.screenshot(page, target, full_page).await?;
        // The page as it is now: an action may have moved it meanwhile.
        let info = self.browser_page(caller, page).unwrap_or(info);
        let id = state.lock().shots.keep(&caller.session, info, &png);
        Ok((png, id))
    }

    /// Whether `target` of `page` is a password field now: the only field
    /// a key is typed into, as it never shows, copies or goes in a URL.
    pub(crate) async fn browser_is_password(&self, page: &PageId, target: &str) -> bool {
        let element = crate::services::ElementRef::Ref(target.to_owned());
        let found = self.browser_state().browser.inspect(page, element).await;
        found.is_ok_and(|found| {
            found.element.tag.eq_ignore_ascii_case("input")
                && found
                    .element
                    .attributes
                    .get("type")
                    .is_some_and(|t| t.eq_ignore_ascii_case("password"))
        })
    }

    /// An action that could read back or change a key Ovra typed on
    /// `origin`: any key press but Enter, Tab and Escape (a copy, or an
    /// edit that cleaning would no longer recognize), typing or dragging
    /// there (but the key's own `browser_type`), or a wait for text, which
    /// tells what the page shows. Refused unless the person allows scripts
    /// there, as pictures are.
    async fn refused_where_keyed(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        origin: &str,
        action: &PageAction,
    ) -> Result<()> {
        let keyed = {
            let mut st = self.browser_state().lock();
            let Some(pages) = st.sessions.get_mut(&caller.session) else {
                return Ok(());
            };
            let the_key = matches!(action, PageAction::Type { .. })
                && pages.key_typing.take().as_ref() == Some(page);
            let touches = match action {
                PageAction::Press { key } => {
                    !matches!(key.as_str(), "Enter" | "Tab" | "Shift+Tab" | "Escape")
                }
                PageAction::Type { .. } => !the_key,
                PageAction::Drag { .. } => true,
                PageAction::WaitFor {
                    text, text_gone, ..
                } => text.is_some() || text_gone.is_some(),
                _ => false,
            };
            touches && pages.keyed.contains(origin)
        };
        if keyed
            && !navigation::script_allowed(self, &caller.session, page, origin.to_owned()).await
        {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!("a key was typed on {origin} and the person did not allow scripts there"),
            ));
        }
        Ok(())
    }

    /// The origin of `page` (shown as `info`) when a picture of it is
    /// refused: a key Ovra typed there may show, so a picture asks as a
    /// script does. `None` when it may be taken.
    async fn picture_refused(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        info: &PageInfo,
    ) -> Option<String> {
        let origin = super::origin(&info.url);
        let keyed = self
            .browser_state()
            .lock()
            .sessions
            .get(&caller.session)
            .is_some_and(|pages| pages.keyed.contains(&origin));
        let allowed =
            !keyed || navigation::script_allowed(self, &caller.session, page, origin.clone()).await;
        (!allowed).then_some(origin)
    }

    /// `browser_record`: starts recording `page`, or stops and keeps the
    /// recording for the person (`browser.recordings`); its info.
    pub fn browser_record(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        on: bool,
    ) -> Result<Option<RecordingInfo>> {
        let info = self.browser_page(caller, page)?;
        let state = self.browser_state();
        let done = {
            let mut st = state.lock();
            // It may have closed since: a recording of it would never end.
            let open = st
                .sessions
                .get(&caller.session)
                .is_some_and(|p| p.open.iter().any(|o| o.id == *page));
            if !open {
                return Err(page_not_found(page));
            }
            if on {
                st.recordings.start(&caller.session, &info)?;
                None
            } else {
                let stopped = st.recordings.stop(page).ok_or_else(|| {
                    ProtocolError::new(ErrorCode::NotFound, "no recording runs on that page")
                })?;
                Some(stopped)
            }
        };
        if let Err(e) = state.recast(&caller.session, page) {
            if on {
                state.lock().recordings.cancel(page);
            }
            return Err(e);
        }
        Ok(done)
    }

    /// One of the caller's own kept screenshots (`browser_diff`).
    pub fn browser_kept_shot(&self, caller: &ToolCaller, id: u64) -> Result<Vec<u8>> {
        let state = self.browser_state();
        let st = state.lock();
        st.shots.bytes_of(&caller.session, id).map(<[u8]>::to_vec)
    }

    /// `browser_inspect`: a ref of `page`, or a pick the caller's messages
    /// carried. A pick whose page closed or changed answers what the person
    /// sent, without an image (`png` empty).
    pub async fn browser_inspect(
        &self,
        caller: &ToolCaller,
        page: Option<PageId>,
        element: ElementRef,
    ) -> Result<Inspected> {
        let sent = match &element {
            ElementRef::Pick(id) => picks::find_sent(self, &caller.session, id),
            ElementRef::Ref(_) => None,
        };
        let page = page
            .or_else(|| sent.as_ref().map(|(p, _)| p.clone()))
            .ok_or_else(|| ProtocolError::new(ErrorCode::BadRequest, "name the page_id"))?;
        let live = match self.browser_page(caller, &page) {
            Ok(info) => {
                // Its picture may show a key typed there, as a screenshot may.
                let refused = self.picture_refused(caller, &page, &info).await.is_some();
                let found = self.browser_state().browser.inspect(&page, element).await;
                found.map(|mut found| {
                    if refused {
                        // Its picture, markup, text and value may show a
                        // key, or part of one.
                        found.png.clear();
                        found.element.html.clear();
                        found.element.text.clear();
                        found.element.attributes.remove("value");
                    }
                    found
                })
            }
            Err(e) => Err(e),
        };
        match (live, sent) {
            (Ok(mut found), Some((_, pick))) => {
                found.element.note = pick.note;
                Ok(found)
            }
            (Ok(found), None) => Ok(found),
            (Err(_), Some((_, pick))) => Ok(Inspected {
                element: pick,
                png: Vec::new(),
            }),
            (Err(e), None) => Err(e),
        }
    }

    /// `browser_eval`: a script in one of the caller's pages, which runs
    /// in the caller's own sandboxed browser behind its own netproxy; its
    /// answer as JSON text, from the page. On a page the person typed into
    /// the person is asked first, once per origin and session.
    pub async fn browser_eval(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        script: String,
    ) -> Result<String> {
        self.ran_own_code(caller, page);
        let browser = self.browser_state().browser.clone();
        let answer = self
            .where_typed(caller, page, Vec::new(), || browser.eval(page, script))
            .await;
        // It may have run where the page went meanwhile.
        self.ran_own_code(caller, page);
        answer
    }

    /// The agent's own code runs on `page`: no key is typed on its origin
    /// in this session from now on (`code::secret`).
    fn ran_own_code(&self, caller: &ToolCaller, page: &PageId) {
        let Ok(info) = self.browser_page(caller, page) else {
            return;
        };
        let origin = super::origin(&info.url);
        if let Some(pages) = self
            .browser_state()
            .lock()
            .sessions
            .get_mut(&caller.session)
        {
            pages.scripted.insert(origin);
        }
    }

    /// `browser_components`: the page's React, Vue or Svelte component
    /// tree, read by a fixed script in the page's own world (where the
    /// frameworks keep it), so guarded as `browser_eval` is. Only
    /// components whose name holds `query`, with their path, if given.
    pub async fn browser_components(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        query: Option<&str>,
        depth: u32,
    ) -> Result<String> {
        let query = serde_json::to_string(&query.unwrap_or_default()).unwrap_or_default();
        let script = format!("{COMPONENTS}\nreturn components({query}, {depth});");
        let browser = self.browser_state().browser.clone();
        let answer = self
            .where_typed(caller, page, Vec::new(), || browser.eval(page, script))
            .await?;
        // The script answers a string, as JSON.
        serde_json::from_str::<String>(&answer).map_err(|_| {
            ProtocolError::new(
                ErrorCode::Internal,
                "the page's component list could not be read",
            )
        })
    }

    /// Runs what `work` starts, which reads `page` for the caller, as a
    /// script would: on each of `origins` the person typed on they are
    /// asked first, once per origin and session, and an answer read while
    /// they typed on one of them is dropped unless they allowed scripts
    /// there. The page's own origin is always one of them.
    async fn where_typed<T, F: Future<Output = Result<T>>>(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        mut origins: Vec<String>,
        work: impl FnOnce() -> F,
    ) -> Result<T> {
        let info = self.browser_page(caller, page)?;
        origins.push(crate::browser::origin(&info.url));
        origins.sort();
        origins.dedup();
        // Where the person typed, a script could read what they typed.
        let typed = |core: &Core| {
            let st = core.browser_state().lock();
            st.sessions
                .get(&caller.session)
                .map_or((Vec::new(), 0), |p| {
                    let on: Vec<String> = origins
                        .iter()
                        .filter(|o| p.typed.contains(*o))
                        .cloned()
                        .collect();
                    (on, p.keys)
                })
        };
        let refused = |origin: &str| {
            ProtocolError::new(
                ErrorCode::Forbidden,
                format!("the person typed on {origin} and did not allow scripts there"),
            )
        };
        let (typed_before, keys) = typed(self);
        for origin in &typed_before {
            if !navigation::script_allowed(self, &caller.session, page, origin.clone()).await {
                return Err(refused(origin));
            }
        }
        // Only now: a service may start its work when asked, not when awaited.
        let answer = work().await;
        // The person typed there while it ran: its answer may hold what they
        // typed, so it is dropped unless they allowed scripts there.
        let (typed_after, keys_after) = typed(self);
        if keys_after != keys {
            let st = self.browser_state().lock();
            let answers = st.sessions.get(&caller.session).map(|p| &p.answers);
            for origin in typed_after.iter().filter(|o| !typed_before.contains(o)) {
                let allowed = answers.and_then(|a| a.get(&(true, origin.clone())).copied());
                if allowed != Some(true) {
                    return Err(refused(origin));
                }
            }
        }
        answer
    }

    /// `browser_request`: request `n` of `page` with its headers and
    /// bodies. Credentials in headers are hidden; a body may hold what the
    /// person typed, so it is guarded as a script is on the page's origin,
    /// the origin of the document that sent it and the one it went to: the
    /// page may have moved on since.
    pub async fn browser_request(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        n: u64,
    ) -> Result<RequestDetail> {
        self.browser_page(caller, page)?;
        let browser = self.browser_state().browser.clone();
        let headers = browser.request(page, n, false).await?;
        let origins = vec![
            crate::browser::origin(&headers.sender),
            crate::browser::origin(&headers.entry.url),
        ];
        let found = self
            .where_typed(caller, page, origins, || browser.request(page, n, true))
            .await?;
        Ok(hide_credentials(found))
    }

    /// `browser_har`: up to `limit` requests numbered above `since`, with
    /// headers (credentials hidden) and without bodies.
    pub async fn browser_requests(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        since: u64,
        limit: usize,
    ) -> Result<Vec<RequestDetail>> {
        let listed = self.browser_network(caller, page, since, limit)?;
        let browser = self.browser_state().browser.clone();
        let mut found = Vec::with_capacity(listed.len());
        for entry in listed {
            match browser.request(page, entry.n, false).await {
                Ok(detail) => found.push(hide_credentials(detail)),
                // It dropped out of the ring meanwhile.
                Err(e) if e.code == ErrorCode::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(found)
    }

    /// `browser_conditions`: what the page believes about its network,
    /// CPU, theme, language, time zone and place; replaces earlier ones.
    pub async fn browser_conditions(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        conditions: Conditions,
    ) -> Result<PageInfo> {
        self.browser_page(caller, page)?;
        let browser = self.browser_state().browser.clone();
        browser.conditions(page, conditions).await?;
        self.browser_page(caller, page)
    }

    /// `browser_profile`: where the page's time or live memory went over
    /// `seconds`. Names and URLs come from the page: the caller wraps them.
    pub async fn browser_profile(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        kind: Profiling,
        seconds: u32,
    ) -> Result<Profile> {
        self.browser_page(caller, page)?;
        let browser = self.browser_state().browser.clone();
        browser.profile(page, kind, seconds).await
    }

    /// `browser_storage`: reads, sets or clears what the page's origin
    /// keeps, guarded as a script is: it reads what scripts can. Cookie
    /// values are credentials: they are hidden as in headers.
    pub async fn browser_storage(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        op: StorageOp,
    ) -> Result<String> {
        let cookies = matches!(
            op,
            StorageOp::Get {
                kind: StorageKind::Cookies,
                ..
            }
        );
        // What the agent sets there, the site's own code reads: in effect
        // a script of the agent's, as routes are.
        let sets = matches!(op, StorageOp::Set { .. });
        if sets {
            self.ran_own_code(caller, page);
        }
        let before = crate::browser::origin(&self.browser_page(caller, page)?.url);
        let browser = self.browser_state().browser.clone();
        let read = self
            .where_typed(caller, page, Vec::new(), || browser.storage(page, op))
            .await;
        if sets {
            self.ran_own_code(caller, page);
        }
        let read = read?;
        // It moved meanwhile: what was read or set may be another origin's,
        // which was never asked about.
        let after = crate::browser::origin(&self.browser_page(caller, page)?.url);
        if after != before {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("the page moved to {after} meanwhile: try again"),
            ));
        }
        if cookies {
            hide_cookie_values(&read)
        } else {
            Ok(read)
        }
    }

    /// `browser_route`: made-up answers for the page's fetch and XHR
    /// requests. What the page does with them is a script of the agent's
    /// in effect, so on an origin the person typed on it asks as
    /// `browser_eval` does.
    pub async fn browser_route(
        &self,
        caller: &ToolCaller,
        page: &PageId,
        routes: Vec<Route>,
    ) -> Result<()> {
        let info = self.browser_page(caller, page)?;
        let origin = crate::browser::origin(&info.url);
        let typed = |core: &Core| {
            let st = core.browser_state().lock();
            st.sessions.get(&caller.session).map_or((false, None), |p| {
                let typed = p.typed.contains(&origin);
                (typed, p.answers.get(&(true, origin.clone())).copied())
            })
        };
        let refused = || {
            ProtocolError::new(
                ErrorCode::Forbidden,
                format!("the person typed on {origin} and did not allow scripts there"),
            )
        };
        if routes.is_empty() {
            return self.browser_state().browser.route(page, routes).await;
        }
        self.ran_own_code(caller, page);
        let (typed_before, _) = typed(self);
        if typed_before
            && !navigation::script_allowed(self, &caller.session, page, origin.clone()).await
        {
            return Err(refused());
        }
        let routed = self.browser_state().browser.route(page, routes).await;
        // They may hold where the page went meanwhile.
        self.ran_own_code(caller, page);
        routed?;
        // The person typed there meanwhile, unasked: the routes go again.
        let (typed_after, allowed) = typed(self);
        if typed_after && !typed_before && allowed != Some(true) {
            self.browser_state().browser.route(page, Vec::new()).await?;
            return Err(refused());
        }
        Ok(())
    }

    /// `browser_close`: closes one of the caller's pages.
    pub async fn browser_close(&self, caller: &ToolCaller, page: &PageId) -> Result<()> {
        self.browser_page(caller, page)?;
        // What it asked for until now is kept.
        self.net().pull_page(self, page);
        self.browser_state().browser.close(page).await
    }
}

/// The longest caption of a picture an agent shows.
const MAX_CAPTION: usize = 120;

/// Whether `bytes` start as a PNG does: screenshots are kept and served
/// as PNGs.
fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

impl Core {
    /// Keeps a screenshot the caller's agent took outside its browser,
    /// such as `simulator_screenshot`'s, for the person; its id, or `None`
    /// for one too large.
    pub fn keep_screenshot(&self, caller: &ToolCaller, title: &str, png: &[u8]) -> Option<u64> {
        self.browser_state()
            .keep_shot(&caller.session, title.to_owned(), png)
    }

    /// `show_image`: a PNG the agent made (a screenshot of a
    /// simulator or a window, a chart), read from its own work dir and kept
    /// as its screenshots are, so the person sees it in the agent's
    /// conversation and in Reviews. Its id.
    pub async fn show_image(&self, caller: &ToolCaller, path: &str, caption: &str) -> Result<u64> {
        use crate::protocol::fs::FileBody;
        use base64::Engine as _;
        let bad = |why: &str| ProtocolError::new(ErrorCode::BadRequest, why.to_owned());
        let caption = caption.trim();
        if caption.is_empty()
            || caption.chars().count() > MAX_CAPTION
            || caption
                .chars()
                .any(|c| c.is_control() || crate::untrusted::hides_text(c))
        {
            return Err(bad("the caption is one line of 1 to 120 characters"));
        }
        let rel = crate::path::RelPath::parse(path)?;
        let place = crate::servers::place(self, &caller.project, Some(&caller.session))?;
        let file = self.fs_service().read_file(place.dir, rel).await?;
        let bytes = match file.body {
            FileBody::Binary { base64, .. } => base64::engine::general_purpose::STANDARD
                .decode(base64)
                .map_err(|_| bad("the file could not be read"))?,
            FileBody::TooLarge => return Err(bad("the picture is too large to show")),
            FileBody::Text { .. } => return Err(bad("show a PNG file")),
        };
        if !is_picture(&bytes) {
            return Err(bad("show a PNG file"));
        }
        self.browser_state()
            .keep_shot(&caller.session, caption.to_owned(), &bytes)
            .ok_or_else(|| bad("the picture is larger than 8 MB"))
    }
}

/// Only the lines of `tree` that hold `query` (any case), with the lines
/// of the elements they are in; refs are those of the whole tree.
fn only(tree: &str, query: &str) -> String {
    let lower = query.to_lowercase();
    let lines: Vec<&str> = tree.lines().collect();
    let level = |l: &str| (l.len() - l.trim_start().len()) / 2;
    let mut keep = vec![false; lines.len()];
    for (i, line) in lines.iter().enumerate() {
        if !line.to_lowercase().contains(&lower) {
            continue;
        }
        keep[i] = true;
        let mut want = level(line);
        for j in (0..i).rev() {
            if want == 0 {
                break;
            }
            if level(lines[j]) < want {
                keep[j] = true;
                want = level(lines[j]);
            }
        }
    }
    let mut out: String = lines
        .iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(l, _)| format!("{l}\n"))
        .collect();
    if out.is_empty() {
        out = format!("Nothing on the page holds {query:?}.\n");
    }
    out
}

/// A snapshot without the fields' values (`[value="..."]`), read line by
/// line past each element's quoted name, which the page writes.
fn without_values(tree: &str) -> String {
    tree.split('\n')
        .map(line_without_value)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The end (just past the closing quote) of the quoted string at the
/// start of `text`, as the snapshot escapes it.
fn quoted_end(text: &str) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in text.char_indices().skip(1) {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some(i + 1),
            _ => {}
        }
    }
    None
}

fn line_without_value(line: &str) -> String {
    const MARK: &str = " [value=";
    // Past the name, if there is one: `- role "name" [states]...`.
    let states = line.find(" [").unwrap_or(line.len());
    let start = match line.find('"') {
        Some(at) if at < states => quoted_end(&line[at..]).map(|end| at + end),
        _ => Some(0),
    };
    let Some(start) = start else {
        return line.to_owned();
    };
    let (head, mut rest) = line.split_at(start);
    let mut out = head.to_owned();
    while let Some(at) = rest.find(MARK) {
        out.push_str(&rest[..at]);
        let value = &rest[at + MARK.len()..];
        let Some(end) = quoted_end(value) else {
            out.push_str(" [value hidden]");
            return out;
        };
        out.push_str(" [value hidden]");
        rest = value[end..].strip_prefix(']').unwrap_or(&value[end..]);
    }
    out.push_str(rest);
    out
}

/// `value` as `encodeURIComponent` writes it, or as a form body does
/// (`form`: a space as `+`); `audit` already knows the strict
/// percent-encoded forms.
fn url_encoded(value: &str, form: bool) -> String {
    use std::fmt::Write as _;
    let plain: &[u8] = if form { b"*-._" } else { b"!'()*-._~" };
    value.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || plain.contains(&b) {
            out.push(char::from(b));
        } else if form && b == b' ' {
            out.push('+');
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

/// `known` with each value as it reads inside a JSON string, inside a
/// JSON string held in another (a request body shown as JSON), and as a
/// URL or a form body carries it.
fn with_escaped(
    known: &[crate::protocol::secrets::SecretValue],
) -> Vec<crate::protocol::secrets::SecretValue> {
    let inner = |text: &str| {
        let quoted = serde_json::to_string(text).unwrap_or_default();
        quoted[1..quoted.len().saturating_sub(1).max(1)].to_owned()
    };
    let mut all = known.to_vec();
    for value in known {
        let once = inner(value.expose());
        let twice = inner(&once);
        let url = url_encoded(value.expose(), false);
        let form = url_encoded(value.expose(), true);
        let html = value
            .expose()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&#39;");
        // As Go's JSON writes it.
        let go = once
            .replace('<', "\\u003c")
            .replace('>', "\\u003e")
            .replace('&', "\\u0026");
        for form in [once, twice, url, form, html, go] {
            if form != value.expose() {
                all.push(crate::protocol::secrets::SecretValue::new(form));
            }
        }
    }
    all
}

#[cfg(test)]
pub(super) fn tests_without_values(tree: &str) -> String {
    without_values(tree)
}

#[cfg(test)]
mod only_tests {
    use super::only;

    const TREE: &str = "- RootWebArea \"Demo\" [ref=e1]
  - heading \"Sign in\" [level=1] [ref=e2]
  - form [ref=e3]
    - textbox \"Email\" [ref=e4]
    - button \"Save\" [ref=e5]
  - link \"Help\" [ref=e6]
    - text \"Save me\"
";

    #[test]
    fn a_query_keeps_matching_lines_and_the_elements_they_are_in() {
        assert_eq!(
            only(TREE, "SAVE"),
            "- RootWebArea \"Demo\" [ref=e1]
  - form [ref=e3]
    - button \"Save\" [ref=e5]
  - link \"Help\" [ref=e6]
    - text \"Save me\"
"
        );
        assert_eq!(only(TREE, "Nope"), "Nothing on the page holds \"Nope\".\n");
    }
}
