//! Bounded native CLI/MCP OSM review transport for caller-supplied XML.
//! No URL, path, network, permission, model, or geometry command input.
use crate::{
    osm_site_review::{review_osm_site, OsmSiteReview},
    request::{strict_json, MAX_INPUT_BYTES},
    source_receipt::parse_source_receipt,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
const MAX_ENCODED_RESULT: usize = MAX_INPUT_BYTES - 1024;
fn invalid() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "需要原始 OSM XML、来源回执和明示 way ID 版本。",
    )
}
fn named(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}
pub fn osm_site_request_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["sourceXml","sourceReceipt","selectedWays"],"properties":{
 "sourceXml":{"type":"string","maxLength":MAX_INPUT_BYTES},
 "sourceReceipt":{"type":"object","description":"Strict tomoai source receipt; original bytes are held by the caller, never fetched."},
 "selectedWays":{"type":"array","minItems":1,"maxItems":32,"items":{"type":"object","additionalProperties":false,"required":["id","version"],"properties":{
 "id":{"type":"string","pattern":"^[1-9][0-9]{0,18}$"},"version":{"type":"integer","minimum":1,"maximum":4294967295u64}
 }}}},"description":"Small local UTF-8 OSM XML review, current 64KiB overall frame; source scope and height tags only."})
}
pub fn parse_osm_site_request(raw: &[u8]) -> Result<OsmSiteReview> {
    let value = strict_json(raw).map_err(|_| invalid())?;
    run_osm_site_request(&value)
}
/// Value boundary only after the strict duplicate-rejecting JSON reader.
pub fn run_osm_site_request(value: &Value) -> Result<OsmSiteReview> {
    if !named(value, &["sourceXml", "sourceReceipt", "selectedWays"]) {
        return Err(invalid());
    }
    let text = value["sourceXml"].as_str().ok_or_else(invalid)?;
    if text.len() > MAX_INPUT_BYTES {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "OSM XML 超出小型审查输入上限。",
        ));
    }
    let source = parse_source_receipt(&value["sourceReceipt"].to_string())?;
    let ways = value["selectedWays"]
        .as_array()
        .filter(|v| (1..=32).contains(&v.len()))
        .ok_or_else(invalid)?;
    let mut ids = Vec::with_capacity(ways.len());
    let mut versions = Vec::with_capacity(ways.len());
    for value in ways {
        if !named(value, &["id", "version"]) {
            return Err(invalid());
        }
        ids.push(value["id"].as_str().ok_or_else(invalid)?);
        versions.push(
            value["version"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or_else(invalid)?,
        );
    }
    let r = review_osm_site(text.as_bytes(), &source, &ids)?;
    if r.selected_ways.iter().map(|w| w.version).ne(versions) {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "OSM way 版本不匹配，请重新选择当前快照。",
        ));
    }
    let text = serde_json::to_string(&r).map_err(|_| invalid())?;
    if serde_json::to_vec(&text).map_err(|_| invalid())?.len() > MAX_ENCODED_RESULT {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "完整 OSM 清单超出审查输出上限，不截断。",
        ));
    }
    Ok(r)
}
