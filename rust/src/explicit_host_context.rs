//! Consume TOMO3D explicit, read-only context reports. This is not a live
//! host snapshot, checkpoint identity proof, preview lease, or authority.
use crate::request::strict_json_bounded;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

const FRAME_BYTES: usize = 512 * 1024;
const MAX_QUERY: usize = 64;
const MAX_SAFE: u64 = (1 << 53) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextError {
    Invalid,
    Stale,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Body,
    Curve,
    Point,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectMode {
    Normal,
    Hidden,
    Locked,
    DefinitionMember,
}
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EntityContext {
    pub entity_id: String,
    pub kind: EntityKind,
    pub document_object_id: Option<String>,
    pub layer_id: Option<String>,
    pub object_mode: Option<ObjectMode>,
    pub kernel_geometry_locked: bool,
    pub document_visibility: Option<bool>,
}
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceUnits {
    pub native_unit_system: u32,
    pub metres_per_unit: f64,
}
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExplicitKernelContext {
    schema: String,
    scope: String,
    revision: u64,
    max_requested_entities: usize,
    query_capabilities: Vec<String>,
    document_incarnation: Option<()>,
    undo_depth: u64,
    redo_depth: u64,
    active_kernel_entity_count: u64,
    geometry_units: String,
    source_units: Option<SourceUnits>,
    display_units: Option<()>,
    working_plane: Option<()>,
    live_selection: Option<()>,
    requested_entities: Vec<EntityContext>,
    authoring_authorized: bool,
}

impl ExplicitKernelContext {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn requested_entities(&self) -> &[EntityContext] {
        &self.requested_entities
    }
    pub fn source_units(&self) -> Option<&SourceUnits> {
        self.source_units.as_ref()
    }
    pub fn active_kernel_entity_count(&self) -> u64 {
        self.active_kernel_entity_count
    }
    pub fn authoring_authorized(&self) -> bool {
        false
    }
}

fn keys(v: &Value, expected: &[&str]) -> bool {
    v.as_object().is_some_and(|map| {
        map.len() == expected.len() && expected.iter().all(|k| map.contains_key(*k))
    })
}
fn id_ok(id: &str) -> bool {
    !id.trim().is_empty() && id.chars().count() <= 128 && !id.chars().any(char::is_control)
}
fn uuid_ok(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_digit() || (b'a'..=b'f').contains(&c)
            }
        })
        && id != "00000000-0000-0000-0000-000000000000"
}
fn parse(v: Value, revision: u64, ids: &[&str]) -> Result<ExplicitKernelContext, ContextError> {
    if revision > MAX_SAFE
        || ids.len() > MAX_QUERY
        || ids.iter().any(|x| !id_ok(x))
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
    {
        return Err(ContextError::Invalid);
    }
    let expected = [
        "schema",
        "scope",
        "revision",
        "max_requested_entities",
        "query_capabilities",
        "document_incarnation",
        "undo_depth",
        "redo_depth",
        "active_kernel_entity_count",
        "geometry_units",
        "source_units",
        "display_units",
        "working_plane",
        "live_selection",
        "requested_entities",
        "authoring_authorized",
    ];
    if !keys(&v, &expected)
        || [
            "document_incarnation",
            "display_units",
            "working_plane",
            "live_selection",
        ]
        .iter()
        .any(|k| !v[*k].is_null())
    {
        return Err(ContextError::Invalid);
    }
    let rows = v["requested_entities"]
        .as_array()
        .ok_or(ContextError::Invalid)?;
    if rows.len() != ids.len()
        || rows.iter().any(|row| {
            !keys(
                row,
                &[
                    "entity_id",
                    "kind",
                    "document_object_id",
                    "layer_id",
                    "object_mode",
                    "kernel_geometry_locked",
                    "document_visibility",
                ],
            )
        })
    {
        return Err(ContextError::Invalid);
    }
    if !v["source_units"].is_null()
        && !keys(
            &v["source_units"],
            &["native_unit_system", "metres_per_unit"],
        )
    {
        return Err(ContextError::Invalid);
    }
    let report: ExplicitKernelContext =
        serde_json::from_value(v).map_err(|_| ContextError::Invalid)?;
    if report.schema != "tomo.host-context/1"
        || report.scope != "explicit_kernel_query"
        || report.geometry_units != "m"
        || report.max_requested_entities != MAX_QUERY
        || report.query_capabilities != ["explicit_entity_query", "kernel_history_summary"]
        || report.authoring_authorized
        || report.active_kernel_entity_count < ids.len() as u64
        || [
            report.revision,
            report.undo_depth,
            report.redo_depth,
            report.active_kernel_entity_count,
        ]
        .iter()
        .any(|&x| x > MAX_SAFE)
    {
        return Err(ContextError::Invalid);
    }
    if report.revision != revision {
        return Err(ContextError::Stale);
    }
    if let Some(source) = &report.source_units {
        let factor = match source.native_unit_system {
            1 => 1e-6,
            2 => 0.001,
            3 => 0.01,
            4 => 1.,
            5 => 1000.,
            8 => 0.0254,
            9 => 0.3048,
            _ => return Err(ContextError::Invalid),
        };
        if source.metres_per_unit != factor {
            return Err(ContextError::Invalid);
        }
    }
    let mut object_ids = BTreeSet::new();
    for (row, expected_id) in report.requested_entities.iter().zip(ids) {
        if row.entity_id != *expected_id {
            return Err(ContextError::Invalid);
        }
        match (
            &row.document_object_id,
            &row.layer_id,
            row.object_mode,
            row.document_visibility,
        ) {
            (None, None, None, None) if !row.kernel_geometry_locked => {}
            (Some(object), Some(layer), Some(mode), Some(visible))
                if report.source_units.is_some()
                    && uuid_ok(object)
                    && uuid_ok(layer)
                    && object_ids.insert(object)
                    && mode != ObjectMode::DefinitionMember
                    && (mode != ObjectMode::Hidden || !visible)
                    && (mode != ObjectMode::Locked || row.kernel_geometry_locked) => {}
            _ => return Err(ContextError::Invalid),
        }
    }
    Ok(report)
}

