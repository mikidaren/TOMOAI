//! Local preparation of a source-bound rectangular wall-opening assembly.
//! This layer never bakes geometry or authorizes edits to an existing project.
use crate::{
    cad_wall_band::{WallBandPick, WallBandWitness},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const MAX_INPUT: usize = 4096;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    UserConfirmedDesign,
    ExplicitConceptAssumption,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dimension {
    mm: i64,
    basis: Basis,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dimensions {
    base: Dimension,
    wall_height: Dimension,
    opening_head_above_base: Dimension,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    pick: WallBandPick,
    dimensions: Dimensions,
    thickness_range_mm: [i64; 2],
}

fn bad(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}

fn sha(v: &Value) -> Result<String> {
    let b = serde_json::to_vec(v).map_err(|_| bad("cannot encode bound wall evidence"))?;
    Ok(Sha256::digest(&b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect())
}

/// Caller controls both paths, both pins, and the local review approval.
/// A JSON witness is never accepted as an authority by this entry point.
pub fn prepare_pinned(
    native_cli: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    fresh_scratch: &Path,
    locally_approved: bool,
    raw: &[u8],
) -> Result<Value> {
    let v = crate::request::strict_json_bounded(raw, MAX_INPUT)
        .map_err(|_| bad("strict named CAD wall draft request required"))?;
    if !v.is_object()
        || !v["pick"].is_object()
        || !v["dimensions"].is_object()
        || !["base", "wall_height", "opening_head_above_base"]
            .iter()
            .all(|f| v["dimensions"][*f].is_object())
    {
        return Err(bad(
            "wall pick and all vertical dimensions require named records",
        ));
    }
    let r: Request = serde_json::from_value(v).map_err(|_| bad("invalid CAD wall draft fields"))?;
    preflight(&r)?;
    let w = crate::agent_cad_binding::prepare_bound_dxf_wall_band(
        native_cli,
        native_pin,
        source,
        source_pin,
        fresh_scratch,
        locally_approved,
        &r.pick,
    )?;
    compile(&w, &r, native_pin)
}

fn preflight(r: &Request) -> Result<()> {
    let Dimensions {
        base,
        wall_height,
        opening_head_above_base: head,
    } = r.dimensions;
    let [min, max] = r.thickness_range_mm;
    if r.schema != "tomoai.cad-wall-draft/1"
        || base.mm.unsigned_abs() > 1_000_000
        || !(200..=20_000).contains(&wall_height.mm)
        || head.mm < 100
        || head.mm > wall_height.mm - 100
        || (base.mm + wall_height.mm).unsigned_abs() > 1_000_000
        || !(20..=1000).contains(&min)
        || !(20..=1000).contains(&max)
        || min >= max
    {
        return Err(bad(
            "bounded explicit base, wall height, opening head and slider range required",
        ));
    }
    Ok(())
}

fn compile(w: &WallBandWitness, r: &Request, native_pin: &str) -> Result<Value> {
    preflight(r)?;
    if w.bundle_sha256 != r.pick.bundle_sha256 {
        return Err(Fault::new(
            ErrorCode::Stale,
            "wall review does not bind this pick",
        ));
    }
    let thickness = w.thickness_mm;
    let [min, max] = r.thickness_range_mm;
    if thickness % 2 != 0 || !(min..=max).contains(&thickness) {
        return Err(bad(
            "source thickness must fit the even-mm slider seed; never round it",
        ));
    }
    let [a, b] = w.centerline_segments_mm;
    let base = r.dimensions.base.mm;
    let height = r.dimensions.wall_height.mm;
    let head = r.dimensions.opening_head_above_base.mm;
    let wall = |key, start, end, z, h| {
        json!({"key":key,"start_mm":start,"end_mm":end,
        "base_mm":z,"height_mm":h,"thickness_key":"cad-thickness","levels_mm":[0]})
    };
    let compiled_input = json!({
        "schema":"tomoai.parametric-wall-blueprint/1","name":"cad-wall-portal",
        "thickness_controls":[{"key":"cad-thickness","value_mm":thickness,"min_mm":min,"max_mm":max}],
        "walls":[wall("side-first",a[0],a[1],base,height),
                 wall("side-second",b[0],b[1],base,height),
                 wall("above-opening",a[1],b[0],base+head,height-head)]
    });
    let plan = crate::parametric_wall_blueprint::prepare(
        &serde_json::to_vec(&compiled_input)
            .map_err(|_| bad("could not encode source-bound Blueprint recipe"))?,
    )?;
    let witness =
        serde_json::to_value(w).map_err(|_| bad("could not encode wall review evidence"))?;
    Ok(json!({
        "schema":"tomoai.cad-wall-draft-plan/1",
        "state":"prepared_unexecuted_three_piece_blueprint",
        "binding":{
            "source_sha256":w.source_sha256, "bundle_sha256":w.bundle_sha256,
            "native_cli_sha256":native_pin,"wall_witness_sha256":sha(&witness)?,
            "candidate_plan_sha256":sha(&plan)?,
            "fragment_pick":{"bands":r.pick.bands,"jambs":r.pick.jambs,"door_arc":r.pick.door_arc},
            "vertical_inputs":r.dimensions,
            "vertical_datum":"explicit_design_base_not_source_chart_elevation",
            "dimension_basis_is_caller_declared":true,
            "host_user_confirmation_verified":false,
        },
        "wall_band_witness":witness,
        "source_original_thickness_mm":thickness,
        "thickness_edit_control_key":"cad-thickness",
        "fixed_centerline_segments_mm":w.centerline_segments_mm,
        "opening_design":{"width_from_drawing_mm":w.gap_width_mm,
            "head_above_base_mm":head,"base_mm":base,"jamb_stations_mm":w.jamb_stations_mm,
            "swing_geometry_is_2d_source_evidence_only":true},
        "expected_independent_closed_body_count":3,
        "blueprint_plan":plan,
        "fused_body":false,"survey_verified":false,"structural_safety_assessed":false,
        "native_geometry_generated":false,"associative_update_verified":false,
        "project_write_authorized":false,"execution_authorized":false
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_bound_review_lifts_only_explicit_vertical_design() {
        let source = include_bytes!("../../tests/fixtures/cad-wall-band/wall-band.dxf");
        let inspection = include_bytes!("../../tests/fixtures/cad-wall-band/inspection.json");
        let bundle = include_bytes!("../../tests/fixtures/cad-wall-band/bundle.json");
        let pin = "fca022108aaf64d85c899f7111a084ec1e46c078b3adcb0b03775cad3094ba81";
        let review =
            crate::cad_reviewed_evidence::bind_attributed_review(source, pin, inspection, bundle)
                .unwrap();
        let req = json!({
            "schema":"tomoai.cad-wall-draft/1",
            "pick":{"bundle_sha256":"4436fe758b05a03d928f9a7eb05fa6d278601a403ff49090dafbfb9d2b744684",
                "bands":[[[1,0],[2,0]],[[3,0],[4,0]]],"jambs":[[5,0],[6,0]],"door_arc":[8,0]},
            "dimensions":{"base":{"mm":0,"basis":"explicit_concept_assumption"},
                "wall_height":{"mm":3000,"basis":"user_confirmed_design"},
                "opening_head_above_base":{"mm":2125,"basis":"explicit_concept_assumption"}},
            "thickness_range_mm":[100,400]
        });
        let r: Request = serde_json::from_value(req.clone()).unwrap();
        let w = crate::cad_wall_band::derive(&review, &r.pick).unwrap();
        let a = compile(&w, &r, &"1".repeat(64)).unwrap();
        assert_eq!(a, compile(&w, &r, &"1".repeat(64)).unwrap());
        assert_eq!(a["state"], "prepared_unexecuted_three_piece_blueprint");
        assert_eq!(a["binding"]["source_sha256"], pin);
        assert_eq!(
            a["binding"]["vertical_datum"],
            "explicit_design_base_not_source_chart_elevation"
        );
        assert_eq!(a["binding"]["dimension_basis_is_caller_declared"], true);
        assert_eq!(a["binding"]["host_user_confirmation_verified"], false);
        assert_eq!(
            a["binding"]["candidate_plan_sha256"],
            sha(&a["blueprint_plan"]).unwrap()
        );
        assert_eq!(
            a["binding"]["wall_witness_sha256"],
            sha(&a["wall_band_witness"]).unwrap()
        );
        assert!(a["wall_band_witness"]["wall_height_mm"].is_null());
        assert!(a["wall_band_witness"]["opening_head_mm"].is_null());
        assert_eq!(a["source_original_thickness_mm"], 150);
        assert_eq!(a["opening_design"]["width_from_drawing_mm"], 900);
        assert_eq!(a["fused_body"], false);
        assert_eq!(a["native_geometry_generated"], false);
        assert_eq!(a["project_write_authorized"], false);
        assert_eq!(a["survey_verified"], false);
        let p = &a["blueprint_plan"];
        assert_eq!(p["controls"][0]["value_mm"], 150);
        let walls = p["wall_bindings"].as_array().unwrap();
        assert_eq!(walls.len(), 3);
        assert!(walls
            .iter()
            .all(|n| n["slider_node"] == "thickness-cad-thickness"));
        let header = walls
            .iter()
            .find(|n| n["wall_key"] == "above-opening")
            .unwrap();
        assert_eq!(header["centerline_start_mm"], json!([75, 1000]));
        assert_eq!(header["centerline_end_mm"], json!([75, 1900]));
        assert_eq!(header["base_mm"], 2125);
        assert_eq!(header["height_mm"], 875);
        let mut forged = req.clone();
        forged["pick"]["bundle_sha256"] = json!("0".repeat(64));
        assert_eq!(
            compile(
                &w,
                &serde_json::from_value(forged).unwrap(),
                &"1".repeat(64)
            )
            .unwrap_err()
            .code,
            ErrorCode::Stale
        );
        let mut too_high = req.clone();
        too_high["dimensions"]["opening_head_above_base"]["mm"] = json!(2925);
        assert!(preflight(&serde_json::from_value(too_high).unwrap()).is_err());
        let mut missing = req;
        missing["dimensions"]["wall_height"]
            .as_object_mut()
            .unwrap()
            .remove("basis");
        assert!(serde_json::from_value::<Request>(missing).is_err());
    }
}
