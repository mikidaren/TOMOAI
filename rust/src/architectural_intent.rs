//! Advisory architecture decisions linked to actual host-selected DWG observations.
//! A reference match authenticates a source location, never a model interpretation.
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[path = "architectural_intent_levels.rs"]
mod levels;
const CATEGORIES: [&str; 8] = [
    "view_role",
    "scale_anchor",
    "level_schedule",
    "anchor_registration",
    "floor_group_stacking",
    "facade_zone",
    "opening",
    "roof_use",
];
const MAX_CLAIMS: usize = 24;

#[derive(Clone, Copy, Debug, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    SourceReferenced,
    Inferred,
    AdjustableAssumption,
    Unknown,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Reference {
    InitialImage {
        image_index: u32,
    },
    CadRegion {
        receipt_id: u32,
        #[serde(default)]
        row_index: Option<usize>,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    prototype: String,
    #[serde(default)]
    part: Option<String>,
}
#[derive(Default, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    orientation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    floor_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    levels_mm: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_span: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nominal_span_mm: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opening_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    roof_use: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    category: String,
    basis: Basis,
    note: String,
    #[serde(default)]
    references: Vec<Reference>,
    #[serde(default)]
    targets: Vec<Target>,
    #[serde(default)]
    detail: Detail,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    #[serde(default)]
    claims: Vec<Value>,
    #[serde(default)]
    levels: Vec<Value>,
}

