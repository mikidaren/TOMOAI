//! Explicit visual depth and a single observed detail band applied to the
//! already source-compatible grid concept. Distinct revision, never an
//! as-built type binding: original glazing extent does not fit every region.
use crate::{
    facade_observation::review_facade,
    reference_grid_concept_repair::prepare_grid_concept_repair,
    reference_loggia_family::prepare_glazing_loggia_family,
    reference_session::plan_reference_session,
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
pub const MAX_INPUT: usize = 768 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    grid_concept_request: Value,
    representative_family_request: Value,
    policy: String,
    #[serde(default)]
    explicit_reveal_depth_mm: Option<i64>,
}
pub fn prepare_reference_depth_concept(
    bytes: &[u8],
    root: &Path,
    target: &Path,
    public_photo: &Path,
) -> Result<Value> {
    let v =
        strict_json_bounded(bytes, MAX_INPUT).map_err(|_| bad("strict depth concept request"))?;
    if !v.is_object() {
        return Err(bad("named depth concept request required"));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid depth concept request"))?;
    if r.schema != "tomoai.reference-depth-concept/1"
        || r.policy != "explicit_depth_and_one_observed_band_concept_only"
        || r.grid_concept_request["concept_request"]["artifact_ledger"]
            != r.representative_family_request["artifact_ledger"]
        || r.grid_concept_request["grid_request"]["glazing_source_id"]
            != r.representative_family_request["glazing_source_id"]
    {
        return Err(bad(
            "same artifact/source scopes and explicit isolated visual concept required",
        ));
    }
    let grid = prepare_grid_concept_repair(
        r.grid_concept_request.to_string().as_bytes(),
        root,
        target,
        public_photo,
    )?;
    let family = prepare_glazing_loggia_family(
        r.representative_family_request.to_string().as_bytes(),
        root,
    )?;
    if family["state"] != "representative_concept_family_prepared" {
        return Err(bad(
            "source-paired representative concept with explicit assumptions required",
        ));
    }
    let a = &family["explicit_concept_assumptions"];
    let mm = |k: &str| {
        a[k].as_i64()
            .ok_or_else(|| bad("missing explicit depth concept dimensions"))
    };
    let l = mm("balcony_depth_mm")?;
    let t = mm("pane_thickness_mm")?;
    let p = mm("front_parapet_depth_mm")?;
    let ph = mm("front_parapet_height_mm")?;
    let web = a["detailed_grid"]["parapet_web_mm"]
        .as_i64()
        .ok_or_else(|| bad("explicit parapet web assumption required"))?;
    // Optional explicit visual-design candidate, distinct from source
    // evidence. Prior default remains the representative concept envelope.
    let wall = r.explicit_reveal_depth_mm.unwrap_or(l - p);
    if wall <= p || l <= wall || t <= 0 || wall < 300 || wall > l - p {
        return Err(bad("depth concept parameters incompatible"));
    }
    let mut session: Value = serde_json::from_str(
        grid["effective_session_json"]
            .as_str()
            .ok_or_else(|| bad("grid session missing"))?,
    )
    .map_err(|_| bad("grid session decode"))?;
    let depth = session["evidence"]["frame"]["depth_mm"]
        .as_i64()
        .ok_or_else(|| bad("frame depth"))?;
    let old_y = session["evidence"]["frame"]["origin_mm"][1]
        .as_i64()
        .ok_or_else(|| bad("frame datum"))?;
    let facades = session["evidence"]["facades"]
        .as_array_mut()
        .ok_or_else(|| bad("facade rows"))?;
    let i_front = facades
        .iter()
        .position(|f| f["facade"]["orientation"] == "negative_y")
        .ok_or_else(|| bad("front facade missing"))?;
    let i_end = facades
        .iter()
        .position(|f| f["facade"]["orientation"] == "positive_x")
        .ok_or_else(|| bad("end facade missing"))?;
    let old = review_facade(facades[i_front].to_string().as_bytes())?;
    let end_old = review_facade(facades[i_end].to_string().as_bytes())?;
    let old_wall = facades[i_front]["facade"]["wall_depth_mm"].clone();
    facades[i_front]["facade"]["wall_depth_mm"] = json!(wall);
    facades[i_front]["facade"]["glass_inset_mm"] = json!(l);
    facades[i_front]["facade"]["glass_thickness_mm"] = json!(t);
    facades[i_front]["facade"]["visual_detail_concept"] = json!({"policy":"tallest_observed_band_concept_only","parapet_height_mm":ph,"parapet_depth_mm":p,"web_mm":web});
    let front_return = l + t;
    if front_return >= depth {
        return Err(bad("deep concept exceeds envelope depth"));
    }
    facades[i_end]["facade"]["origin_mm"][1] = json!(old_y + front_return);
    facades[i_end]["facade"]["width_mm"] = json!(depth - front_return);
    let revised = review_facade(facades[i_front].to_string().as_bytes())?;
    let end_revised = review_facade(facades[i_end].to_string().as_bytes())?;
    if revised["regions"] != old["regions"] || end_old["regions"] != end_revised["regions"] {
        return Err(bad("depth concept changed observed target raster evidence"));
    }
    let plan_input = session.to_string();
    let plan = plan_reference_session(plan_input.as_bytes())?;
    let detail_count = revised["concept_detail_rows"]
        .as_array()
        .ok_or_else(|| bad("selected detail band missing"))?
        .len();
    Ok(
        json!({"schema":"tomoai.reference-depth-concept-review/1","state":"explicit_depth_and_single_band_concept_prepared",
        "reported_glazing_family_is_not_bound_to_actual_target_bays":true,"grid_concept_pitch_mm":grid["nominal_concept_pitch_mm"],
        "representative_family_source_pair":family["reported_glazing_extent_mm"],"all_depth_and_parapet_dimensions_are_explicit_concept_assumptions":true,
        "old_wall_reveal_depth_mm":old_wall,"new_concept_wall_reveal_depth_mm":wall,"explicit_reveal_override_mm":r.explicit_reveal_depth_mm,"new_concept_glazing_inset_mm":l,
        "front_glazing_thickness_mm":t,"new_end_return_mm":front_return,"selected_tall_band_regions":detail_count,
        "two_concept_parapet_slots_each":true,"target_region_pixel_evidence_unchanged":true,"component_count":plan["component_count"],
        "protected_void_count":plan["protected_voids"].as_array().map_or(0,|a|a.len()),"effective_session_json":plan_input,
        "actual_geometry_generated":false,"actual_visual_match_verified":false,"history_epoch_and_actual_floor_Z_unverified":true,"execution_authorized":false,"actual_network_calls":0,"actual_model_calls":0}),
    )
}
