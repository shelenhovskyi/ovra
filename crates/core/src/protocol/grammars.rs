//! `grammars.*`: language grammars fetched on first use
//! (`languages/downloads.json`, `docs/specs/grammars-on-demand.md`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum GrammarsRequest {
    /// The grammar `file`, as a language names it (`swift/tree-sitter-swift.wasm`):
    /// Ovra's kept copy, or fetched now and checked against its pinned hash.
    #[serde(rename = "grammars.get")]
    Get { file: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum GrammarsResponse {
    /// The grammar's bytes, base64.
    #[serde(rename = "grammars.grammar")]
    Grammar { base64: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Request, Response};

    #[test]
    fn wire_format_is_stable() {
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [Request::Grammars(GrammarsRequest::Get {
                file: "swift/tree-sitter-swift.wasm".into(),
            })],
            "responses": [Response::Grammars(GrammarsResponse::Grammar { base64: "AGFzbQ==".into() })],
        }));
    }
}
