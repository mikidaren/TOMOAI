//! A fresh isolated rebake, not association, UUID continuity or Undo.
use super::*;
use crate::request::strict_json_bounded_depth;

const ARCHIVE: &str = "tomoai.cad-wall-isolated-thickness-archive/1";
const RECEIPT: &str = "tomoai.cad-wall-isolated-thickness-successor/1";
const VERIFIED: &str = "cold_exact_three_piece_verified";

fn stale(s: &'static str) -> Fault {
    Fault::new(ErrorCode::Stale, s)
}

fn bound_value(v: &Value) -> Result<i64> {
    v.as_i64()
        .filter(|&w| (20..=1000).contains(&w) && w % 2 == 0)
        .ok_or_else(|| fail("even integer thickness in 20..=1000 mm required"))
}

fn recipe_at(candidate: &Value, applied: i64) -> Result<Value> {
    bound_value(&json!(applied))?;
    let plan = &candidate["blueprint_plan"];
    let controls = plan["controls"]
        .as_array()
        .filter(|v| v.len() == 1)
        .ok_or_else(|| fail("expected exactly one source-bound thickness control"))?;
    let control = &controls[0];
    let original = bound_value(&candidate["source_original_thickness_mm"])?;
    if control["key"] != "cad-thickness"
        || control["value_mm"] != original
        || !control["min_mm"]
            .as_i64()
            .zip(control["max_mm"].as_i64())
            .is_some_and(|(lo, hi)| (lo..=hi).contains(&applied))
    {
        return Err(fail(
            "selected thickness lies outside the original bound slider",
        ));
    }
    if applied == original {
        return Ok(plan.clone());
    }
    let walls = plan["wall_bindings"]
        .as_array()
        .filter(|v| v.len() == 3)
        .ok_or_else(|| fail("source-bounded portal no longer has three recipe rows"))?;
    let rows = walls.iter().map(|w| json!({
        "key":w["wall_key"],"start_mm":w["centerline_start_mm"],"end_mm":w["centerline_end_mm"],
        "base_mm":w["base_mm"],"height_mm":w["height_mm"],"levels_mm":w["levels_mm"],
        "thickness_key":"cad-thickness"
    })).collect::<Vec<_>>();
    let input = json!({"schema":"tomoai.parametric-wall-blueprint/1","name":plan["graph"]["name"],
        "thickness_controls":controls,"walls":rows,"overrides_mm":{"cad-thickness":applied}});
    let next = crate::parametric_wall_blueprint::prepare(&canonical(&input)?)?;
    // Compare the complete recompiled plan, not just selected numeric fields.
    let mut expected = plan.clone();
    expected["controls"][0]["value_mm"] = json!(applied);
    for w in expected["wall_bindings"]
        .as_array_mut()
        .ok_or_else(|| fail("missing wall bindings"))?
    {
        w["thickness_mm"] = json!(applied);
        w["symmetric_offset_each_side_mm"] = json!(applied as f64 / 2.);
    }
    fn slider(g: &mut Value, w: i64) -> Result<()> {
        let nodes = g["nodes"]
            .as_array_mut()
            .ok_or_else(|| fail("missing portal graph nodes"))?;
        let mut matches = nodes
            .iter_mut()
            .filter(|n| n["id"] == "thickness-cad-thickness");
        let n = matches
            .next()
            .ok_or_else(|| fail("missing source-bound slider node"))?;
        if n["kind"] != "input.float_slider" || matches.next().is_some() {
            return Err(fail("unexpected source-bound slider node"));
        }
        n["params"]["value"]["value"] = json!(w as f64);
        Ok(())
    }
    slider(&mut expected["graph"], applied)?;
    slider(&mut expected["native_bake_plan"]["graph"], applied)?;
    if next != expected {
        return Err(fail(
            "rebake changed more than the single thickness control",
        ));
    }
    Ok(next)
}

fn pair_ticks(v: &Value) -> Result<[i128; 2]> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| fail("missing actual shared slab ticks"))?;
    let p = |i: usize| {
        a[i].as_str()
            .and_then(|s| s.parse::<i128>().ok())
            .ok_or_else(|| fail("invalid actual shared slab ticks"))
    };
    Ok([p(0)?, p(1)?])
}