/// This is a separate advisory field on a CAD layout decision, not the native
/// geometry recipe. Missing or malformed claims are not geometry errors.
pub fn schema() -> Value {
    let mut s = json!({"type":"object","additionalProperties":false,"properties":{"claims":{"type":"array","maxItems":MAX_CLAIMS,"items":{"type":"object","additionalProperties":false,"required":["category","basis","note"],"properties":{"category":{"enum":CATEGORIES},"basis":{"enum":["source_referenced","inferred","adjustable_assumption","unknown"]},"note":{"type":"string","maxLength":220},"references":{"type":"array","maxItems":4,"items":{"oneOf":[{"type":"object","additionalProperties":false,"required":["kind","image_index"],"properties":{"kind":{"const":"initial_image"},"image_index":{"type":"integer","minimum":1}}},{"type":"object","additionalProperties":false,"required":["kind","receipt_id"],"properties":{"kind":{"const":"cad_region"},"receipt_id":{"type":"integer","minimum":1},"row_index":{"type":"integer","minimum":1,"description":"1-based index in actual returned rows, not global source row"}}}]}},"targets":{"type":"array","maxItems":8,"items":{"type":"object","additionalProperties":false,"required":["prototype"],"properties":{"prototype":{"type":"string"},"part":{"type":"string"}}}},"detail":{"type":"object","additionalProperties":false,"properties":{"view_role":{"enum":["plan","elevation","section","detail","unknown"]},"orientation":{"enum":["north","east","south","west","source_left","source_right","source_front","source_rear","unknown"]},"floor_count":{"type":"integer","minimum":1},"levels_mm":{"type":"array","maxItems":128,"items":{"type":"integer"}},"source_span":{"type":"number","exclusiveMinimum":0,"description":"Uncertified raw drawing span"},"nominal_span_mm":{"type":"integer","minimum":1},"zone":{"type":"string","maxLength":64},"opening_type":{"enum":["window","door","portal","other","unknown"]},"roof_use":{"enum":["accessible","maintenance_only","inaccessible","mixed","unknown"]}}}}}}}});
    s["properties"]["levels"] = levels::schema(
        s["properties"]["claims"]["items"]["properties"]["references"]["items"].clone(),
    );
    s
}
fn clean(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
}
fn one_of(v: &Option<String>, options: &[&str]) -> bool {
    v.as_deref().is_none_or(|s| options.contains(&s))
}
fn meaningful_detail(category: &str, d: &Detail) -> bool {
    let known = |s: &Option<String>| s.as_deref().is_some_and(|s| s != "unknown");
    match category {
        "view_role" => known(&d.view_role),
        "scale_anchor" => d.source_span.is_some() && d.nominal_span_mm.is_some(),
        "level_schedule" => d.floor_count.is_some() || !d.levels_mm.is_empty(),
        "anchor_registration" | "floor_group_stacking" => false, // actual structured levels decide these
        "facade_zone" => known(&d.orientation) && d.zone.is_some(),
        "opening" => known(&d.opening_type),
        "roof_use" => known(&d.roof_use),
        _ => false,
    }
}
fn valid_detail(d: &Detail) -> bool {
    one_of(
        &d.view_role,
        &["plan", "elevation", "section", "detail", "unknown"],
    ) && one_of(
        &d.orientation,
        &[
            "north",
            "east",
            "south",
            "west",
            "source_left",
            "source_right",
            "source_front",
            "source_rear",
            "unknown",
        ],
    ) && one_of(
        &d.opening_type,
        &["window", "door", "portal", "other", "unknown"],
    ) && one_of(
        &d.roof_use,
        &[
            "accessible",
            "maintenance_only",
            "inaccessible",
            "mixed",
            "unknown",
        ],
    ) && d.zone.as_deref().is_none_or(|s| clean(s, 64))
        && d.floor_count.is_none_or(|n| (1..=4096).contains(&n))
        && d.levels_mm.len() <= 128
        && d.source_span.is_none_or(|n| n.is_finite() && n > 0.)
        && d.nominal_span_mm.is_none_or(|n| n > 0)
}
fn digest(v: &Value) -> String {
    crate::agent_loop::hash(&serde_json::to_vec(v).expect("JSON value"))
}
fn reference(r: &Reference, binding: &Value, observations: &[(u32, Value)]) -> Option<Value> {
    let cad = &binding["cad_drawing"];
    let source = cad["source_sha256"].as_str()?;
    match r {
        Reference::InitialImage { image_index } => {
            let actual = cad["images"]
                .as_array()?
                .iter()
                .find(|x| x["image_index"] == *image_index)?;
            let host = binding["images"]
                .as_array()?
                .iter()
                .find(|x| x["image_index"] == *image_index)?;
            if actual["sha256"] != host["encoded_sha256"] || actual["sha256"].as_str().is_none() {
                return None;
            }
            Some(
                json!({"kind":"initial_image","image_index":image_index,"source_sha256":source,"encoded_sha256":host["encoded_sha256"],"region_xy":actual["region_xy"]}),
            )
        }
        Reference::CadRegion {
            receipt_id,
            row_index,
        } => {
            let actual = &observations.iter().find(|(i, _)| i == receipt_id)?.1;
            if actual["schema"] != "tomoai.cad-region-evidence/1"
                || actual["source_sha256"] != source
            {
                return None;
            }
            let kind = actual["kind"].as_str()?;
            if !matches!(
                kind,
                "geometry" | "annotations" | "visual" | "source_evidence"
            ) {
                return None;
            }
            let row = match row_index {
                Some(i) => Some(actual["rows"].as_array()?.get(i.checked_sub(1)?)?),
                None => None,
            };
            // Empty numeric pages are not positive evidence. Visual receipt
            // proves a native projection exists, not that its interpretation is correct.
            if row.is_none() && kind != "visual" && actual["rows"].as_array()?.is_empty() {
                return None;
            }
            Some(
                json!({"kind":"cad_region","receipt_id":receipt_id,"source_sha256":source,"observation_kind":kind,"region_xy":actual["region_xy"],"observation_sha256":digest(actual),"row_index":row_index,"row_sha256":row.map(digest),"source_handle_path_hex":row.map(|r|r["source_handle_path_hex"].clone()),"root_handle_hex":row.map(|r|r["root_handle_hex"].clone()),"member_handle_hex":row.map(|r|r["member_handle_hex"].clone()),"source_entity_type_code":row.map(|r|r["source_entity_type_code"].clone()),"source_dxf_class_name":row.map(|r|r["source_dxf_class_name"].clone()),"native_png_sha256":actual["image"]["native_png_sha256"]}),
            )
        }
    }
}
fn target(t: &Target, args: &Value) -> Option<Value> {
    let p = args["prototypes"]
        .as_array()?
        .iter()
        .find(|p| p["key"] == t.prototype)?;
    if let Some(key) = &t.part {
        let part = p["parts"].as_array()?.iter().find(|r| r["key"] == *key)?;
        return Some(json!({"prototype":t.prototype,"part":key,"role":part["role"]}));
    }
    Some(json!({"prototype":t.prototype}))
}
/// Called only by the owning CAD agent after local MCP preparation. Input is
/// advisory; output never changes the exact geometry arguments or grants writes.
pub(crate) fn build(
    raw: Option<&Value>,
    binding: &Value,
    observations: &[(u32, Value)],
    args: &Value,
) -> Value {
    let parsed = raw.and_then(|v| serde_json::from_value::<Intent>(v.clone()).ok());
    let mut level_rows = Vec::new();
    let mut level_summary = levels::build(Vec::new(), binding, observations, args).1;
    let mut rows = Vec::new();
    let mut rejected = 0;
    let mut referenced = BTreeSet::new();
    let mut represented = BTreeSet::new();
    if let Some(intent) = parsed {
        (level_rows, level_summary) = levels::build(intent.levels, binding, observations, args);
        rejected += intent.claims.len().saturating_sub(MAX_CLAIMS);
        for v in intent.claims.into_iter().take(MAX_CLAIMS) {
            let Ok(mut c) = serde_json::from_value::<Claim>(v) else {
                rejected += 1;
                continue;
            };
            if c.category == "floor_levels" {
                c.category = "level_schedule".into();
            }
            if !CATEGORIES.contains(&c.category.as_str())
                || !clean(&c.note, 220)
                || !valid_detail(&c.detail)
                || c.references.len() > 4
                || c.targets.len() > 8
            {
                rejected += 1;
                continue;
            }
            let refs = c
                .references
                .iter()
                .filter_map(|r| reference(r, binding, observations))
                .collect::<Vec<_>>();
            let targets = c
                .targets
                .iter()
                .filter_map(|t| target(t, args))
                .collect::<Vec<_>>();
            let refs_valid = !refs.is_empty() && refs.len() == c.references.len();
            let target_valid = !targets.is_empty() && targets.len() == c.targets.len();
            let target_required =
                matches!(c.category.as_str(), "facade_zone" | "opening" | "roof_use");
            let target_ok = c.targets.len() == targets.len() && (!target_required || target_valid);
            let effective = match c.basis {
                Basis::SourceReferenced if refs_valid && target_ok => Basis::SourceReferenced,
                Basis::SourceReferenced => Basis::Unknown,
                Basis::Inferred if refs_valid && target_ok => Basis::Inferred,
                Basis::Inferred => Basis::AdjustableAssumption,
                x => x,
            };
            represented.insert(c.category.clone());
            if matches!(effective, Basis::SourceReferenced)
                && meaningful_detail(&c.category, &c.detail)
            {
                referenced.insert(c.category.clone());
            }
            rows.push(json!({"category":c.category,"declared_basis":c.basis,"effective_basis":effective,"note":c.note,"detail":c.detail,"references":refs,"unresolved_reference_count":c.references.len()-refs.len(),"reference_integrity_verified":refs_valid,"targets":targets,"unresolved_target_count":c.targets.len()-targets.len(),"target_binding_verified":target_valid,"interpretation_verified":false}));
        }
    } else if raw.is_some() {
        rejected += 1;
    }
    for (category, field) in [
        ("level_schedule", "missing_level_schedule"),
        ("anchor_registration", "missing_common_anchor_registration"),
        ("floor_group_stacking", "missing_floor_group_binding"),
    ] {
        if level_summary["level_count"].as_u64().unwrap_or(0) > 0 {
            represented.insert(category.to_owned());
            if level_summary[field] == false {
                referenced.insert(category.to_owned());
            } else {
                referenced.remove(category);
            }
        }
    }
    let missing = CATEGORIES
        .iter()
        .filter(|s| !referenced.contains(**s))
        .collect::<Vec<_>>();
    let absent = CATEGORIES
        .iter()
        .filter(|s| !represented.contains(**s))
        .collect::<Vec<_>>();
    let state = if rows.is_empty() {
        "unbound_concept"
    } else if missing.is_empty() {
        "all_categories_source_referenced_unverified_interpretation"
    } else {
        "partial_or_assumption_only_concept"
    };
    json!({"schema":"tomoai.architectural-intent-ledger/1","state":state,"source_sha256":binding["cad_drawing"]["source_sha256"],"source_units":binding["cad_drawing"]["source_units"],"resolved_units":binding["cad_drawing"]["resolved_units"],"claims":rows,"levels":level_rows,"level_summary":level_summary,"rejected_claim_count":rejected,"summary":{"state":state,"accepted_claim_count":rows.len(),"level_summary":level_summary,"source_referenced_categories":referenced,"missing_critical_evidence":missing,"absent_categories":absent,"measurement_verified":false,"visual_likeness_verified":false,"architectural_fidelity_verified":false},"interpretation_verified":false,"measurement_verified":false,"visual_likeness_verified":false,"project_write_authorized":false})
}
/// Host-only advisory schedule validation before floor-stage geometry or against a complete layout.
/// A comparison is a source-coordinate hypothesis, never a physical datum.
fn schedule_axis_evidence(rows: &[Value], binding: &Value, observations: &[(u32, Value)]) -> Value {
    let source = &binding["cad_drawing"]["source_sha256"];
    let mut considered = Vec::new();
    for (id, observation) in observations {
        if observation["schema"] != "tomoai.cad-axis-registration-candidates/1"
            || observation["source_sha256"] != *source
        {
            continue;
        }
        let Some(ids) = observation["source_receipt_ids"]
            .as_array()
            .filter(|a| a.len() == 2)
        else {
            continue;
        };
        let mut matched = Vec::new();
        for source_id in ids {
            let Some((_, page)) = observations.iter().find(|(rid, p)| {
                Some(u64::from(*rid)) == source_id.as_u64()
                    && p["schema"] == "tomoai.cad-region-evidence/1"
                    && p["evidence_kind"] == "curves"
                    && p["source_sha256"] == *source
            }) else {
                continue;
            };
            let Some(region) = page["region_xy"].as_array() else {
                continue;
            };
            if region.len() != 4 {
                continue;
            }
            let matches = rows
                .iter()
                .filter(|l| l["plan_reference"]["region_xy"] == page["region_xy"])
                .map(|l| l["level_id"].clone())
                .collect::<Vec<_>>();
            matched.push(json!({"source_receipt_id":source_id,"region_xy":region,"exact_plan_region_level_candidates":matches}));
        }
        let fingerprint = &observation["axis_grid_fingerprint"];
        considered.push(json!({"comparison_receipt_id":id,"point_candidate_state":observation["state"],"grid_candidate_state":fingerprint["state"],"family_match_count":fingerprint["family_match_count"],"source_pages_complete":fingerprint["source_pages_complete"],"two_family_candidate_count":fingerprint["two_family_candidates"].as_array().map_or(0,Vec::len),"source_observations":matched,"physical_registration_verified":false}));
    }
    json!({"state":if considered.is_empty() {"not_compared"} else {"source_coordinate_candidates_only"},"comparisons":considered,"physical_registration_verified":false,"automatic_registration":false})
}

