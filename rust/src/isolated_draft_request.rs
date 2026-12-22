//! Bounded transport for existing source-bound draft binders. The only
//! output is an unexecuted batch candidate for a NEW isolated checkpoint.
//! No CAD host, paths, URL, arbitrary command JSON or authorization input.
use crate::{
    architectural_reference_batch::bind_isolated_concept_box,
    architectural_reference_box::{
        propose_architectural_reference_box, AssumedHeight, HeightBasis,
    },
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::CadReferenceSelection,
    optimization::optimize_column_grid,
    optimization_evidence::parse_optimization,
    osm_inventory::ElementKind,
    osm_site_review::{review_osm_site, OsmHeightStatus},
    reference_batch::bind_nominal_envelope,
    reference_evidence::{parse_reference_evidence, propose_nominal_envelope},
    request::strict_json_bounded,
    site_profile::{propose_conceptual_prism, ConceptualScope},
    site_profile_batch::{
        bind_conceptual_prism, ConceptExtrusionAssumptions, ConceptGroundAssumption,
        ConceptHeightAssumption,
    },
    source_receipt::{parse_source_receipt, AcquisitionReceipt},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub const MAX_PREPARE_BYTES: usize = 2 * 1024 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    destination: String,
    input: Input,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    NominalEnvelope {
        evidence_json: String,
    },
    CadConcept {
        source_utf8: String,
        exact_report_json: String,
        source_sha256: String,
        report_sha256: String,
        selections: Vec<CadReferenceSelection>,
        assumed_height_mm: u64,
        height_basis: String,
    },
    OsmConcept {
        source_xml: String,
        source_receipt_json: String,
        projected_ring_json: String,
        supplied_scope: ConceptualScope,
        ground_assumption: String,
        height_assumption: String,
    },
    Optimization {
        evidence_json: String,
    },
}
#[derive(Serialize)]
pub struct DraftPreparation {
    pub schema: &'static str,
    pub state: &'static str,
    pub scope: &'static str,
    pub proposal: Value,
    pub batch: Option<Value>,
    pub execution_authorized: bool,
    pub requires_native_prepare: bool,
    pub requires_user_confirmation: bool,
    pub actual_geometry_generated: bool,
}
fn bad(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn view(
    state: &'static str,
    scope: &'static str,
    proposal: impl Serialize,
    batch: Option<String>,
) -> Result<DraftPreparation> {
    Ok(DraftPreparation {
        schema: "tomoai.isolated-draft-preparation/1",
        state,
        scope,
        proposal: serde_json::to_value(proposal).map_err(|_| bad("无法编码提案"))?,
        batch: batch
            .map(|s| serde_json::from_str(&s).map_err(|_| bad("无法编码原生批次候选")))
            .transpose()?,
        execution_authorized: false,
        requires_native_prepare: true,
        requires_user_confirmation: true,
        actual_geometry_generated: false,
    })
}
pub fn run_isolated_draft_prepare(bytes: &[u8]) -> Result<DraftPreparation> {
    if bytes.len() > MAX_PREPARE_BYTES {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "隔离提案请求超出总字节预算",
        ));
    }
    let v = strict_json_bounded(bytes, MAX_PREPARE_BYTES)
        .map_err(|_| bad("预备请求必须为严格具名JSON"))?;
    if !v.is_object() || !v["input"].is_object() {
        return Err(bad("预备请求必须为严格具名JSON"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("预备请求字段无效"))?;
    if r.schema != "tomoai.isolated-draft-prepare/1" || r.destination != "new_isolated_checkpoint" {
        return Err(bad("只接受新建隔离检查点提案"));
    }
    match r.input {
        Input::NominalEnvelope { evidence_json } => {
            let e = parse_reference_evidence(&evidence_json)?;
            let p = propose_nominal_envelope(&e)?;
            let b = bind_nominal_envelope(&e, &p, "nominal-reference-envelope")?;
            view(
                "isolated_batch_candidate",
                "reported_nominal_rectangular_envelope",
                p,
                Some(b.batch_json()?),
            )
        }
        Input::CadConcept {
            source_utf8,
            exact_report_json,
            source_sha256,
            report_sha256,
            selections,
            assumed_height_mm,
            height_basis,
        } => {
            if selections.len() != 4 || height_basis != "explicit_conceptual_assumption" {
                return Err(bad("只支持四条已明确选择的矩形轮廓及显式概念高度假设"));
            }
            let e = CadDiagnosticEvidence {
                source_sha256: Some(&source_sha256),
                report_sha256: Some(&report_sha256),
                source_bytes: Some(source_utf8.as_bytes()),
            };
            let h = AssumedHeight {
                height_mm: assumed_height_mm,
                basis: HeightBasis::UserExplicitConceptual,
            };
            let p = propose_architectural_reference_box(
                exact_report_json.as_bytes(),
                &e,
                &selections,
                &h,
            )?;
            let b =
                bind_isolated_concept_box(exact_report_json.as_bytes(), &e, &selections, &h, &p)?;
            view(
                "isolated_batch_candidate",
                "selected_source_rectangle_with_explicit_hypothesis",
                p,
                Some(b.batch_json()?),
            )
        }
        Input::OsmConcept {
            source_xml,
            source_receipt_json,
            projected_ring_json,
            supplied_scope,
            ground_assumption,
            height_assumption,
        } => {
            if ground_assumption != "local_zero_unknown_actual_ground_and_pilotis"
                || height_assumption != "reported_height_solid_prism_only"
            {
                return Err(bad("需明确地图标签高度和平底概念假设"));
            }
            let p = propose_conceptual_prism(&projected_ring_json, supplied_scope)?;
            let receipt = parse_source_receipt(&source_receipt_json)?;
            let review = review_osm_site(source_xml.as_bytes(), &receipt, &[&p.source_way_id])?;
            let AcquisitionReceipt::Bytes { sha256, .. } = &receipt.acquisition else {
                return Err(bad("需要实际地图快照字节"));
            };
            if sha256 != &p.declared_building_subset_sha256 {
                return Err(bad("投影报告与实际地图快照哈希不同"));
            }
            let report = strict_json_bounded(projected_ring_json.as_bytes(), 512 * 1024)
                .map_err(|_| bad("投影报告必须为严格JSON"))?;
            let row = review
                .inventory
                .building_records
                .iter()
                .find(|row| row.kind == ElementKind::Way && row.id == p.source_way_id)
                .ok_or_else(|| bad("缺少相应建筑记录"))?;
            let selected = &review.selected_ways[0];
            if report["source"]["way_version"].as_str() != Some(&selected.version.to_string())
                || row.node_refs.len() != p.source_node_ids.len() + 1
                || row.node_refs[..p.source_node_ids.len()] != p.source_node_ids
                || row.node_refs.last() != row.node_refs.first()
                || review.inventory.building_records.iter().any(|r| {
                    r.kind == ElementKind::Relation
                        && r.members
                            .iter()
                            .any(|m| m.kind == ElementKind::Way && m.id == row.id)
                })
            {
                return Err(bad("投影报告版本、闭合节点顺序或关系范围不一致"));
            }
            if !matches!(&selected.height_status, OsmHeightStatus::ObservedHeightTag { raw }
                if raw.bytes().all(|c| c.is_ascii_digit() || c == b'.')
                && raw.parse::<f64>().ok() == Some(p.reported_height_m))
            {
                return Err(bad("概念高度与地图原始标签不同"));
            }
            let b = bind_conceptual_prism(
                &projected_ring_json,
                supplied_scope,
                &p,
                "osm-concept-prism",
                ConceptExtrusionAssumptions {
                    ground: ConceptGroundAssumption::LocalZeroUnknownActualGroundAndPilotis,
                    height: ConceptHeightAssumption::ReportedHeightSolidPrismOnly,
                },
            )?;
            view(
                "isolated_batch_candidate",
                "caller_supplied_single_ring_reported_height_concept",
                json!({"concept":p,"source_identity_matched":true,"projection_independently_verified":false,"actual_ground_verified":false}),
                Some(b.batch_json()?),
            )
        }
        Input::Optimization { evidence_json } => {
            let r = parse_optimization(&evidence_json)?;
            let p = optimize_column_grid(&r)?;
            // Source object ID is still host-owned. No array batch fabricated.
            view(
                "optimization_intent_only",
                "conditional_conceptual_comparison_requires_native_source_binding",
                p,
                None,
            )
        }
    }
}
pub fn isolated_prepare_schema() -> Value {
    let s = json!({"type":"string"});
    let pin = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    fn closed(p: Value) -> Value {
        let keys = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        json!({"type":"object","properties":p,"required":keys,"additionalProperties":false})
    }
    closed(
        json!({"schema":{"const":"tomoai.isolated-draft-prepare/1"},"destination":{"const":"new_isolated_checkpoint"},"input":{"oneOf":[
          closed(json!({"kind":{"const":"nominal_envelope"},"evidence_json":s})),
          closed(json!({"kind":{"const":"cad_concept"},"source_utf8":s,"exact_report_json":s,"source_sha256":pin,"report_sha256":pin,
            "selections":{"type":"array","minItems":4,"maxItems":4,"items":closed(json!({"source_ordinal":{"type":"integer","minimum":1},"fragment_index":{"type":"integer","minimum":0}}))},
            "assumed_height_mm":{"type":"integer","minimum":1},"height_basis":{"const":"explicit_conceptual_assumption"}})),
          closed(json!({"kind":{"const":"osm_concept"},"source_xml":s,"source_receipt_json":s,"projected_ring_json":s,
            "supplied_scope":closed(json!({"grid":{"enum":["fine1_over1024_m","coarse125_mm"]},"source_ring_count":{"const":1},"reported_part_count":{"const":0},"source_geometry_complete":{"const":true}})),
            "ground_assumption":{"const":"local_zero_unknown_actual_ground_and_pilotis"},"height_assumption":{"const":"reported_height_solid_prism_only"}})),
          closed(json!({"kind":{"const":"optimization"},"evidence_json":s}))
        ]}}),
    )
}
