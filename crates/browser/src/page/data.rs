//! What a page sent and keeps, and what it believes: requests in full
//! (`browser_request`), conditions (`browser_conditions`) and storage
//! (`browser_storage`), all through CDP and never in the page's world.

use base64::Engine as _;
use ovra_core::protocol::ErrorCode;
use ovra_core::services::{
    Body, ColorScheme, Conditions, RequestDetail, Result, StorageKind, StorageOp, Throttle,
};
use serde_json::{Map, Value, json};

use super::{Page, error, lock};
use crate::logs::text_body;
use crate::origin::origin;

/// The most IndexedDB records listed from one store, and the longest
/// stored value answered.
const RECORDS: u64 = 50;
const VALUE_LIMIT: usize = 4096;

/// DevTools' presets: latency in ms, then bytes a second down and up.
fn throttle(network: Option<Throttle>) -> Value {
    let (offline, latency, down, up) = match network {
        None => (false, 0.0, -1.0, -1.0),
        Some(Throttle::Offline) => (true, 0.0, 0.0, 0.0),
        Some(Throttle::Slow3g) => (false, 2000.0, 50_000.0, 50_000.0),
        Some(Throttle::Fast3g) => (false, 562.5, 180_000.0, 84_375.0),
    };
    json!({"offline": offline, "latency": latency, "downloadThroughput": down, "uploadThroughput": up})
}

fn cut(text: &str) -> String {
    text.chars().take(VALUE_LIMIT).collect()
}

/// A body CDP answered, base64 or not.
fn body(answer: &Value, text_key: &str, base64_key: &str) -> Option<Body> {
    let text = answer[text_key].as_str()?;
    if answer[base64_key] == true {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text)
            .map_or((text.len() as u64) * 3 / 4, |b| b.len() as u64);
        return Some(Body {
            bytes,
            binary: true,
            ..Body::default()
        });
    }
    Some(text_body(text))
}

impl Page {
    pub(crate) async fn request(&self, n: u64, bodies: bool) -> Result<RequestDetail> {
        let found = lock(&self.state).logs.request(n);
        let (entry, detail, latest) =
            found.ok_or_else(|| error(ErrorCode::NotFound, format!("request {n} is not kept")))?;
        let mut answer = detail.answer(entry);
        if !bodies {
            return Ok(answer);
        }
        answer.request_body = match (&detail.post, detail.has_post) {
            (Some(post), _) => Some(post.clone()),
            (None, true) => self
                .call(
                    "Network.getRequestPostData",
                    json!({"requestId": detail.id}),
                )
                .await
                .ok()
                .and_then(|a| body(&a, "postData", "base64Encoded")),
            (None, false) => None,
        };
        if detail.finished && latest {
            answer.response_body = self
                .call("Network.getResponseBody", json!({"requestId": detail.id}))
                .await
                .ok()
                .and_then(|a| body(&a, "body", "base64Encoded"));
        }
        Ok(answer)
    }

    /// Sets every condition, the browser's own where `conditions` has
    /// none, so each call replaces the last.
    pub(crate) async fn conditions(&self, conditions: Conditions) -> Result<()> {
        let labels = conditions.labels();
        let set = self.apply(conditions).await;
        if set.is_err() {
            // Half applied: back to the browser's own, so the marks stay true.
            let _ = Box::pin(self.apply(Conditions::default())).await;
        }
        lock(&self.state).conditions = if set.is_ok() { labels } else { Vec::new() };
        set
    }

