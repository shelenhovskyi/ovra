use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::services::{AppPages, BoxFuture, Result, ScreenPage};

use super::lock;

/// Serves each page at `http://localhost:<n>/<m>`: one port number per
/// origin key, in the order they came. Keeps what it served and closed.
#[derive(Debug, Default)]
pub struct FakeAppPages {
    pub served: Mutex<Vec<(String, ScreenPage)>>,
    pub closed: Mutex<Vec<String>>,
    /// Held by a test, serving waits until it lets go.
    pub hold: tokio::sync::Mutex<()>,
    ports: Mutex<BTreeMap<String, usize>>,
}

impl AppPages for FakeAppPages {
    fn serve<'a>(&'a self, origin: &'a str, page: ScreenPage) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            drop(self.hold.lock().await);
            let port = {
                let mut ports = lock(&self.ports);
                let next = 4100 + ports.len();
                *ports.entry(origin.to_owned()).or_insert(next)
            };
            let mut served = lock(&self.served);
            served.push((origin.to_owned(), page));
            Ok(format!("http://localhost:{port}/{}", served.len()))
        })
    }

    fn close(&self, origin: &str) {
        lock(&self.ports).remove(origin);
        lock(&self.closed).push(origin.to_owned());
    }
}
