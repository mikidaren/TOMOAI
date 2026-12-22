//! Trusted local review only. Never mount this facade in a provider-facing MCP instance.
use super::{
    allowed, closed, error, response, serve_frames, strict_json, valid_id, Server, State,
    MAX_INPUT_BYTES,
};
use crate::construction_knowledge::{KnowledgeIndex, KnowledgeSession, Lookup, LOOKUP_SCHEMA};
use crate::types::{ErrorCode, Fault, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
pub const LOOKUP: &str = "tomoai_lookup_construction_knowledge";
pub const REVIEW: &str = "tomoai_review_construction_knowledge_card";
fn invalid(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn tools() -> Value {
    let terms = json!({"type":"array","maxItems":12,"items":{"type":"string"},"uniqueItems":true});
    let q = json!({"type":"object","additionalProperties":false,"required":["schema","tags","roles","top_k"],"properties":{
        "schema":{"const":LOOKUP_SCHEMA}, "system":{"enum":[null,"structure","enclosure","finish","services"]},
        "assembly_type":{"type":["string","null"]}, "tags":terms,"roles":terms,
        "top_k":{"type":"integer","minimum":1,"maximum":8}
    }});
    let annotations = json!({"readOnlyHint":true,"destructiveHint":false,"idempotentHint":false,"openWorldHint":false});
    json!({"tools":[
        {"name":LOOKUP,"description":"Search only the pinned local collection. Replaces prior handles. No book, rights, or project measurement verification; no network or CAD.","inputSchema":q,"annotations":annotations},
        {"name":REVIEW,"description":"Read one local summary by a handle from the current search. Never send it to a model or treat it as a verified project fact.","inputSchema":closed(json!({"handle":{"type":"string","pattern":"^[0-9a-f]{64}$"}})),"annotations":annotations}
    ]})
}
pub struct KnowledgeReviewMcp<'a> {
    protocol: Server,
    knowledge: KnowledgeSession<'a>,
}
impl<'a> KnowledgeReviewMcp<'a> {
    /// Caller supplies locally admitted bytes and a fresh host-generated run correlation.
    pub fn new(index: &'a KnowledgeIndex, pin: &str, run_sha: &str) -> Result<Self> {
        Ok(Self {
            protocol: Server::default(),
            knowledge: KnowledgeSession::new_pinned(index, pin, run_sha)?,
        })
    }
    pub fn serve(&mut self, input: impl BufRead, out: impl Write) -> std::io::Result<i32> {
        serve_frames(input, out, |v| self.dispatch(v))
    }
    pub fn exchange(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>> {
        if frame.len() > MAX_INPUT_BYTES {
            return Err(invalid("MCP frame too large"));
        }
        let v = strict_json(frame).map_err(|_| invalid("strict bounded MCP frame required"))?;
        self.dispatch(v)
            .map(|r| {
                serde_json::to_vec(&r)
                    .map_err(|_| Fault::new(ErrorCode::Unknown, "MCP response encoding"))
            })
            .transpose()
    }
    fn dispatch(&mut self, raw: Value) -> Option<Value> {
        let id = if valid_id(&raw["id"]) {
            raw["id"].clone()
        } else {
            Value::Null
        };
        let method = raw["method"].as_str();
        if !allowed(&raw, &["jsonrpc", "method"], &["id", "params"])
            || raw["jsonrpc"] != "2.0"
            || method.is_none()
            || raw.get("id").is_some() && id.is_null()
        {
            return Some(error(id, -32600, "Invalid Request"));
        }
        if id.is_null() {
            return if method == Some("notifications/initialized") {
                self.protocol.dispatch(raw)
            } else {
                None
            };
        }
        if matches!(method, Some("initialize" | "ping")) {
            return self.protocol.dispatch(raw);
        }
        if self.protocol.state != State::Ready {
            return Some(error(id, -32002, "Initialize first"));
        }
        let params = raw.get("params");
        let reply = match method {
            Some("tools/list") if params.is_none_or(|p| allowed(p, &[], &["_meta"])) => {
                response(id, tools())
            }
            Some("tools/list") => error(id, -32602, "Invalid tools/list params"),
            Some("tools/call") => {
                let Some(p) = params.filter(|p| {
                    allowed(p, &["name", "arguments"], &["_meta"]) && p["arguments"].is_object()
                }) else {
                    return Some(error(id, -32602, "Invalid tool call"));
                };
                let result = match p["name"].as_str() {
                    Some(LOOKUP) => Lookup::parse(p["arguments"].to_string().as_bytes())
                        .and_then(|q| self.knowledge.lookup(&q)),
                    Some(REVIEW) => (|| {
                        let a = &p["arguments"];
                        let h = a["handle"]
                            .as_str()
                            .filter(|h| {
                                allowed(a, &["handle"], &[])
                                    && h.len() == 64
                                    && h.bytes()
                                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                            })
                            .ok_or_else(|| invalid("one current review handle required"))?;
                        Ok(json!({"handle":h,"card":self.knowledge.resolve(h)?}))
                    })(),
                    _ => return Some(error(id, -32602, "Unknown local review tool")),
                };
                let reply = match result {
                    Ok(r) => {
                        json!({"content":[{"type":"text","text":"Local review data only. Original page and rights are unverified. No model or CAD call."}],"structuredContent":r,"isError":false})
                    }
                    Err(e) => {
                        json!({"content":[{"type":"text","text":"Local construction knowledge request refused."}],"structuredContent":{"code":e.code,"message":e.message},"isError":true})
                    }
                };
                let framed = response(id.clone(), reply);
                if serde_json::to_vec(&framed).is_ok_and(|r| r.len() < MAX_INPUT_BYTES) {
                    framed
                } else {
                    error(id, -32603, "Review output exceeds frame budget")
                }
            }
            _ => error(id, -32601, "Method not found"),
        };
        Some(reply)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const FIXTURE: &[u8] =
        include_bytes!("../../../benchmarks/construction-knowledge/synthetic-knowledge.jsonl");
    const PIN: &str = "034da6e5e64b6605517d4198a927eba25753a83924a8e12e65068ddad39f4323";
    fn rpc(m: &mut KnowledgeReviewMcp<'_>, method: &str, p: Value) -> Value {
        let b = serde_json::to_vec(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":p}))
            .unwrap();
        serde_json::from_slice(&m.exchange(&b).unwrap().unwrap()).unwrap()
    }
    fn init(m: &mut KnowledgeReviewMcp<'_>) {
        assert!(rpc(m,"initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"local-review-test","version":"1"}}))["result"]["capabilities"]["tools"].is_object());
        assert!(m
            .exchange(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .unwrap()
            .is_none());
    }
    fn query(m: &mut KnowledgeReviewMcp<'_>, tag: &str) -> Value {
        rpc(m,"tools/call",json!({"name":LOOKUP,"arguments":{"schema":LOOKUP_SCHEMA,"system":"structure","assembly_type":"seated-joint","tags":[tag],"roles":[],"top_k":1}}))["result"].clone()
    }
    fn review(m: &mut KnowledgeReviewMcp<'_>, h: &Value) -> Value {
        rpc(
            m,
            "tools/call",
            json!({"name":REVIEW,"arguments":{"handle":h}}),
        )["result"]
            .clone()
    }
    #[test]
    fn pinned_fixture_two_local_tools_and_no_cross_query_or_session_handles() {
        let index = KnowledgeIndex::ingest_jsonl(FIXTURE).unwrap();
        assert!(
            matches!(KnowledgeReviewMcp::new(&index,&"0".repeat(64),&"1".repeat(64)),Err(e) if e.code==ErrorCode::Stale)
        );
        let mut first = KnowledgeReviewMcp::new(&index, PIN, &"1".repeat(64)).unwrap();
        let mut second = KnowledgeReviewMcp::new(&index, PIN, &"2".repeat(64)).unwrap();
        assert_eq!(
            rpc(&mut first, "tools/list", json!({}))["error"]["code"],
            -32002
        );
        init(&mut first);
        init(&mut second);
        let found = rpc(&mut first, "tools/list", json!({}));
        let list = found["result"]["tools"].as_array().unwrap();
        assert_eq!(
            list.iter()
                .map(|x| x["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec![LOOKUP, REVIEW]
        );
        let one = query(&mut first, "seat-demo");
        assert_eq!(one["isError"], false);
        let out = &one["structuredContent"];
        assert_eq!(out["source_content_verified"], false);
        assert_eq!(out["rights_verified"], false);
        assert_eq!(out["execution_authorized"], false);
        let h = &out["hits"][0]["handle"];
        let r = review(&mut first, h);
        assert_eq!(
            r["structuredContent"]["card"]["source"]["printed_page"],
            "Fixture sheet A1"
        );
        assert_eq!(
            r["structuredContent"]["card"]["components"][1]["parameters"][2]["quantity"]["basis"],
            "typical_range"
        );
        let two = query(&mut second, "seat-demo");
        assert_ne!(h, &two["structuredContent"]["hits"][0]["handle"]);
        assert_eq!(review(&mut second, h)["structuredContent"]["code"], "stale");
        assert_eq!(
            query(&mut first, "control")["structuredContent"]["hits"][0]["card_id"],
            "fixture-seat-control"
        );
        assert_eq!(review(&mut first, h)["structuredContent"]["code"], "stale");
        assert_eq!(
            rpc(
                &mut first,
                "tools/call",
                json!({"name":REVIEW,"arguments":{"handle":h,"path":"/not-read"}})
            )["result"]["isError"],
            true
        );
        assert_eq!(
            rpc(
                &mut first,
                "tools/call",
                json!({"name":"tomoai_ask","arguments":{}})
            )["error"]["code"],
            -32602
        );
    }
}