    async fn apply(&self, conditions: Conditions) -> Result<()> {
        self.call(
            "Network.emulateNetworkConditions",
            throttle(conditions.network),
        )
        .await?;
        let rate = conditions.cpu.map_or(1, u32::from);
        self.call("Emulation.setCPUThrottlingRate", json!({"rate": rate}))
            .await?;
        let scheme = match conditions.color_scheme {
            Some(ColorScheme::Dark) => "dark",
            Some(ColorScheme::Light) => "light",
            None => "",
        };
        let motion = if conditions.reduced_motion {
            "reduce"
        } else {
            ""
        };
        let features = json!({"features": [
            {"name": "prefers-color-scheme", "value": scheme},
            {"name": "prefers-reduced-motion", "value": motion},
        ]});
        self.call("Emulation.setEmulatedMedia", features).await?;
        // An override in effect refuses another: end it first.
        self.call("Emulation.setLocaleOverride", json!({})).await?;
        if let Some(locale) = &conditions.locale {
            self.call("Emulation.setLocaleOverride", json!({"locale": locale}))
                .await?;
        }
        let zone = conditions.timezone.clone().unwrap_or_default();
        self.call("Emulation.setTimezoneOverride", json!({"timezoneId": zone}))
            .await?;
        match conditions.geolocation {
            Some((latitude, longitude)) => {
                let place = json!({"latitude": latitude, "longitude": longitude, "accuracy": 10});
                self.call("Emulation.setGeolocationOverride", place).await?;
                // The page gets the place without a prompt nobody answers.
                let here = origin(&lock(&self.state).url);
                if let Some(at) = here {
                    let grant = json!({"permissions": ["geolocation"], "origin": at});
                    self.cdp
                        .call(None, "Browser.grantPermissions", grant)
                        .await?;
                }
            }
            None => {
                self.call("Emulation.clearGeolocationOverride", json!({}))
                    .await?;
                // The place grant ends with the place.
                self.cdp
                    .call(None, "Browser.resetPermissions", json!({}))
                    .await?;
            }
        }
        Ok(())
    }

    /// The page's URL and origin, for what is kept per origin.
    fn here(&self) -> Result<(String, String)> {
        let url = lock(&self.state).url.clone();
        let at = origin(&url).ok_or_else(|| {
            error(
                ErrorCode::BadRequest,
                "the page has no http or https origin to keep anything for",
            )
        })?;
        Ok((url, at))
    }

    pub(crate) async fn storage(&self, op: StorageOp) -> Result<String> {
        let (url, at) = self.here()?;
        let answer = match op {
            StorageOp::Get { kind, key } => self.read(kind, key, &url, &at).await?,
            StorageOp::Set { kind, key, value } => {
                self.write(kind, key, value, &url, &at).await?;
                return Ok(String::new());
            }
            StorageOp::Clear { kind } => {
                self.clear(kind, &url, &at).await?;
                return Ok(String::new());
            }
        };
        Ok(answer.to_string())
    }

    fn storage_id(at: &str, kind: StorageKind) -> Value {
        json!({"securityOrigin": at, "isLocalStorage": kind == StorageKind::LocalStorage})
    }

    async fn cookies(&self, url: &str) -> Result<Vec<Value>> {
        let found = self
            .call("Network.getCookies", json!({"urls": [url]}))
            .await?;
        Ok(found["cookies"].as_array().cloned().unwrap_or_default())
    }

    async fn read(
        &self,
        kind: StorageKind,
        key: Option<String>,
        url: &str,
        at: &str,
    ) -> Result<Value> {
        let wanted = |name: &str| key.as_deref().is_none_or(|k| k == name);
        match kind {
            StorageKind::Cookies => {
                let list: Vec<Value> = self
                    .cookies(url)
                    .await?
                    .into_iter()
                    .filter(|c| wanted(c["name"].as_str().unwrap_or_default()))
                    .map(|c| {
                        json!({
                            "name": c["name"], "value": c["value"], "domain": c["domain"],
                            "path": c["path"], "expires": c["expires"], "http_only": c["httpOnly"],
                            "secure": c["secure"], "same_site": c["sameSite"],
                        })
                    })
                    .collect();
                Ok(Value::Array(list))
            }
            StorageKind::LocalStorage | StorageKind::SessionStorage => {
                self.call("DOMStorage.enable", json!({})).await?;
                let id = Self::storage_id(at, kind);
                let items = self
                    .call("DOMStorage.getDOMStorageItems", json!({"storageId": id}))
                    .await?;
                let mut map = Map::new();
                for pair in items["entries"].as_array().into_iter().flatten() {
                    let name = pair[0].as_str().unwrap_or_default();
                    if wanted(name) {
                        map.insert(
                            name.to_owned(),
                            json!(cut(pair[1].as_str().unwrap_or_default())),
                        );
                    }
                }
                Ok(Value::Object(map))
            }
            StorageKind::Indexeddb => self.indexeddb(key, at).await,
            StorageKind::ServiceWorkers => {
                let world = self.world().await?;
                let list = "navigator.serviceWorker ? navigator.serviceWorker.getRegistrations().then((rs) => rs.map((r) => ({ scope: r.scope, script: (r.active || r.waiting || r.installing || {}).scriptURL || null }))) : []";
                let read = json!({"expression": list, "contextId": world, "returnByValue": true, "awaitPromise": true});
                let answer = self.call("Runtime.evaluate", read).await?;
                Ok(answer["result"]["value"].clone())
            }
        }
    }

