//! Concept-only source-compatible horizontal remapping of a previously
//! observed visible facade band. Re-derive both inputs; retain frame/end/roof
//! and every target pixel hypothesis. Do not assert actual bay identities.
use crate::{
    acquired_reference_concept::prepare_acquired_concept,
    facade_observation::review_facade,
    reference_session::plan_reference_session,
    reference_structural_grid::review_structural_grid,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
pub const MAX_INPUT: usize = 512 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    concept_request: Value,
    grid_request: Value,
    policy: String,
}
pub fn prepare_grid_concept_repair(
    bytes: &[u8],
    root: &Path,
    target: &Path,
    public_photo_dir: &Path,
) -> Result<Value> {
    let v = strict_json_bounded(bytes, MAX_INPUT)
        .map_err(|_| bad("strict grid concept repair request"))?;
    if !v.is_object() {
        return Err(bad("named grid repair request"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid grid repair request"))?;
    if r.schema != "tomoai.reference-grid-concept-repair/1"
        || r.policy != "source_compatible_visible_grid_concept_only"
        || r.concept_request["artifact_ledger"] != r.grid_request["artifact_ledger"]
        || r.concept_request["envelope_source_id"] != r.grid_request["envelope_source_id"]
        || r.concept_request["station_source_id"] != r.grid_request["station_source_id"]
    {
        return Err(bad(
            "same artifact ledger and selected envelope/station sources required",
        ));
    }
    let original =
        prepare_acquired_concept(r.concept_request.to_string().as_bytes(), root, target)?;
    let grid = review_structural_grid(
        r.grid_request.to_string().as_bytes(),
        public_photo_dir,
        root,
    )?;
    let rec = &grid["conditional_reconciliation"];
    if rec["state"] != "unique_compatible_concept_candidate" {
        return Err(bad(
            "source grid not uniquely compatible; no automatic concept remap",
        ));
    }
    let p = rec["compatible_station_subdivisions"][0]["nominal_pitch_mm"]
        .as_f64()
        .filter(|v| v.fract() == 0. && *v > 0. && *v < 100_000.)
        .ok_or_else(|| bad("integer nominal pitch required"))? as i64;
    let mut session: Value = serde_json::from_str(
        original["effective_session_json"]
            .as_str()
            .ok_or_else(|| bad("original session missing"))?,
    )
    .map_err(|_| bad("session decode"))?;
    let faces = session["evidence"]["facades"]
        .as_array_mut()
        .ok_or_else(|| bad("missing source facades"))?;
    let f = faces
        .iter_mut()
        .find(|f| f["facade"]["orientation"] == "negative_y")
        .ok_or_else(|| bad("long front facade absent"))?;
    if f["periodic_grid"] != true || f["include_repeated_hypotheses"] != false {
        return Err(bad(
            "observed periodic target band without inferred repetitions required",
        ));
    }
    let old = review_facade(f.to_string().as_bytes())?;
    let [start, end]: [usize; 2] =
        serde_json::from_value(old["periodic_grid_summary"]["active_span_px"].clone())
            .map_err(|_| bad("target active span"))?;
    let q = old["periodic_grid_summary"]["inferred_pitch_px"]
        .as_i64()
        .filter(|x| *x > 0)
        .ok_or_else(|| bad("target observed pitch"))?;
    let extent = f["facade"]["width_mm"]
        .as_i64()
        .ok_or_else(|| bad("target width"))?;
    let rw = f["calibration"]["rectified_width"]
        .as_i64()
        .ok_or_else(|| bad("target rect width"))?;
    if start != 0 || end >= rw as usize || end == 0 {
        return Err(bad(
            "only left-anchored active band with explicit trailing blind extent supported",
        ));
    }
    let active = (end as i64 * p + q / 2) / q;
    let old_pitch = q as f64 / rw as f64 * extent as f64;
    let observed_fraction = grid["window_band_to_full_span_fraction"]
        .as_f64()
        .ok_or_else(|| bad("source visible span fraction"))?;
    if active <= 0
        || active >= extent
        || (active as f64 / extent as f64 - observed_fraction).abs() > 0.05
    {
        return Err(bad(
            "proposed target visible/blind span conflicts with independent source estimate",
        ));
    }
    f["facade"]["horizontal_concept_mapping"] = json!({"basis":"source_compatible_grid_concept_not_survey","active_end_px":end,"mapped_active_end_mm":active});
    let remapped = review_facade(f.to_string().as_bytes())?;
    if remapped["candidate_region_count"] != old["candidate_region_count"]
        || remapped["regions"] != old["regions"]
    {
        return Err(bad("grid repair changed target region pixel evidence"));
    }
    let effective = session.to_string();
    let plan = plan_reference_session(effective.as_bytes())?;
    Ok(
        json!({"schema":"tomoai.reference-grid-concept-repair-review/1","state":"source_compatible_concept_grid_prepared",
        "original_target":original["acquired_input_audit"],"source_grid_evidence":grid,"old_pitch_mm":old_pitch,
        "nominal_concept_pitch_mm":p,"old_active_extent_mm":end as f64/rw as f64*extent as f64,
        "new_active_extent_mm":active,"new_trailing_extent_mm":extent-active,
        "target_observed_region_count_unchanged":remapped["candidate_region_count"],"target_observed_pixels_unchanged":true,
        "frame_end_roof_not_intentionally_modified":true,"component_count":plan["component_count"],"effective_session_json":effective,
        "actual_geometry_generated":false,"visual_repair_measured":false,"source_view_identity_epoch_and_grid_phase_not_survey_verified":true,
        "no_actual_instance_binding":true,"execution_authorized":false,"actual_network_calls":0,"actual_model_calls":0}),
    )
}