pub fn decode_cli_context(
    raw: &[u8],
    revision: u64,
    ids: &[&str],
) -> Result<ExplicitKernelContext, ContextError> {
    parse(
        strict_json_bounded(raw, FRAME_BYTES).map_err(|_| ContextError::Invalid)?,
        revision,
        ids,
    )
}

pub fn decode_mcp_context(
    raw: &[u8],
    rpc_id: u64,
    revision: u64,
    ids: &[&str],
) -> Result<ExplicitKernelContext, ContextError> {
    let w = strict_json_bounded(raw, FRAME_BYTES).map_err(|_| ContextError::Invalid)?;
    if rpc_id > MAX_SAFE || w["jsonrpc"] != "2.0" || w["id"].as_u64() != Some(rpc_id) {
        return Err(ContextError::Invalid);
    }
    if keys(&w, &["jsonrpc", "id", "error"]) {
        let e = &w["error"];
        if !(keys(e, &["code", "message"]) || keys(e, &["code", "message", "data"]))
            || e["code"].as_i64().is_none()
            || e["message"].as_str().is_none()
        {
            return Err(ContextError::Invalid);
        }
        return Err(ContextError::Refused);
    }
    if !keys(&w, &["jsonrpc", "id", "result"]) {
        return Err(ContextError::Invalid);
    }
    let r = &w["result"];
    if !keys(r, &["content", "isError", "structuredContent"]) {
        return Err(ContextError::Invalid);
    }
    let data = &r["structuredContent"];
    let content = r["content"]
        .as_array()
        .filter(|a| a.len() == 1)
        .ok_or(ContextError::Invalid)?;
    if !keys(&content[0], &["type", "text"]) || content[0]["type"] != "text" {
        return Err(ContextError::Invalid);
    }
    let text = content[0]["text"].as_str().ok_or(ContextError::Invalid)?;
    if strict_json_bounded(text.as_bytes(), FRAME_BYTES).map_err(|_| ContextError::Invalid)?
        != *data
        || data["schema"] != "tomo.architecture-tool/1"
    {
        return Err(ContextError::Invalid);
    }
    if r["isError"] == true {
        let error = &data["error"];
        if data["status"] != "error"
            || !keys(data, &["schema", "status", "error"])
            || !keys(error, &["code", "detail"])
        {
            return Err(ContextError::Invalid);
        }
        return match error["code"].as_str() {
            Some("revision_mismatch") => {
                let detail = &error["detail"];
                if !keys(detail, &["expected", "actual"])
                    || detail["expected"].as_u64() != Some(revision)
                    || !detail["actual"]
                        .as_u64()
                        .is_some_and(|a| a != revision && a <= MAX_SAFE)
                    || revision > MAX_SAFE
                {
                    Err(ContextError::Invalid)
                } else {
                    Err(ContextError::Stale)
                }
            }
            Some("missing_entity" | "context_refused" | "invalid_checkpoint") => {
                Err(ContextError::Refused)
            }
            _ => Err(ContextError::Invalid),
        };
    }
    if r["isError"] != false || data["status"] != "ok" || !keys(data, &["schema", "status", "data"])
    {
        return Err(ContextError::Invalid);
    }
    parse(data["data"].clone(), revision, ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn report() -> Value {
        json!({"schema":"tomo.host-context/1","scope":"explicit_kernel_query","revision":7,
            "max_requested_entities":64,"query_capabilities":["explicit_entity_query","kernel_history_summary"],
            "document_incarnation":null,"undo_depth":1,"redo_depth":0,"active_kernel_entity_count":1,
            "geometry_units":"m","source_units":null,"display_units":null,"working_plane":null,
            "live_selection":null,"requested_entities":[{"entity_id":"wall","kind":"body","document_object_id":null,
                "layer_id":null,"object_mode":null,"kernel_geometry_locked":false,"document_visibility":null}],
            "authoring_authorized":false})
    }
    #[test]
    fn report_never_becomes_host_authority() {
        let mut v = report();
        let r = decode_cli_context(&serde_json::to_vec(&v).unwrap(), 7, &["wall"]).unwrap();
        assert_eq!(r.requested_entities()[0].kind, EntityKind::Body);
        assert!(!r.authoring_authorized());
        assert_eq!(
            decode_cli_context(&serde_json::to_vec(&v).unwrap(), 8, &["wall"]),
            Err(ContextError::Stale)
        );
        assert!(decode_cli_context(&serde_json::to_vec(&v).unwrap(), 7, &["another"]).is_err());
        v["authoring_authorized"] = json!(true);
        assert!(decode_cli_context(&serde_json::to_vec(&v).unwrap(), 7, &["wall"]).is_err());
        let mut v = report();
        v["live_selection"] = json!(["wall"]);
        assert!(decode_cli_context(&serde_json::to_vec(&v).unwrap(), 7, &["wall"]).is_err());
        let mut v = report();
        v.as_object_mut().unwrap().remove("working_plane");
        assert!(decode_cli_context(&serde_json::to_vec(&v).unwrap(), 7, &["wall"]).is_err());
    }
    #[test]
    fn mcp_binds_rpc_and_rejects_inconsistent_text() {
        let data = json!({"schema":"tomo.architecture-tool/1","status":"ok","data":report()});
        let mut frame = json!({"jsonrpc":"2.0","id":5,"result":{"isError":false,"structuredContent":data,
            "content":[{"type":"text","text":serde_json::to_string(&data).unwrap()}]}});
        let f =
            |v: &Value, id| decode_mcp_context(&serde_json::to_vec(v).unwrap(), id, 7, &["wall"]);
        assert!(f(&frame, 5).is_ok());
        assert!(f(&frame, 6).is_err());
        frame["result"]["structuredContent"]["data"]["authoring_authorized"] = json!(true);
        assert!(f(&frame, 5).is_err());
    }
    #[test]
    fn malformed_refusals_are_not_reported_as_real_revision_mismatches() {
        let frame = |data: Value| {
            json!({"jsonrpc":"2.0","id":5,"result":{"isError":true,
            "structuredContent":data,"content":[{"type":"text","text":serde_json::to_string(&data).unwrap()}]}})
        };
        let parse =
            |v: Value| decode_mcp_context(&serde_json::to_vec(&v).unwrap(), 5, 7, &["wall"]);
        assert_eq!(
            parse(json!({"jsonrpc":"2.0","id":5,"error":null})),
            Err(ContextError::Invalid)
        );
        let stale = json!({"schema":"tomo.architecture-tool/1","status":"error","error":{"code":"revision_mismatch","detail":{"expected":7,"actual":8}}});
        assert_eq!(parse(frame(stale.clone())), Err(ContextError::Stale));
        let mut bad = stale.clone();
        bad["status"] = json!("ok");
        assert_eq!(parse(frame(bad)), Err(ContextError::Invalid));
        let mut bad = stale.clone();
        bad["error"]["detail"]["expected"] = json!(5);
        assert_eq!(parse(frame(bad)), Err(ContextError::Invalid));
    }
}

#[cfg(test)]
mod real_transport_fixture {
    use super::*;
    #[test]
    fn actual_frozen_native_cli_and_mcp_reports_decode_identically() {
        let ids = ["marseille-osm-concept-prism"];
        let cli = decode_cli_context(
            include_bytes!("../../benchmarks/results/hst1-host-context/cli.json"),
            1,
            &ids,
        )
        .unwrap();
        let mcp = decode_mcp_context(
            include_bytes!("../../benchmarks/results/hst1-host-context/mcp.json"),
            2,
            1,
            &ids,
        )
        .unwrap();
        assert_eq!(cli, mcp);
        assert_eq!(cli.active_kernel_entity_count(), 1);
        assert!(!cli.authoring_authorized());
    }
}