/// Host-only advisory schedule validation before floor-stage geometry or against a complete layout.
pub(crate) fn build_level_schedule(
    raw: &Value,
    binding: &Value,
    observations: &[(u32, Value)],
    layout_args: Option<&Value>,
) -> Value {
    let null = Value::Null;
    let (mut rows, summary) = levels::build(
        raw.as_array().cloned().unwrap_or_default(),
        binding,
        observations,
        layout_args.unwrap_or(&null),
    );
    // A shared project insertion datum is an editable model convention, not a
    // measured source anchor. Only fill omitted registrations; preserve every
    // declared datum, and leave contradictory/invalid declarations unresolved.
    if layout_args.is_none() && !rows.is_empty() {
        let explicit = rows
            .iter()
            .filter(|l| l["registration_declared"] == true)
            .collect::<Vec<_>>();
        let first = explicit.first().map(|l| &l["registration"]);
        let consistent = explicit.iter().all(|l| {
            let r = &l["registration"];
            r["nominal_registration_ready"] == true
                && first.is_some_and(|f| {
                    f["anchor_id"] == r["anchor_id"]
                        && f["world_anchor_xy_mm"] == r["world_anchor_xy_mm"]
                })
        });
        if consistent {
            let (anchor, world, origin) = if let Some(r) = first {
                (
                    r["anchor_id"].clone(),
                    r["world_anchor_xy_mm"].clone(),
                    "inherited_nominal_insertion_datum",
                )
            } else {
                (
                    json!("nominal-project-origin"),
                    json!([0, 0]),
                    "adjustable_default_project_origin",
                )
            };
            for l in &mut rows {
                if l["registration_declared"] == false {
                    l["execution_basis"] = json!("adjustable_assumption");
                    l["registration"] = json!({"anchor_id":anchor,"declared_anchor_id":null,"world_anchor_xy_mm":world,
                        "source_anchor_xy":null,"rotation_degrees":null,"mm_per_source_unit":null,
                        "declared_basis":"adjustable_assumption","effective_basis":"adjustable_assumption","execution_basis":"adjustable_assumption",
                        "insertion_datum_origin":origin,"model_declared_insertion_datum":false,"nominal_registration_ready":true,
                        "source_transform_complete":false,"references":[],"reference_integrity_verified":false,"anchor_in_plan_region":false,
                        "native_source_point_matched":false,"direction_advisory":{"state":"unknown","orientation_verified":false},
                        "orientation_verified":false,"shared_physical_point_verified":false,"scale_verified":false});
                }
                l["registration"]["common_nominal_world_anchor_consistent"] = json!(true);
            }
        }
    }
    let ready = summary["rejected_level_count"] == 0
        && !rows.is_empty()
        && rows.iter().all(|l| {
            l["elevation_mm"].is_i64()
                && l["elevation_basis"] == "source_referenced"
                && l["elevation_reference_integrity_verified"] == true
                && l["plan_reference"].is_object()
                && l["plan_reference"]["kind"] != "reference_set_candidate"
                && l["registration"]["anchor_in_plan_region"] == true
                && l["registration"]["native_source_point_matched"] == true
                && l["registration"]["source_transform_complete"] == true
                && l["registration"]["reference_integrity_verified"] == true
                && l["registration"]["effective_basis"] == "source_referenced"
                && (rows.len() == 1
                    || l["registration"]["common_nominal_world_anchor_consistent"] == true)
                && l["group_binding"]["unique_level_group"] == true
        });
    let mut nominal_elevations = BTreeSet::new();
    let mut nominal_levels = BTreeSet::new();
    let concept_ready = summary["rejected_level_count"] == 0
        && !rows.is_empty()
        && rows.iter().all(|l| {
            l["elevation_mm"].as_i64().is_some_and(|z| {
                (-1_000_000_000..=1_000_000_000).contains(&z) && nominal_elevations.insert(z)
            }) && l["level_id"]
                .as_str()
                .is_some_and(|id| nominal_levels.insert(id))
                && l["registration"]["nominal_registration_ready"] == true
                && (rows.len() == 1
                    || l["registration"]["common_nominal_world_anchor_consistent"] == true)
                && l["group_binding"]["unique_level_group"] == true
        });
    let execution_basis = if concept_ready
        && rows
            .iter()
            .all(|l| l["execution_basis"] == "source_referenced")
    {
        "source_referenced"
    } else {
        "adjustable_assumption"
    };
    let axis_evidence = schedule_axis_evidence(&rows, binding, observations);
    json!({"schema":"tomoai.architectural-level-schedule/1","source_sha256":binding["cad_drawing"]["source_sha256"],"source_axis_evidence":axis_evidence,"levels":rows,"summary":summary,"ready_for_progressive_floor_stages":ready,"concept_execution_ready":concept_ready,"execution_basis":execution_basis,"native_geometry_generated":false,"project_write_authorized":false,"survey_verified":false,"measurement_verified":false})
}
/// Source-subject classification is the model's interpretation of admitted
/// same-source evidence, not a host-verified identity or building type.
pub(crate) fn classify_schedule_subject(
    receipt: &mut Value,
    subject: Option<&str>,
    raw_refs: &[Value],
    binding: &Value,
    obs: &[(u32, Value)],
) {
    const MAX_SUBJECT_REFS: usize = 256; // same scale as the admitted level schedule
    let references = raw_refs
        .iter()
        .take(MAX_SUBJECT_REFS)
        .filter_map(|v| serde_json::from_value::<Reference>(v.clone()).ok())
        .filter_map(|r| reference(&r, binding, obs))
        .collect::<Vec<_>>();
    let refs_valid = !references.is_empty() && references.len() == raw_refs.len();
    let declared = subject
        .filter(|s| matches!(*s, "building" | "non_building_component" | "unknown"))
        .unwrap_or("unknown");
    let effective = if declared == "unknown" || references.is_empty() {
        "unknown"
    } else {
        declared
    };
    receipt["declared_subject"] = json!(declared);
    receipt["subject"] = json!(effective);
    receipt["subject_reference_count"] = json!(raw_refs.len());
    receipt["subject_reference_resolved_count"] = json!(references.len());
    receipt["subject_reference_not_checked_count"] =
        json!(raw_refs.len().saturating_sub(MAX_SUBJECT_REFS));
    receipt["subject_reference_invalid_count"] = json!(raw_refs
        .len()
        .min(MAX_SUBJECT_REFS)
        .saturating_sub(references.len()));
    receipt["subject_references"] = json!(references);
    receipt["subject_reference_integrity_verified"] = json!(refs_valid);
    receipt["subject_reference_coverage"] = json!(if references.is_empty() {
        "none"
    } else if refs_valid {
        "complete"
    } else {
        "partial"
    });
    receipt["subject_interpretation_verified"] = json!(false);
    receipt["non_building_fallback_eligible"] = json!(
        effective == "non_building_component"
            && refs_valid
            && receipt["summary"]["rejected_level_count"] == 0
            && receipt["levels"].as_array().is_some_and(Vec::is_empty)
    );
    receipt["ready_for_progressive_floor_stages"] =
        json!(effective == "building" && receipt["ready_for_progressive_floor_stages"] == true);
    receipt["concept_execution_ready"] = json!(
        declared == "building"
            && binding["cad_drawing"]["source_sha256"].is_string()
            && receipt["concept_execution_ready"] == true
    );
    if effective != "building" {
        receipt["execution_basis"] = json!("adjustable_assumption");
    }
}
/// Compact advisory projection for an actual supervisor with the original initial
/// images. Regional numeric rows/zoom images remain local unless independently
/// admitted; a hash is not a visual observation.
pub fn review_summary(ledger: &Value, current_native_revision: bool) -> Value {
    if ledger["schema"] != "tomoai.architectural-intent-ledger/1" {
        return json!({"state":"unbound_concept","current_native_revision":current_native_revision,"missing_critical_evidence":CATEGORIES,"measurement_verified":false,"visual_likeness_verified":false});
    }
    let rows = ledger["claims"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut summary = json!({"schema":"tomoai.architectural-intent-review-summary/1","source_sha256":ledger["source_sha256"],"summary":ledger["summary"],"current_native_revision":current_native_revision,"claims":[],"claims_omitted_count":rows.len(),"regional_query_content_available_to_reviewer":false,"measurement_verified":false,"visual_likeness_verified":false});
    let mut accepted = Vec::new();
    for (index, c) in rows.iter().enumerate() {
        let refs=c["references"].as_array().into_iter().flatten().map(|r|json!({"kind":r["kind"],"image_index":r["image_index"],"encoded_sha256":r["encoded_sha256"],"receipt_id":r["receipt_id"],"row_index":r["row_index"],"region_xy":r["region_xy"],"available_in_original_image_set":r["kind"]=="initial_image"})).collect::<Vec<_>>();
        let mut next = accepted.clone();
        next.push(json!({"source_claim_index":index+1,"category":c["category"],"effective_basis":c["effective_basis"],"note":c["note"],"detail":c["detail"],"references":refs,"targets":c["targets"],"reference_integrity_verified":c["reference_integrity_verified"],"target_binding_verified":c["target_binding_verified"],"interpretation_verified":false}));
        summary["claims"] = json!(next);
        if serde_json::to_vec(&summary).map_or(true, |b| b.len() > 6 * 1024) {
            break;
        }
        accepted = next;
    }
    summary["claims_omitted_count"] = json!(rows.len() - accepted.len());
    summary["claims"] = json!(accepted);
    let levels = ledger["levels"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut admitted_levels = Vec::new();
    for (index, l) in levels.iter().enumerate() {
        let mut next = admitted_levels.clone();
        next.push(json!({"source_level_index":index+1,"level_id":l["level_id"],"elevation_mm":l["elevation_mm"],"elevation_basis":l["elevation_basis"],"elevation_references":l["elevation_references"],"plan_reference":l["plan_reference"],"registration":l["registration"],"group_binding":l["group_binding"],"stage_state":l["stage_state"]}));
        summary["levels"] = json!(next);
        if serde_json::to_vec(&summary).map_or(true, |b| b.len() > 10 * 1024) {
            break;
        }
        admitted_levels = next;
    }
    summary["levels_omitted_count"] = json!(levels.len() - admitted_levels.len());
    summary["levels"] = json!(admitted_levels);
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflicting_world_anchor_is_not_a_registered_floor_schedule() {
        let binding = json!({"cad_drawing":{"schema":"tomoai.local-cad-drawing-context/1","source_sha256":"source","images":[{"image_index":1,"sha256":"image","region_xy":[0,0,10,10]}]},"images":[{"image_index":1,"encoded_sha256":"image"}]});
        let q = json!({"kind":"initial_image","image_index":1});
        let levels=[("a",0,"a",[0,0]),("b",3000,"b",[1000,0])].iter().map(|(id,z,group,xy)|json!({"level_id":id,"elevation_mm":z,"elevation_basis":"adjustable_assumption","plan_reference":q,"group":group,"registration":{"anchor_id":"shared","source_anchor_xy":[1,1],"world_anchor_xy_mm":xy,"rotation_degrees":0,"mm_per_source_unit":1,"basis":"source_referenced","references":[q]}})).collect::<Vec<_>>();
        let r = build_level_schedule(&json!(levels), &binding, &[], None);
        assert_eq!(r["ready_for_progressive_floor_stages"], false);
        assert_eq!(r["summary"]["level_count"], 2);
        assert_eq!(
            r["levels"][0]["registration"]["common_nominal_world_anchor_consistent"],
            false
        );
        assert_eq!(
            r["levels"][1]["registration"]["shared_physical_point_verified"],
            false
        );
        assert_eq!(r["native_geometry_generated"], false);
    }
    #[test]
    fn explicit_nominal_datum_allows_concept_without_claiming_source_registration() {
        let binding = json!({"cad_drawing":{"source_sha256":"generic"}});
        let levels = json!([
            {"level_id":"Lower floor","elevation_mm":0,"elevation_basis":"adjustable_assumption",
             "registration":{"anchor_id":"Common model datum","world_anchor_xy_mm":[1500,-2500],"basis":"adjustable_assumption"}},
            {"level_id":"upper","elevation_mm":3125,"elevation_basis":"inferred",
             "registration":{"anchor_id":"Common model datum","world_anchor_xy_mm":[1500,-2500],"basis":"adjustable_assumption"}}
        ]);
        let r = build_level_schedule(&levels, &binding, &[], None);
        assert_eq!(r["concept_execution_ready"], true);
        assert_eq!(r["ready_for_progressive_floor_stages"], false);
        assert_eq!(r["execution_basis"], "adjustable_assumption");
        assert_eq!(r["survey_verified"], false);
        let a = &r["levels"][0];
        let b = &r["levels"][1];
        assert_eq!(a["declared_level_id"], "Lower floor");
        assert_ne!(a["group_binding"]["group"], b["group_binding"]["group"]);
        assert_eq!(
            a["registration"]["anchor_id"],
            b["registration"]["anchor_id"]
        );
        assert_eq!(
            a["registration"]["world_anchor_xy_mm"],
            json!([1500, -2500])
        );
        assert_eq!(a["registration"]["source_anchor_xy"], Value::Null);
        assert_eq!(a["registration"]["rotation_degrees"], Value::Null);
        assert_eq!(a["registration"]["mm_per_source_unit"], Value::Null);
        assert_eq!(a["registration"]["native_source_point_matched"], false);
        assert_eq!(a["registration"]["orientation_verified"], false);
        assert_eq!(
            a["registration"]["common_nominal_world_anchor_consistent"],
            true
        );
        let mut incomplete = levels.clone();
        incomplete[1]
            .as_object_mut()
            .unwrap()
            .remove("registration");
        let inherited = build_level_schedule(&incomplete, &binding, &[], None);
        assert_eq!(inherited["concept_execution_ready"], true);
        assert_eq!(
            inherited["levels"][1]["registration"]["world_anchor_xy_mm"],
            json!([1500, -2500])
        );
        assert_eq!(
            inherited["levels"][1]["registration"]["insertion_datum_origin"],
            "inherited_nominal_insertion_datum"
        );
        incomplete[0]
            .as_object_mut()
            .unwrap()
            .remove("registration");
        let defaulted = build_level_schedule(&incomplete, &binding, &[], None);
        assert_eq!(defaulted["concept_execution_ready"], true);
        assert_eq!(defaulted["ready_for_progressive_floor_stages"], false);
        assert_eq!(
            defaulted["levels"][0]["registration"]["world_anchor_xy_mm"],
            json!([0, 0])
        );
        assert_eq!(
            defaulted["levels"][0]["registration"]["insertion_datum_origin"],
            "adjustable_default_project_origin"
        );
        assert_eq!(
            defaulted["levels"][0]["registration"]["source_anchor_xy"],
            Value::Null
        );
        assert_eq!(
            defaulted["levels"][0]["registration"]["native_source_point_matched"],
            false
        );
        let mut conflict = levels.clone();
        conflict[1]["registration"]["world_anchor_xy_mm"] = json!([10, 20]);
        assert_eq!(
            build_level_schedule(&conflict, &binding, &[], None)["concept_execution_ready"],
            false
        );
        let mut duplicate = levels;
        duplicate[1]["elevation_mm"] = json!(0);
        assert_eq!(
            build_level_schedule(&duplicate, &binding, &[], None)["concept_execution_ready"],
            false
        );
    }
}
