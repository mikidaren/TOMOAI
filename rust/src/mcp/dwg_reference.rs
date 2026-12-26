//! Read-only, host-scoped native DWG observations and an isolated edit proposal.
use super::{allowed, closed, error, response, valid_id, Server, State};
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const INSPECT: &str = "tomoai_inspect_dwg_references";
pub const PREPARE: &str = "tomoai_prepare_dwg_reference_edit";
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DwgReferenceEdit {
    pub handles: Vec<String>,
    pub extrude: Option<DwgExtrusion>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DwgExtrusion {
    pub handle: String,
    pub height_mm: i64,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}

pub(crate) struct DwgReferenceMcp {
    protocol: Server,
    observation: Value,
}

impl DwgReferenceMcp {
    pub(crate) fn new(observation: Value) -> Self {
        Self {
            protocol: Server::default(),
            observation,
        }
    }
    pub(crate) fn exchange(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>> {
        let v = strict_json_bounded(frame, super::MAX_AGENT_MCP_REPLY_BYTES)
            .map_err(|_| bad("strict bounded DWG MCP frame required"))?;
        self.dispatch(v)
            .map(|r| serde_json::to_vec(&r).map_err(|_| bad("DWG MCP response encoding")))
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
        let result = match method {
            Some("tools/list")
                if raw
                    .get("params")
                    .is_none_or(|p| allowed(p, &[], &["_meta"])) =>
            {
                return Some(response(
                    id,
                    json!({"tools":[
                        {"name":INSPECT,"description":"Inspect the host-approved actual DWG native source observations; original source units and unadmitted entities are explicit. No native write.","inputSchema":closed(json!({}))},
                        {"name":PREPARE,"description":"Propose an isolated import of selected eligible source handles, optionally extruding one selected closed circle or closed straight polyline vertically in integer mm. Host executes only after its explicit approval; no raw commands or paths.","inputSchema":closed(json!({"handles":{"type":"array","minItems":1,"maxItems":256,"uniqueItems":true,"items":{"type":"string","pattern":"^[0-9a-f]+$"}},"extrude":{"anyOf":[{"type":"null"},closed(json!({"handle":{"type":"string"},"height_mm":{"type":"integer","minimum":1,"maximum":1000000}}))]}}))}
                    ]}),
                ));
            }
            Some("tools/call") if allowed(&raw["params"], &["name", "arguments"], &["_meta"]) => {
                let args = &raw["params"]["arguments"];
                match raw["params"]["name"].as_str() {
                    Some(INSPECT) if allowed(args, &[], &[]) => Ok(self.observation.clone()),
                    Some(PREPARE) => self.prepare(args).and_then(|p| {
                        serde_json::to_value(p).map_err(|_| bad("DWG proposal encoding"))
                    }),
                    _ => Err(bad("unknown DWG tool or arguments")),
                }
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(response(
            id,
            match result {
                Ok(r) => {
                    json!({"content":[{"type":"text","text":"Local DWG evidence/proposal only; not execution."}],"structuredContent":r,"isError":false})
                }
                Err(e) => {
                    json!({"content":[{"type":"text","text":"DWG tool refused."}],"structuredContent":{"code":e.code,"message":e.message},"isError":true})
                }
            },
        ))
    }
    fn prepare(&self, args: &Value) -> Result<DwgReferenceEdit> {
        let p: DwgReferenceEdit = serde_json::from_value(args.clone())
            .map_err(|_| bad("DWG edit requires handles and optional typed extrusion"))?;
        let rows = self.observation["rows"]
            .as_array()
            .ok_or_else(|| bad("DWG source report missing rows"))?;
        let row = |h: &str| rows.iter().find(|r| r["source_handle_hex"] == h);
        let mut ids = BTreeSet::new();
        if !(1..=256).contains(&p.handles.len())
            || p.handles
                .iter()
                .any(|h| !ids.insert(h) || !row(h).is_some_and(|r| r["curve"].is_object()))
        {
            return Err(bad(
                "select distinct admitted native DWG source handles only",
            ));
        }
        if let Some(e) = &p.extrude {
            if !ids.contains(&e.handle)
                || !(1..=1000000).contains(&e.height_mm)
                || !row(&e.handle).is_some_and(|r| {
                    r["curve"]["kind"] == "circle"
                        || (r["curve"]["kind"] == "polyline" && r["curve"]["closed"] == true)
                })
            {
                return Err(bad("extrusion requires a selected closed native source curve and positive height in integer mm"));
            }
        }
        // The actual native kernel, not the proposal, decides geometric validity.
        Ok(p)
    }
}
