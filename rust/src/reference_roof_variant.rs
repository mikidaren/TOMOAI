//! A separate photo-target roof concept from an existing sampled-roof draft.
//! Original IGN input/version and original archival model are never modified.
use crate::{
    reference_session::{plan_reference_session, MAX_REFERENCE_SESSION_BYTES},
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub const MAX_ROOF_VARIANT_BYTES: usize = 12 * 1024 * 1024;
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    base_session_json: String,
    base_session_sha256: String,
    roof_image: Value,
    assumed_depth_mm: i64,
    assumed_setback_mm: i64,
    variant_policy: String,
    #[serde(default)]
    projective_fit: bool,
}
pub fn prepare_roof_variant(bytes: &[u8]) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_ROOF_VARIANT_BYTES)
        .map_err(|_| bad("strict roof variant request"))?;
    if !v.is_object() {
        return Err(bad("named roof variant request"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid roof variant"))?;
    if r.schema != "tomoai.reference-roof-visual-variant/1"
        || sha(r.base_session_json.as_bytes()) != r.base_session_sha256
        || r.variant_policy != "separate_reference_photo_concept_keep_sampled_source"
    {
        return Err(bad("frozen source and separate variant policy required"));
    }
    let original = plan_reference_session(r.base_session_json.as_bytes())?;
    if original["state"] != "partial_isolated_plan"
        || original["stage_reports"]["roof"]["state"] != "translated_concept_candidates"
    {
        return Err(bad("valid sampled roof baseline required"));
    }
    let mut session =
        strict_json_bounded(r.base_session_json.as_bytes(), MAX_REFERENCE_SESSION_BYTES)
            .map_err(|_| bad("invalid baseline session"))?;
    let e = session["evidence"]
        .as_object_mut()
        .ok_or_else(|| bad("reference evidence absent"))?;
    if e.contains_key("roof_visual") {
        return Err(bad("already a visual roof variant"));
    }
    let grid = e
        .remove("roof_grid")
        .ok_or_else(|| bad("sampled roof grid absent"))?;
    let align = e
        .remove("roof_alignment")
        .ok_or_else(|| bad("sampled roof alignment absent"))?;
    let grid_sha = sha(grid.to_string().as_bytes());
    let align_sha = sha(align.to_string().as_bytes());
    e.insert("roof_visual".into(),json!({"image":r.roof_image,"depth_mm":r.assumed_depth_mm,"setback_mm":r.assumed_setback_mm,"side_mapping":"screen_left_negative_y_screen_right_positive_x","height_basis":if r.projective_fit{"projective_box_silhouette_fit_explicit_concept"}else{"projective_facade_height_proxy_above_parapet_explicit_concept"}}));
    let effective = session.to_string();
    let new = plan_reference_session(effective.as_bytes())?;
    if new["state"] != "partial_isolated_plan"
        || new["stage_reports"]["roof"]["state"] != "visual_reference_only_concept_candidates"
    {
        return Err(bad("visual roof plan not admitted"));
    }
    let old_non_roof = original["components"]
        .as_array()
        .ok_or_else(|| bad("baseline components"))?
        .iter()
        .filter(|v| !v["id"].as_str().is_some_and(|id| id.starts_with("roof-")))
        .collect::<Vec<_>>();
    let new_non_roof = new["components"]
        .as_array()
        .ok_or_else(|| bad("variant components"))?
        .iter()
        .filter(|v| {
            !v["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("visual-roof-"))
        })
        .collect::<Vec<_>>();
    if old_non_roof != new_non_roof || original["protected_voids"] != new["protected_voids"] {
        return Err(bad(
            "visual variant changed non-roof components or protected voids",
        ));
    }
    Ok(
        json!({"schema":"tomoai.reference-roof-visual-variant-report/1","state":"separate_visual_roof_concept","base_session_sha256":r.base_session_sha256,"effective_session_sha256":sha(effective.as_bytes()),"effective_session_json":effective,"sampled_grid_sha256_retained_in_baseline":grid_sha,"sampled_alignment_sha256_retained_in_baseline":align_sha,"sampled_source_not_deleted_or_modified":true,"unchanged_non_roof_components":old_non_roof.len(),"base_component_count":original["component_count"],"component_count":new["component_count"],"candidate_recesses":new["protected_voids"].as_array().unwrap().len(),"visual_roof":new["stage_reports"]["roof"],"actual_geometry_generated":false,"execution_authorized":false,"local_only_contains_private_evidence":true,"date_depth_height_not_verified":true}),
    )
}
