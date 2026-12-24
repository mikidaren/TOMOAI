//! Isolated host-local catalog tool dispatch. Not registered in generic MCP or
//! agent discovery. The owning local host selects all visible cards and bytes.
use super::*;
use std::io::{self, BufRead, Read, Write};

pub const LOOKUP_TOOL: &str = "tomoai_local_catalog_card";
pub const SEARCH_TOOL: &str = "tomoai_local_catalog_tags";
pub const LOCATE_TOOL: &str = "tomoai_local_catalog_model_locator";
pub const BIND_TOOL: &str = "tomoai_local_catalog_bind_selected_model";
const MAX_TOOL_INPUT: usize = 8192;
const MAX_HITS: usize = 32;
const MAX_FRAMES: usize = 256;
const FRAME_CAP: usize = 65_536;

#[derive(Clone, Copy)]
pub struct ManifestSelection<'a> {
    pub card_id: &'a str,
    pub manifest: PinnedBatch<'a>,
}
#[derive(Clone, Copy)]
pub struct AssetSelection<'a> {
    pub card_id: &'a str,
    pub selected_asset: PinnedBatch<'a>,
}

/// A bounded local inspection session holding the host's immutable bytes.
/// No filesystem paths, model endpoint, credentials, or write capability.
pub struct LocalCatalogTools<'a> {
    catalog: &'a LocalCatalog,
    visible: BTreeSet<String>,
    manifests: BTreeMap<String, PinnedBatch<'a>>,
    assets: BTreeMap<String, PinnedBatch<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CardRequest {
    card_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TagRequest {
    tags: Vec<String>,
    limit: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetRequest {
    card_id: String,
    asset_sha256: String,
}

fn closed(properties: Value) -> Value {
    let required = properties
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
pub fn tool_descriptors() -> Vec<Value> {
    let id = json!({"type":"string","minLength":1,"maxLength":64,"pattern":"^[a-z0-9-]+$"});
    let tool = |name: &str, description: &str, input_schema: Value| json!({"name":name,"description":description,"inputSchema":input_schema,"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}});
    vec![
        tool(LOOKUP_TOOL,"Lookup an exact host-visible local card ID. Unknown rights; no external disclosure or execution.",closed(json!({"card_id":id}))),
        tool(SEARCH_TOOL,"Match exact normalized original tags, including multilingual tags in the visible local catalog. No translated or inferred facts.",closed(json!({"tags":{"type":"array","items":{"type":"string","minLength":1,"maxLength":64},"minItems":1,"maxItems":8,"uniqueItems":true},"limit":{"type":"integer","minimum":1,"maximum":MAX_HITS}}))),
        tool(LOCATE_TOOL,"Locate one host-selected original manifest declaration. Does not open a file or prove its actual bytes.",closed(json!({"card_id":id}))),
        tool(BIND_TOOL,"Check only actual immutable model bytes independently selected and pinned by the local host. No import or native geometry proof.",closed(json!({"card_id":id,"asset_sha256":{"type":"string","pattern":"^[a-f0-9]{64}$"}}))),
    ]
}
fn parse<T: serde::de::DeserializeOwned>(raw: &[u8]) -> Result<T> {
    let v = strict_json_bounded_depth(raw, MAX_TOOL_INPUT, 16)
        .map_err(|_| bad("strict local catalog tool arguments required"))?;
    if !v.is_object() {
        return Err(bad("named local catalog tool arguments required"));
    }
    serde_json::from_value(v).map_err(|_| bad("unknown or invalid local catalog tool arguments"))
}
fn diagnostic(id: &str, state: &str) -> Value {
    json!({"schema":"tomoai.construction-local-catalog-diagnostic/2","state":state,"card_id":id,"model_bytes_verified":false,"native_readback_verified":false,"geometry_imported":false,"rights_status":"unknown_local_review_only","execution_authorized":false,"model_egress_authorized":false})
}
pub(super) fn validate_exact_tag_query(tags: &[String], limit: usize) -> Result<BTreeSet<String>> {
    if !(1..=8).contains(&tags.len())
        || !(1..=MAX_HITS).contains(&limit)
        || tags.iter().any(|t| !txt(t, 64))
    {
        return Err(bad("bounded local exact tag query required"));
    }
    let wanted = tags.iter().map(|t| norm(t)).collect::<BTreeSet<_>>();
    if wanted.len() != tags.len() {
        return Err(bad("duplicate normalized local tag query"));
    }
    Ok(wanted)
}
impl<'a> LocalCatalogTools<'a> {
    pub fn new(
        catalog: &'a LocalCatalog,
        visible_card_ids: &[String],
        manifest_choices: &[ManifestSelection<'a>],
        asset_choices: &[AssetSelection<'a>],
    ) -> Result<Self> {
        if !(1..=MAX_CATALOG_CARDS).contains(&visible_card_ids.len())
            || manifest_choices.len() > visible_card_ids.len()
            || asset_choices.len() > manifest_choices.len()
        {
            return Err(cap("explicit bounded local catalog visibility required"));
        }
        let mut visible = BTreeSet::new();
        for key in visible_card_ids {
            if !id(key) || !catalog.entries.contains_key(key) || !visible.insert(key.clone()) {
                return Err(bad("invalid or duplicate host-visible local card ID"));
            }
        }
        let mut manifests = BTreeMap::new();
        for c in manifest_choices {
            if !visible.contains(c.card_id)
                || manifests.insert(c.card_id.to_owned(), c.manifest).is_some()
            {
                return Err(bad("invalid or duplicate host-selected model manifest"));
            }
            catalog.locate_declared_model(c.card_id, c.manifest)?;
        }
        let mut assets = BTreeMap::new();
        for a in asset_choices {
            let m = manifests
                .get(a.card_id)
                .ok_or_else(|| bad("host-selected asset lacks a selected manifest"))?;
            if assets
                .insert(a.card_id.to_owned(), a.selected_asset)
                .is_some()
            {
                return Err(bad("duplicate host-selected model bytes"));
            }
            catalog.bind_model(a.card_id, *m, a.selected_asset)?;
        }
        Ok(Self {
            catalog,
            visible,
            manifests,
            assets,
        })
    }
    fn check_visible(&self, key: &str) -> Result<()> {
        if !id(key) || !self.visible.contains(key) {
            return Err(Fault::new(
                ErrorCode::WriteNotAuthorized,
                "card ID is not in the host-visible local catalog scope",
            ));
        }
        Ok(())
    }
    pub fn call(&self, tool: &str, raw: &[u8]) -> Result<Value> {
        match tool {
            LOOKUP_TOOL => {
                let q: CardRequest = parse(raw)?;
                self.check_visible(&q.card_id)?;
                self.catalog.lookup_card_id(&q.card_id)
            }
            SEARCH_TOOL => {
                let q: TagRequest = parse(raw)?;
                let wanted = validate_exact_tag_query(&q.tags, q.limit)?;
                let mut hits = Vec::new();
                let mut total = 0usize;
                for key in &self.visible {
                    let e = &self.catalog.entries[key];
                    let tags = e.card.tags.iter().map(|t| norm(t)).collect::<BTreeSet<_>>();
                    if wanted.is_subset(&tags) {
                        total += 1;
                        if hits.len() < q.limit {
                            hits.push(json!({"card_id":key,"matched_tag_count":wanted.len()}));
                        }
                    }
                }
                Ok(
                    json!({"schema":"tomoai.construction-local-tag-search/2","state":"exact_source_tag_match_local_only","matches":hits,"total_matches":total,"truncated":total>q.limit,"query_translation_performed":false,"source_publication_verified":false,"model_egress_authorized":false,"execution_authorized":false}),
                )
            }
            LOCATE_TOOL => {
                let q: CardRequest = parse(raw)?;
                self.check_visible(&q.card_id)?;
                match self.manifests.get(&q.card_id) {
                    Some(m) => self.catalog.locate_declared_model(&q.card_id, *m),
                    None => Ok(diagnostic(&q.card_id, "host_selected_manifest_unavailable")),
                }
            }
            BIND_TOOL => {
                let q: AssetRequest = parse(raw)?;
                self.check_visible(&q.card_id)?;
                if !sha(&q.asset_sha256) {
                    return Err(bad("valid selected asset SHA required"));
                }
                let (Some(m), Some(a)) =
                    (self.manifests.get(&q.card_id), self.assets.get(&q.card_id))
                else {
                    return Ok(diagnostic(
                        &q.card_id,
                        "host_selected_model_bytes_unavailable",
                    ));
                };
                if a.sha256 != q.asset_sha256 {
                    return Err(Fault::new(
                        ErrorCode::Stale,
                        "requested model SHA differs from host-selected bytes",
                    ));
                }
                self.catalog.bind_model(&q.card_id, *m, *a)
            }
            _ => Err(bad("unknown local catalog tool")),
        }
    }
}

#[derive(PartialEq, Eq)]
enum LocalProtocol {
    New,
    Negotiated,
    Ready,
}
/// Dedicated local stdio adapter. Never mount this server in an inference
/// relay. The caller must first construct the host-selected local tools.
pub struct LocalCatalogStdio<'a> {
    tools: LocalCatalogTools<'a>,
    state: LocalProtocol,
    frames: usize,
}
fn allowed(v: &Value, required: &[&str], optional: &[&str]) -> bool {
    v.as_object().is_some_and(|m| {
        required.iter().all(|k| m.contains_key(*k))
            && m.keys()
                .all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))
    })
}
fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn rpc_result(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
impl<'a> LocalCatalogStdio<'a> {
    pub fn new(tools: LocalCatalogTools<'a>) -> Self {
        Self {
            tools,
            state: LocalProtocol::New,
            frames: 0,
        }
    }
    pub fn exchange(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>> {
        if self.frames >= MAX_FRAMES {
            return Err(cap("local catalog MCP frame count"));
        }
        self.frames += 1;
        let v = strict_json_bounded_depth(frame, FRAME_CAP, 24)
            .map_err(|_| bad("strict local catalog MCP frame required"))?;
        self.dispatch(v)
            .map(|r| {
                let out = serde_json::to_vec(&r).map_err(|_| {
                    Fault::new(ErrorCode::Unknown, "local catalog MCP response encoding")
                })?;
                if out.len() >= FRAME_CAP {
                    return Err(cap("local catalog MCP response limit"));
                }
                Ok(out)
            })
            .transpose()
    }
    fn dispatch(&mut self, v: Value) -> Option<Value> {
        let valid_id = v["id"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 128)
            || v["id"]
                .as_i64()
                .is_some_and(|n| n.unsigned_abs() <= crate::types::MAX_SAFE_INTEGER);
        let id = if valid_id {
            v["id"].clone()
        } else {
            Value::Null
        };
        if !allowed(&v, &["jsonrpc", "method"], &["id", "params"])
            || v["jsonrpc"] != "2.0"
            || v["method"].as_str().is_none()
            || v.get("id").is_some() && !valid_id
        {
            return Some(rpc_error(id, -32600, "Invalid Request"));
        }
        let method = v["method"].as_str().unwrap();
        let p = v.get("params");
        if !valid_id {
            if method == "notifications/initialized"
                && self.state == LocalProtocol::Negotiated
                && p.is_none_or(|v| allowed(v, &[], &[]))
            {
                self.state = LocalProtocol::Ready;
            }
            return None;
        }
        Some(match method {
            "initialize" if self.state == LocalProtocol::New => {
                let Some(p) = p.filter(|p| {
                    allowed(p, &["protocolVersion", "capabilities", "clientInfo"], &[])
                        && p["capabilities"].is_object()
                        && allowed(&p["clientInfo"], &["name", "version"], &[])
                        && p["clientInfo"]["name"]
                            .as_str()
                            .is_some_and(|v| txt(v, 128))
                        && p["clientInfo"]["version"]
                            .as_str()
                            .is_some_and(|v| txt(v, 128))
                }) else {
                    return Some(rpc_error(id, -32602, "Invalid initialize params"));
                };
                let Some(version) = p["protocolVersion"].as_str().filter(|x| {
                    matches!(
                        *x,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                }) else {
                    return Some(rpc_error(id, -32602, "Unsupported protocol version"));
                };
                self.state = LocalProtocol::Negotiated;
                rpc_result(
                    id,
                    json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"tomoai-local-catalog","version":env!("CARGO_PKG_VERSION")}}),
                )
            }
            "initialize" => rpc_error(id, -32600, "Already initialized"),
            "ping" if p.is_none_or(|p| allowed(p, &[], &[])) => rpc_result(id, json!({})),
            "ping" => rpc_error(id, -32602, "Invalid ping params"),
            _ if self.state != LocalProtocol::Ready => rpc_error(id, -32002, "Initialize first"),
            "tools/list" if p.is_none_or(|p| allowed(p, &[], &[])) => {
                rpc_result(id, json!({"tools":tool_descriptors()}))
            }
            "tools/list" => rpc_error(id, -32602, "Invalid tools/list params"),
            "tools/call" => {
                let Some(p) = p.filter(|p| {
                    allowed(p, &["name", "arguments"], &[])
                        && p["name"].is_string()
                        && p["arguments"].is_object()
                }) else {
                    return Some(rpc_error(id, -32602, "Invalid local tool call"));
                };
                let name = p["name"].as_str().unwrap();
                if ![LOOKUP_TOOL, SEARCH_TOOL, LOCATE_TOOL, BIND_TOOL].contains(&name) {
                    return Some(rpc_error(id, -32602, "Unknown local catalog tool"));
                }
                let args = serde_json::to_vec(&p["arguments"]).expect("Value serialization");
                let result = match self.tools.call(name, &args) {
                    Ok(v) => {
                        json!({"isError":false,"structuredContent":v,"content":[{"type":"text","text":"Host-local catalog declarations, not source, geometry, rights or execution verification."}]})
                    }
                    Err(e) => {
                        json!({"isError":true,"structuredContent":{"code":e.code,"message":e.message},"content":[{"type":"text","text":"Host-local catalog request refused."}]})
                    }
                };
                rpc_result(id, result)
            }
            _ => rpc_error(id, -32601, "Method not found"),
        })
    }
    /// Bounded line-delimited JSON stdio. Invalid framing fails closed, no
    /// automatic replay, no path handling or file acquisition here.
    pub fn serve(&mut self, mut input: impl BufRead, mut out: impl Write) -> io::Result<i32> {
        loop {
            let mut raw = Vec::new();
            let n = (&mut input)
                .take((FRAME_CAP + 1) as u64)
                .read_until(b'\n', &mut raw)?;
            if n == 0 {
                return Ok(0);
            }
            if n > FRAME_CAP || raw.last() != Some(&b'\n') {
                return Ok(2);
            }
            match self.exchange(&raw) {
                Ok(Some(result)) => {
                    out.write_all(&result)?;
                    out.write_all(b"\n")?;
                    out.flush()?;
                }
                Ok(None) => {}
                Err(_) => return Ok(2),
            }
        }
    }
}