    async fn indexeddb(&self, key: Option<String>, at: &str) -> Result<Value> {
        self.call("IndexedDB.enable", json!({})).await?;
        let Some(key) = key else {
            let names = self
                .call(
                    "IndexedDB.requestDatabaseNames",
                    json!({"securityOrigin": at}),
                )
                .await?;
            let mut map = Map::new();
            for name in names["databaseNames"].as_array().into_iter().flatten() {
                let ask = json!({"securityOrigin": at, "databaseName": name});
                let db = self.call("IndexedDB.requestDatabase", ask).await?;
                let stores: Vec<Value> = db["databaseWithObjectStores"]["objectStores"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|s| s["name"].clone())
                    .collect();
                map.insert(name.as_str().unwrap_or_default().to_owned(), json!(stores));
            }
            return Ok(Value::Object(map));
        };
        let (db, store) = key
            .split_once('/')
            .ok_or_else(|| error(ErrorCode::BadRequest, "an IndexedDB key is database/store"))?;
        let ask = json!({"securityOrigin": at, "databaseName": db, "objectStoreName": store,
            "indexName": "", "skipCount": 0, "pageSize": RECORDS});
        let data = self.call("IndexedDB.requestData", ask).await?;
        let shown = |o: &Value| {
            o.get("value")
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                .or_else(|| o["description"].as_str().map(str::to_owned))
                .map(|t| cut(&t))
                .unwrap_or_default()
        };
        let records: Vec<Value> = data["objectStoreDataEntries"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| json!({"key": shown(&e["primaryKey"]), "value": shown(&e["value"])}))
            .collect();
        Ok(json!({"records": records, "more": data["hasMore"]}))
    }

    async fn write(
        &self,
        kind: StorageKind,
        key: String,
        value: String,
        url: &str,
        at: &str,
    ) -> Result<()> {
        match kind {
            StorageKind::Cookies => {
                // Only for the page's own URL: never another site's cookie.
                let set = json!({"name": key, "value": value, "url": url});
                let answer = self.call("Network.setCookie", set).await?;
                if answer["success"] == false {
                    return Err(error(
                        ErrorCode::BadRequest,
                        "the browser refused that cookie",
                    ));
                }
                Ok(())
            }
            StorageKind::LocalStorage | StorageKind::SessionStorage => {
                self.call("DOMStorage.enable", json!({})).await?;
                let set =
                    json!({"storageId": Self::storage_id(at, kind), "key": key, "value": value});
                self.call("DOMStorage.setDOMStorageItem", set).await?;
                Ok(())
            }
            StorageKind::Indexeddb | StorageKind::ServiceWorkers => Err(error(
                ErrorCode::BadRequest,
                "set works for cookies, local_storage and session_storage",
            )),
        }
    }

    async fn clear(&self, kind: StorageKind, url: &str, at: &str) -> Result<()> {
        let types = match kind {
            StorageKind::Cookies => {
                for c in self.cookies(url).await? {
                    let gone = json!({"name": c["name"], "domain": c["domain"], "path": c["path"]});
                    self.call("Network.deleteCookies", gone).await?;
                }
                return Ok(());
            }
            StorageKind::LocalStorage | StorageKind::SessionStorage => {
                self.call("DOMStorage.enable", json!({})).await?;
                let id = Self::storage_id(at, kind);
                self.call("DOMStorage.clear", json!({"storageId": id}))
                    .await?;
                return Ok(());
            }
            StorageKind::Indexeddb => "indexeddb",
            StorageKind::ServiceWorkers => "service_workers",
        };
        let wipe = json!({"origin": at, "storageTypes": types});
        self.call("Storage.clearDataForOrigin", wipe).await?;
        Ok(())
    }
}
