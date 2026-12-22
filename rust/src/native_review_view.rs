//! One read-only novice-facing native evidence review surface. It consumes
//! explicit supplied bytes; does not read paths/URLs, connect CAD or grant writes.
use crate::{
    cad_reviewed_evidence::{bind_reviewed_dxf_evidence, ReviewedPins},
    durable_native_review::{bind_durable_native_review, DurableNativeState, DurablePins},
    explicit_host_context::decode_cli_context,
    native_component_review::{bind_component_archive, read_component_status},
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub const MAX_NATIVE_REVIEW_BYTES: usize = 32 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    ExplicitContext {
        report: String,
        report_sha256: String,
        revision: u64,
        entity_ids: Vec<String>,
    },
    Durable {
        base: String,
        request: String,
        marker: String,
        status: String,
        terminal: Option<String>,
        base_sha256: String,
        request_sha256: String,
        marker_sha256: String,
        status_sha256: String,
        terminal_sha256: Option<String>,
    },
    Component {
        status: String,
        status_sha256: String,
        archive: Option<String>,
        archive_sha256: Option<String>,
    },
    ReviewedCad {
        source_utf8: String,
        exact: String,
        audit: String,
        bundle: String,
        source_sha256: String,
        exact_sha256: String,
        audit_sha256: String,
        bundle_sha256: String,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NativeReviewView {
    pub schema: &'static str,
    pub state: &'static str,
    pub summary_zh: String,
    pub limitation_zh: &'static str,
    pub next_review: &'static str,
    pub facts: Value,
    pub live_authoring_authorized: bool,
    pub automatic_replay_allowed: bool,
}
fn bad() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "native review requires named, bounded and consistent supplied evidence",
    )
}
fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for b in Sha256::digest(bytes) {
        write!(&mut s, "{b:02x}").expect("String write");
    }
    s
}
fn view(
    state: &'static str,
    summary_zh: String,
    limitation_zh: &'static str,
    next_review: &'static str,
    facts: Value,
) -> NativeReviewView {
    NativeReviewView {
        schema: "tomoai.native-review/1",
        state,
        summary_zh,
        limitation_zh,
        next_review,
        facts,
        live_authoring_authorized: false,
        automatic_replay_allowed: false,
    }
}
pub fn run_native_review(raw: &[u8]) -> Result<NativeReviewView> {
    if raw.len() > MAX_NATIVE_REVIEW_BYTES {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "native review input byte budget",
        ));
    }
    let v = strict_json_bounded(raw, MAX_NATIVE_REVIEW_BYTES).map_err(|_| bad())?;
    if !v.is_object() {
        return Err(bad());
    }
    let nullable = match v["kind"].as_str() {
        Some("durable") => &["terminal", "terminal_sha256"][..],
        Some("component") => &["archive", "archive_sha256"][..],
        _ => &[],
    };
    if nullable.iter().any(|k| v.get(k).is_none()) {
        return Err(bad());
    }
    let input: Input = serde_json::from_value(v).map_err(|_| bad())?;
    match input {
        Input::ExplicitContext {
            report,
            report_sha256,
            revision,
            entity_ids,
        } => {
            if digest(report.as_bytes()) != report_sha256 || entity_ids.len() > 64 {
                return Err(bad());
            }
            let ids = entity_ids.iter().map(String::as_str).collect::<Vec<_>>();
            let q = decode_cli_context(report.as_bytes(), revision, &ids).map_err(|_| bad())?;
            Ok(view(
                "explicit_kernel_context",
                format!(
                    "这份检查点报告列出 {} 个指定对象（版本 {}），与提交的摘要和对象列表一致。",
                    q.requested_entities().len(),
                    q.revision()
                ),
                "未连接当前工程、未识别实时视口选区，也不授予写入权限。",
                "inspect_context",
                json!({"revision":q.revision(),"explicit_entity_count":q.requested_entities().len(),"active_kernel_entity_count":q.active_kernel_entity_count(),"has_source_units":q.source_units().is_some(),"report_sha256":report_sha256}),
            ))
        }
        Input::Durable {
            base,
            request,
            marker,
            status,
            terminal,
            base_sha256,
            request_sha256,
            marker_sha256,
            status_sha256,
            terminal_sha256,
        } => {
            let r = bind_durable_native_review(
                base.as_bytes(),
                request.as_bytes(),
                marker.as_bytes(),
                status.as_bytes(),
                terminal.as_deref().map(str::as_bytes),
                DurablePins {
                    base: &base_sha256,
                    request: &request_sha256,
                    marker: &marker_sha256,
                    status: &status_sha256,
                    terminal: terminal_sha256.as_deref(),
                },
            )?;
            let (state, summary, next) = match r.state {
                DurableNativeState::CommittedReceiptConsistent => (
                    "isolated_receipt_consistent",
                    format!(
                        "所提供的隔离编辑回执彼此一致，涉及 {} 个对象。",
                        r.changed_entity_ids.len()
                    ),
                    "inspect_isolated_artifact",
                ),
                DurableNativeState::UnknownNoReplay => (
                    "unknown_no_replay",
                    "请求结果未知；只查询原请求状态，绝不重发。".into(),
                    "query_original_status_only",
                ),
                DurableNativeState::RefusedReceiptConsistent => (
                    "isolated_refused_receipt",
                    "所提供的隔离回执显示请求被拒，附带检查点与原件一致。".into(),
                    "inspect_refusal",
                ),
            };
            Ok(view(
                state,
                summary,
                "未认证实时工程写入、生产者身份或跨存储去重；不能据此宣称当前工程已改变。",
                next,
                json!({"revision_before":r.base_revision,"terminal_revision":r.terminal_revision,"changed_entity_count":r.changed_entity_ids.len(),"protected_body_count":r.protected_body_count,"status_sha256":r.status_sha256,"terminal_sha256":r.terminal_sha256}),
            ))
        }
        Input::Component {
            status,
            status_sha256,
            archive,
            archive_sha256,
        } => {
            let r = match (archive, archive_sha256) {
                (Some(a), Some(p)) => {
                    bind_component_archive(status.as_bytes(), &status_sha256, a.as_bytes(), &p)?
                }
                (None, None) => read_component_status(status.as_bytes(), &status_sha256)?,
                _ => return Err(bad()),
            };
            let cells: usize = r.grids.iter().map(|g| g.cells.len()).sum();
            let (state, summary, next) = if r.archive_bound {
                (
                    "isolated_component_identity_bound",
                    format!(
                        "隔离原档中的 {} 个洞口关系、{} 个柱网单元与报告对象编号一致。",
                        r.bindings.len(),
                        cells
                    ),
                    "inspect_native_prepare",
                )
            } else {
                (
                    "component_report_only",
                    format!(
                        "已读取声明中的 {} 个洞口关系、{} 个柱网单元；原档尚未绑定。",
                        r.bindings.len(),
                        cells
                    ),
                    "supply_original_archive",
                )
            };
            Ok(view(
                state,
                summary,
                "不是实时选区或独立几何重放；任何编辑仍需要原生准备及可信宿主确认。",
                next,
                json!({"epoch":r.epoch,"revision":r.revision,"opening_relations":r.bindings.len(),"grid_cells":cells,"archive_bound":r.archive_bound,"status_sha256":r.status_sha256,"archive_sha256":r.archive_sha256}),
            ))
        }
        Input::ReviewedCad {
            source_utf8,
            exact,
            audit,
            bundle,
            source_sha256,
            exact_sha256,
            audit_sha256,
            bundle_sha256,
        } => {
            let r = bind_reviewed_dxf_evidence(
                source_utf8.as_bytes(),
                exact.as_bytes(),
                audit.as_bytes(),
                bundle.as_bytes(),
                ReviewedPins {
                    source: &source_sha256,
                    exact: &exact_sha256,
                    audit: &audit_sha256,
                    bundle: &bundle_sha256,
                },
            )?;
            Ok(view(
                "reviewed_partial_cad_binding",
                format!(
                    "已将 {} 个曲线片段与原图记录对上；另有 {} 项源记录和 {} 项原生片段未纳入。",
                    r.admitted.len(),
                    r.omitted_source_records,
                    r.omitted_session_segments
                ),
                "仅核对可检查的来源身份；不证明导入资格、整档、三维复原、许可或当前工程导入。",
                "inspect_source_omissions",
                json!({"admitted_fragments":r.admitted.len(),"omitted_source_records":r.omitted_source_records,"omitted_session_segments":r.omitted_session_segments,"raw_occurrence_identity_verified":r.raw_occurrence_identity_verified,"raw_occurrence_import_eligibility_verified":false,"source_sha256":r.source_sha256,"bundle_sha256":r.bundle_sha256}),
            ))
        }
    }
}
/// Bounded JSON form. The existing MCP stdio frame cap still applies;
/// large raw packets should use the CLI stdin carrier, not external paths.
pub fn native_review_schema() -> Value {
    let text = json!({"type":"string"});
    let nullable = json!({"type":["string","null"]});
    let pin = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    let optional_pin = json!({"anyOf":[pin,{"type":"null"}]});
    let closed = |properties: Value| {
        let keys = properties
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        json!({"type":"object","properties":properties,"required":keys,"additionalProperties":false})
    };
    json!({"type":"object","oneOf":[
        closed(json!({"kind":{"const":"explicit_context"},"report":text,"report_sha256":pin,"revision":{"type":"integer","minimum":0,"maximum":crate::types::MAX_SAFE_INTEGER},"entity_ids":{"type":"array","items":text,"maxItems":64}})),
        closed(json!({"kind":{"const":"durable"},"base":text,"request":text,"marker":text,"status":text,"terminal":nullable,"base_sha256":pin,"request_sha256":pin,"marker_sha256":pin,"status_sha256":pin,"terminal_sha256":optional_pin})),
        closed(json!({"kind":{"const":"component"},"status":text,"status_sha256":pin,"archive":nullable,"archive_sha256":optional_pin})),
        closed(json!({"kind":{"const":"reviewed_cad"},"source_utf8":text,"exact":text,"audit":text,"bundle":text,"source_sha256":pin,"exact_sha256":pin,"audit_sha256":pin,"bundle_sha256":pin}))
    ]})
}