fn verify_applied(cp: &[u8], source: &Value, applied: i64) -> Result<Value> {
    crate::analytic_native_runner::verify_portal_geometry_with_applied_thickness(
        cp, source, applied,
    )
}

/// The predecessor SHA must come from the local host/caller that retained it,
/// not the predecessor's own receipt. Requires the exact original P20 input
/// bytes (not a candidate) and never mutates a previously written archive.
pub fn execute_thickness_successor(
    native: &Path,
    native_pin: &str,
    source: &Path,
    source_pin: &str,
    previous: &Path,
    previous_pin: &str,
    destination: &Path,
    to_mm: i64,
    confirmed: bool,
    original_request: &[u8],
) -> Result<Value> {
    if !confirmed {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit isolated wall rebake confirmation required",
        ));
    }
    let applied = bound_value(&json!(to_mm))?;
    if ![native, source, previous, destination]
        .iter()
        .all(|p| p.is_absolute())
        || previous_pin.len() != 64
        || !previous_pin
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(fail(
            "absolute local paths and independent predecessor SHA-256 required",
        ));
    }
    let name = destination
        .file_name()
        .ok_or_else(|| fail("a new successor output file required"))?;
    let parent = destination
        .parent()
        .ok_or_else(|| fail("missing successor directory"))?
        .canonicalize()
        .map_err(|_| fail("successor directory unavailable"))?;
    if !parent.is_dir() {
        return Err(fail("successor parent is not a directory"));
    }
    let dest = parent.join(name);
    match fs::symlink_metadata(&dest) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        _ => {
            return Err(fail(
                "isolated wall successor output must not already exist",
            ))
        }
    }
    let previous_raw = read_text(previous, MAX_ENVELOPE)?;
    if sha(previous_raw.as_bytes()) != previous_pin {
        return Err(stale("predecessor archive SHA-256 mismatch"));
    }
    let prev = strict_json_bounded_depth(previous_raw.as_bytes(), MAX_ENVELOPE, 32)
        .map_err(|_| fail("invalid isolated CAD wall predecessor JSON"))?;
    let r = &prev["receipt"];
    let is_initial = prev["schema"] == "tomoai.cad-wall-isolated-archive/1"
        && r["schema"] == "tomoai.cad-wall-isolated-execution/1";
    let is_successor = prev["schema"] == ARCHIVE && r["schema"] == RECEIPT;
    if !(is_initial || is_successor)
        || r["state"] != VERIFIED
        || r["project_write_authorized"] != false
        || r["existing_project_written"] != false
        || r["fused_body"] != false
        || r["associative_update_verified"] != false
        || prev.as_object().is_none_or(|v| v.len() != 4)
    {
        return Err(stale(
            "predecessor is not a supported isolated CAD wall archive",
        ));
    }
    let request_sha = sha(original_request);
    if r["host_request_bytes_sha256"] != request_sha {
        return Err(stale("original wall request bytes differ from predecessor"));
    }
    let stage = Stage::new(&parent)?;
    let candidate = cad_wall_draft::prepare_pinned(
        native,
        native_pin,
        source,
        source_pin,
        &stage.0.join("source-review"),
        true,
        original_request,
    )?;
    let seed = bound_value(&candidate["source_original_thickness_mm"])?;
    let source_plan_sha = sha(&canonical(&candidate["blueprint_plan"])?);
    let source_candidate_sha = sha(&canonical(&candidate)?);
    if r["source_binding"] != candidate["binding"]
        || r["source_wall_band_witness"] != candidate["wall_band_witness"]
        || r["source_original_thickness_mm"] != seed
        || r["candidate_envelope_sha256"] != source_candidate_sha
        || candidate["binding"]["candidate_plan_sha256"] != source_plan_sha
        || (is_successor && r["original_recipe_sha256"] != source_plan_sha)
    {
        return Err(stale("source evidence or original portal recipe changed"));
    }
    let from = if is_initial {
        seed
    } else {
        bound_value(&r["applied_thickness_mm"])?
    };
    if from == applied {
        return Err(fail("requested wall thickness is unchanged"));
    }
    let old_plan = recipe_at(&candidate, from)?;
    let old_cp = prev["native_checkpoint_json"]
        .as_str()
        .filter(|s| s.len() <= MAX_CHECKPOINT)
        .ok_or_else(|| stale("predecessor native checkpoint missing or oversized"))?;
    let old_graph = prev["editable_blueprint_json"]
        .as_str()
        .filter(|s| s.len() <= MAX_BLUEPRINT)
        .ok_or_else(|| stale("predecessor editable Blueprint missing or oversized"))?;
    let old_cp_sha = sha(old_cp.as_bytes());
    if r["recipe_sha256"] != sha(&canonical(&old_plan)?)
        || r["native_checkpoint_sha256"] != old_cp_sha
        || r["editable_blueprint_sha256"] != sha(old_graph.as_bytes())
        || old_graph.as_bytes() != canonical(&old_plan["graph"])?.as_slice()
    {
        return Err(stale(
            "predecessor cold archive or Blueprint binding differs",
        ));
    }
    let prior_proof = if is_initial {
        verify_portal(old_cp.as_bytes(), &candidate)?
    } else {
        verify_applied(old_cp.as_bytes(), &candidate, from)?
    };
    if prior_proof != r["native_proof"] || prior_proof["checkpoint_sha256"] != old_cp_sha {
        return Err(stale(
            "predecessor cold geometry proof differs from its receipt",
        ));
    }

    let plan = recipe_at(&candidate, applied)?;
    let plan_sha = sha(&canonical(&plan)?);
    let native_dir = stage.0.join("rebake");
    let binding = json!({"kind":"host_local_cad_wall_thickness_rebake",
        "previous_archive_sha256":previous_pin,"source_binding":candidate["binding"],"recipe_sha256":plan_sha});
    let run =
        crate::reference_runner::run_agent_draft(&plan, &binding, native, native_pin, &native_dir)?;
    let cp = read_text(&native_dir.join("master.checkpoint.json"), MAX_CHECKPOINT)?;
    let graph = read_text(&native_dir.join("editable.blueprint.json"), MAX_BLUEPRINT)?;
    let cp_sha = sha(cp.as_bytes());
    if run["schema"] != "tomoai.agent-isolated-draft/1"
        || run["state"] != "native_wall_blueprint_verified"
        || run["binding"] != binding
        || run["checkpoint_sha256"] != cp_sha
        || run["verified_wall_count"] != 3
        || run["actual_geometry_generated"] != true
        || run["project_write_authorized"] != false
        || graph.as_bytes() != canonical(&plan["graph"])?.as_slice()
    {
        return Err(fail("new private rebake does not bind the same-run recipe"));
    }
    let proof = verify_applied(cp.as_bytes(), &candidate, applied)?;
    let keys = |proof: &Value| -> Result<Vec<String>> {
        proof["native_body_sha256"]
            .as_object()
            .map(|a| a.keys().cloned().collect())
            .ok_or_else(|| fail("missing certified recipe body keys"))
    };
    if proof["state"] != VERIFIED
        || proof["checkpoint_sha256"] != cp_sha
        || proof["nominal_thickness_mm"] != applied
        || proof["open_through_aperture"] != true
        || proof["positive_volume_overlap"] != false
        || keys(&proof)? != keys(&prior_proof)?
        || [
            "ticks_per_metre",
            "station_axis",
            "raw_registered_station_ticks",
            "raw_jamb_ticks",
            "raw_base_head_top_ticks",
        ]
        .iter()
        .any(|k| proof[*k] != prior_proof[*k])
        || proof["ticks_per_metre"] != "4611686018427387904"
    {
        return Err(fail(
            "cold rebake moved a station, aperture, level or registered body key",
        ));
    }
    let mid2 = |p: &Value| -> Result<i128> {
        let [a, b] = pair_ticks(&p["raw_thickness_ticks"])?;
        a.checked_add(b)
            .ok_or_else(|| fail("raw midpoint tick overflow"))
    };
    let midpoint_delta = mid2(&proof)?
        .checked_sub(mid2(&prior_proof)?)
        .ok_or_else(|| fail("raw midpoint delta overflow"))?;
    let receipt = json!({
        "schema":RECEIPT,"state":VERIFIED,"mode":"fresh_isolated_rebake_not_live_edit",
        "source_binding":candidate["binding"],"source_wall_band_witness":candidate["wall_band_witness"],
        "source_original_thickness_mm":seed,"previous_applied_thickness_mm":from,"applied_thickness_mm":applied,
        "nominal_thickness_deviation_from_source_mm":applied-seed,
        "nominal_xy_baseline_unchanged":true,"raw_midpoint_unchanged":midpoint_delta==0,
        "signed_raw_midpoint_delta":{"numerator":midpoint_delta.to_string(),"denominator_per_metre":"9223372036854775808"},
        "previous_archive_sha256":previous_pin,"previous_native_checkpoint_sha256":old_cp_sha,
        "host_request_bytes_sha256":request_sha,"candidate_envelope_sha256":source_candidate_sha,
        "original_recipe_sha256":source_plan_sha,"recipe_sha256":plan_sha,
        "editable_blueprint_sha256":sha(graph.as_bytes()),"native_checkpoint_sha256":cp_sha,"native_proof":proof,
        "independent_closed_body_count":3,"fused_body":false,"project_write_authorized":false,
        "existing_project_written":false,"survey_verified":false,"structural_safety_assessed":false,
        "associative_update_verified":false,"same_document_uuid_claimed":false,"undo_history_shared":false
    });
    let fresh = canonical(&json!({"schema":ARCHIVE,"receipt":receipt,
        "editable_blueprint_json":graph,"native_checkpoint_json":cp}))?;
    if fresh.len() > MAX_ENVELOPE {
        return Err(fail("isolated successor archive exceeds byte budget"));
    }
    let tmp = stage.0.join("publish-thickness.json");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options
        .open(&tmp)
        .map_err(|_| fail("cannot create successor publication file"))?;
    f.write_all(&fresh)
        .and_then(|()| f.sync_all())
        .map_err(|_| fail("cannot stage complete successor archive"))?;
    drop(f);
    fs::hard_link(tmp, dest)
        .map_err(|_| fail("no-clobber isolated successor publication failed"))?;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn candidate() -> Value {
        // Ordinary Blueprint compiler, not a fabricated native receipt.
        let raw = json!({"schema":"tomoai.parametric-wall-blueprint/1","name":"portal-controls",
            "thickness_controls":[{"key":"cad-thickness","value_mm":150,"min_mm":100,"max_mm":400}],
            "walls":[
              {"key":"side-first","start_mm":[75,0],"end_mm":[75,1000],"base_mm":0,"height_mm":3000,"thickness_key":"cad-thickness","levels_mm":[0]},
              {"key":"side-second","start_mm":[75,1900],"end_mm":[75,3500],"base_mm":0,"height_mm":3000,"thickness_key":"cad-thickness","levels_mm":[0]},
              {"key":"above-opening","start_mm":[75,1000],"end_mm":[75,1900],"base_mm":2125,"height_mm":875,"thickness_key":"cad-thickness","levels_mm":[0]}]});
        let plan = crate::parametric_wall_blueprint::prepare(&canonical(&raw).unwrap()).unwrap();
        json!({"source_original_thickness_mm":150,"blueprint_plan":plan})
    }
    #[test]
    fn real_blueprint_recompile_changes_only_slider_and_all_bound_widths() {
        let original = candidate();
        let a = &original["blueprint_plan"];
        for width in [240, 200, 150] {
            let b = recipe_at(&original, width).unwrap();
            assert_eq!(b["controls"][0]["value_mm"], width);
            assert_eq!(
                a["native_bake_plan"]["outputs"],
                b["native_bake_plan"]["outputs"]
            );
            assert_eq!(a["graph"]["wires"], b["graph"]["wires"]);
            for (old, new) in a["wall_bindings"]
                .as_array()
                .unwrap()
                .iter()
                .zip(b["wall_bindings"].as_array().unwrap())
            {
                for k in [
                    "wall_key",
                    "body_ids",
                    "centerline_start_mm",
                    "centerline_end_mm",
                    "base_mm",
                    "height_mm",
                ] {
                    assert_eq!(old[k], new[k]);
                }
                assert_eq!(new["thickness_mm"], width);
            }
            assert_eq!(&b == a, width == 150);
        }
        for width in [99, 101, 239, 401, 1002] {
            assert!(recipe_at(&original, width).is_err());
        }
    }
    #[test]
    fn resize_without_confirmation_refuses_before_filesystem_use() {
        let path = Path::new("not-an-authorized-path");
        let r = execute_thickness_successor(path, "", path, "", path, "", path, 240, false, b"{}")
            .unwrap_err();
        assert_eq!(r.code, ErrorCode::WriteNotAuthorized);
    }
}
