//! Bind a native-authored stair/rail parameter family stage to the ordinary
//! source component-draft receipt. No geometry is reconstructed or exported here.
use crate::{
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pin {
    path: PathBuf,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    recipe: Pin,
    source_binding: Pin,
    source_audit: Pin,
    native_result: Pin,
    native_checkpoint: Pin,
    out: PathBuf,
}
fn read(p: &Pin) -> Result<(Vec<u8>, Value)> {
    if digest_file(&p.path, 512 * 1024 * 1024)? != p.sha256 {
        return Err(bad("source family stage artifact hash differs"));
    }
    let raw = fs::read(&p.path).map_err(|_| bad("source family stage artifact read"))?;
    let v = serde_json::from_slice(&raw).map_err(|_| bad("source family stage artifact JSON"))?;
    Ok((raw, v))
}
fn arr(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| bad("source family stage rows missing"))
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|x| !x.is_empty())
        .ok_or_else(|| bad("source family stage identity missing"))
}
fn find<'a>(rows: &'a Value, key: &str, value: &Value) -> Result<&'a Value> {
    arr(rows)?
        .iter()
        .find(|r| r[key] == *value)
        .ok_or_else(|| bad("actual source/native row missing"))
}
fn save(path: &Path, raw: &[u8]) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(raw))
        .map_err(|_| bad("fresh source family receipt write failed"))
}
fn references(scope: &Value, w: &Value, class: &str) -> Result<Vec<Value>> {
    let source = &scope["source_geometry_candidates"];
    let id = &w["candidate_id"];
    let mut refs = Vec::new();
    let mut append = |v: &Value| {
        for r in v.as_array().into_iter().flatten() {
            refs.push(r.clone());
        }
    };
    if class == "stair" {
        let c = find(
            &source["parallel_return_flight_candidates"],
            "candidate_id",
            id,
        )?;
        for fid in arr(&c["flight_ids"])? {
            let f = find(&source["stair_flight_candidates"], "candidate_id", fid)?;
            append(&f["source_lines"]);
        }
        // Full stair boundaries are a separate actual source witness, not
        // the partially visible plan treads. Replay the very same registered
        // geometry used by the recipe and preserve its authored side/room/
        // shared landing line references. The old visible-subset path remains
        // unchanged for ordinary stair selections.
        if w["actual_registered_plan_corners"]["actual_full_source_extent"] == true {
            let full = &c["actual_full_return_stair_evidence"];
            if !full.is_object()
                || *full != w["actual_full_return_stair_evidence"]
                || *full != w["actual_structural_interval"]["actual_full_return_stair_evidence"]
                || w["nominal_selected_source_platform_bounds_mm"]
                    != full["actual_landing_bounds_mm"]
                || w["actual_source_flight_plan_bounds_mm"]["run_spans_mm"]
                    != full["actual_full_flight_run_spans_mm"]
                || w["actual_source_flight_plan_bounds_mm"]["cross_spans_mm"] != c["cross_spans_mm"]
                || crate::dxf_source_family_register::full_stair_placement(scope, c).as_ref()
                    != Some(&w["actual_registered_plan_corners"])
            {
                return Err(bad("actual full registered stair placement differs"));
            }
            append(&full["actual_full_flight_side_refs"]);
            append(&full["actual_room_boundary_refs"]);
            if !full["actual_shared_landing_boundary_ref"].is_object() {
                return Err(bad("actual full stair shared landing source absent"));
            }
            refs.push(full["actual_shared_landing_boundary_ref"].clone());
            return Ok(refs);
        }
        let placement = arr(&scope["registered_candidate_placements"])?
            .iter()
            .find(|p| p["return_candidate_id"] == *id && **p == w["actual_registered_plan_corners"])
            .ok_or_else(|| bad("selected actual registered stair placement differs"))?;
        let mapped_platform = arr(&placement["registered_nominal_platform_corners_mm"])?;
        let mapping = &scope["actual_nominal_mapping"];
        let m: [[f64; 2]; 2] = serde_json::from_value(mapping["linear_matrix"].clone())
            .map_err(|_| bad("registered platform matrix"))?;
        let t: [f64; 2] = serde_json::from_value(mapping["translation_m"].clone())
            .map_err(|_| bad("registered platform translation"))?;
        let mut platforms = Vec::new();
        for p in arr(&c["platform_outline_candidates"])? {
            if p["actual_far_edge_continuous"] != true {
                continue;
            }
            let b: [f64; 4] = serde_json::from_value(p["nominal_platform_region_xy_mm"].clone())
                .map_err(|_| bad("actual platform bounds"))?;
            let mut world = Vec::new();
            for x in [b[0], b[2]] {
                for y in [b[1], b[3]] {
                    world.push([
                        m[0][0] * x + m[0][1] * y + t[0] * 1000.,
                        m[1][0] * x + m[1][1] * y + t[1] * 1000.,
                    ]);
                }
            }
            if mapped_platform.len() == 4
                && world.iter().zip(mapped_platform).all(|(a, b)| {
                    b.as_array().is_some_and(|b| {
                        b.len() == 2
                            && (0..2)
                                .all(|i| b[i].as_f64().is_some_and(|x| (x - a[i]).abs() < 1e-6))
                    })
                })
            {
                platforms.push(p);
            }
        }
        if platforms.len() != 1 {
            return Err(bad(
                "source platform selection does not identify one actual outline",
            ));
        }
        let p = platforms[0];
        for v in arr(&p["outer_side_source_lines"])? {
            append(v);
        }
        append(&p["far_edge_source_lines"]);
        if w["actual_annotated_stair_controls"].is_object() {
            let a = &c["actual_annotated_stair_controls"];
            for f in a["flights"].as_array().into_iter().flatten() {
                append(&f["actual_ascent_arrow_lines"]);
            }
            for key in [
                "actual_section_first_flight",
                "actual_section_second_flight",
                "actual_section_underside_lines",
                "actual_section_platform_edges",
            ] {
                append(&a["section"][key]);
            }
        }
    } else {
        let r = source["railing_path_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(
                source["railing_strip_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten(),
            )
            .find(|r| r["candidate_id"] == *id)
            .ok_or_else(|| bad("actual rail source path missing"))?;
        append(&r["source_lines"]);
        append(&r["parallel_source_lines"]);
        for b in r["actual_guard_controls"]["actual_detail_infill"]["actual_detail_bars"]
            .as_array()
            .into_iter()
            .flatten()
        {
            append(&b["source_lines"]);
        }
        for v in r["end_source_lines"].as_array().into_iter().flatten() {
            append(v);
        }
        let placement = arr(&scope["registered_candidate_placements"])?
            .iter()
            .find(|r| r["rail_candidate_id"] == *id)
            .ok_or_else(|| bad("actual registered rail path missing"))?;
        if placement["registered_nominal_path_xy_mm"]
            .as_array()
            .map(Vec::len)
            != w["actual_registered_source_path_xy_mm"]
                .as_array()
                .map(Vec::len)
        {
            return Err(bad("registered rail path cardinality differs"));
        }
    }
    let mut seen = BTreeSet::new();
    refs.retain(|r| seen.insert(serde_json::to_string(r).unwrap_or_default()));
    if refs.is_empty() {
        return Err(bad("family has no actual source references"));
    }
    Ok(refs)
}
fn point2(v: &Value) -> Result<[f64; 2]> {
    Ok([
        v[0].as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| bad("source family point"))?,
        v[1].as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| bad("source family point"))?,
    ])
}
fn bounds(points: &Value) -> Result<[[f64; 2]; 2]> {
    let mut b = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in arr(points)? {
        let q = point2(p)?;
        for i in 0..2 {
            b[0][i] = b[0][i].min(q[i]);
            b[1][i] = b[1][i].max(q[i]);
        }
    }
    if b[0].iter().chain(&b[1]).any(|x| !x.is_finite()) {
        return Err(bad("actual source extent absent"));
    }
    Ok(b)
}
fn extent_matches(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> bool {
    (0..2).all(|i| (0..2).all(|j| (a[i][j] - b[i][j]).abs() <= 0.5 + 1e-8))
}
/// Host-only source-rail terminal resolution. Read the pinned progressive
/// source receipts, then prove an actual live native face before changing an
/// endpoint. It never edits the current document or the original source path.
pub(crate) fn resolve_railing_terminals(
    prior_path: &Path,
    prior_sha: &str,
    scope: &Value,
    witness: &Value,
    family: &Value,
) -> Result<Value> {
    use crate::reference_runner::read_checkpoint;
    let (_, prior) = read(&Pin {
        path: prior_path.to_path_buf(),
        sha256: prior_sha.into(),
    })?;
    if prior["schema"] != "tomoai.dxf-progressive-component-draft/1"
        || prior["native_graph_verified"] != true
    {
        return Err(bad("prior native family support graph"));
    }
    let cp = if prior["native_checkpoint_schema"] == "tomo.session-history/7" {
        crate::reference_runner::native_checkpoint_context::pinned_progressive_context(&prior)?
    } else {
        read_checkpoint(
            Path::new(text(&prior, "native_checkpoint_path")?),
            text(&prior, "native_checkpoint_sha256")?,
        )?
    };
    let retired: BTreeSet<_> = arr(&prior["retired_components"])?
        .iter()
        .filter_map(|r| r["component_id"].as_str())
        .collect();
    let mut columns = Vec::new();
    for stage in arr(&prior["stages"])? {
        let (_, draft) = read(&Pin {
            path: PathBuf::from(text(stage, "component_draft_path")?),
            sha256: text(stage, "component_draft_sha256")?.into(),
        })?;
        for c in arr(&draft["accepted_component_candidates"])? {
            if c["class"] == "column"
                && c["native_binding_verified"] == true
                && !retired.contains(text(c, "component_id")?)
                && c["native_occurrences"]
                    .as_array()
                    .is_some_and(|v| v.len() == 1)
                && c["actual_material_boxes_mm"]
                    .as_array()
                    .is_some_and(|v| v.len() == 1)
            {
                let b: [[i64; 3]; 2] =
                    serde_json::from_value(c["actual_material_boxes_mm"][0].clone())
                        .map_err(|_| bad("source column box"))?;
                columns.push((c.clone(), b));
            }
        }
    }
    resolve_rail_with_live_columns(
        &cp,
        prior_sha,
        text(&prior, "native_checkpoint_sha256")?,
        &columns,
        scope,
        witness,
        family,
    )
}
fn resolve_rail_with_live_columns(
    cp: &Value,
    prior_sha: &str,
    cp_sha: &str,
    columns: &[(Value, [[i64; 3]; 2])],
    scope: &Value,
    w: &Value,
    family: &Value,
) -> Result<Value> {
    use crate::switchback_stair_family::existing_native_side_face;
    let occurrences = arr(&family["occurrences"])?;
    if family["closed"] != false
        || occurrences.len() != 1
        || scope["scope_id"] != w["scope_id"]
        || scope["source_review_sha256"] != w["source_review_sha256"]
    {
        return Err(bad("one open source railing occurrence required"));
    }
    verify_recipe_source(scope, w, family, &occurrences[0], "railing")?;
    let origin: [i64; 3] = serde_json::from_value(occurrences[0]["origin_mm"].clone())
        .map_err(|_| bad("rail origin"))?;
    let raw: Vec<[i64; 2]> =
        serde_json::from_value(family["path_xy_mm"].clone()).map_err(|_| bad("rail path"))?;
    let original: Vec<[i64; 2]> = raw
        .iter()
        .map(|p| [p[0] + origin[0], p[1] + origin[1]])
        .collect();
    let mut path = original.clone();
    if path.len() < 2 {
        return Err(bad("rail source endpoints"));
    }
    let mut faces = Vec::new();
    let mut external = [false, false];
    let z0 = origin[2] + family["base_mm"].as_i64().ok_or_else(|| bad("rail base"))?;
    let z = [
        z0,
        z0 + family["height_mm"]
            .as_i64()
            .ok_or_else(|| bad("rail height"))?,
    ];
    let half = family["handrail_width_mm"]
        .as_i64()
        .ok_or_else(|| bad("rail width"))?
        / 2;
    for end in 0..2 {
        let (k, n) = if end == 0 {
            (0, 1)
        } else {
            (path.len() - 1, path.len() - 2)
        };
        let p = path[k];
        let q = path[n];
        let axis = if p[0] != q[0] && p[1] == q[1] {
            0
        } else if p[1] != q[1] && p[0] == q[0] {
            1
        } else {
            return Err(bad("non-cardinal rail terminal"));
        };
        let cross = [p[1 - axis] - half, p[1 - axis] + half];
        let inside: Vec<_> = columns
            .iter()
            .filter(|(_, b)| {
                (0..2).all(|d| b[0][d] <= p[d] && p[d] <= b[1][d])
                    && b[0][2] <= z[0]
                    && b[1][2] >= z[1]
            })
            .collect();
        if inside.is_empty() {
            continue;
        }
        if inside.len() != 1 {
            return Err(bad("ambiguous native terminal column"));
        }
        let (c, b) = inside[0];
        let plane = if q[axis] > p[axis] {
            b[1][axis]
        } else {
            b[0][axis]
        };
        if (plane - p[axis]) * (q[axis] - p[axis]) < 0
            || (plane - p[axis]).abs() >= (q[axis] - p[axis]).abs()
        {
            return Err(bad("terminal face outside finite source edge"));
        }
        let face =
            existing_native_side_face(cp, &c["native_occurrences"][0], axis, plane, cross, z)?;
        path[k][axis] = plane;
        external[end] = true;
        faces.push(json!({"end":end,"axis":axis,"source_endpoint_mm":p,"clipped_endpoint_mm":path[k],"component_id":c["component_id"],"source_segment_references":c["source_segment_references"],"native_face":face}));
    }
    let r = find(
        &scope["source_geometry_candidates"]["railing_path_candidates"],
        "candidate_id",
        &w["candidate_id"],
    )?;
    let map = &scope["actual_nominal_mapping"];
    let m = &map["linear_matrix"];
    let tr = &map["translation_m"];
    let mut stations = BTreeMap::<[i64; 2], Value>::new();
    for post in arr(&r["actual_post_candidates"])? {
        let b = bounds(&post["nominal_source_path_xyz_mm"])?;
        let p = [(b[0][0] + b[1][0]) / 2., (b[0][1] + b[1][1]) / 2.];
        let mut xy = [0i64; 2];
        for i in 0..2 {
            let a = m[i][0].as_f64().ok_or_else(|| bad("source post map"))? * p[0]
                + m[i][1].as_f64().ok_or_else(|| bad("source post map"))? * p[1]
                + tr[i]
                    .as_f64()
                    .ok_or_else(|| bad("source post translation"))?
                    * 1000.;
            xy[i] = a.round() as i64;
        }
        if stations.insert(xy, post.clone()).is_some() {
            return Err(bad("duplicate actual source post station"));
        }
    }
    let mut removed = Vec::new();
    for end in 0..2 {
        if external[end] {
            let k = if end == 0 { 0 } else { original.len() - 1 };
            let p = stations
                .remove(&original[k])
                .ok_or_else(|| bad("source endpoint post absent"))?;
            removed.push(p);
        }
    }
    let mut used = BTreeSet::new();
    let mut offsets = Vec::new();
    for e in path.windows(2) {
        let (p, q) = (e[0], e[1]);
        let axis = if p[0] != q[0] { 0 } else { 1 };
        let length = (q[axis] - p[axis]).abs();
        let mut a = vec![0, length];
        for k in stations.keys() {
            if k[1 - axis] == p[1 - axis]
                && k[axis] >= p[axis].min(q[axis])
                && k[axis] <= p[axis].max(q[axis])
            {
                a.push((k[axis] - p[axis]).abs());
                used.insert(*k);
            }
        }
        a.sort_unstable();
        a.dedup();
        offsets.push(a);
    }
    if used.len() != stations.len()
        || path
            .iter()
            .enumerate()
            .any(|(i, p)| i > 0 && i + 1 < path.len() && !stations.contains_key(p))
    {
        return Err(bad("source post station not preserved on finite rail path"));
    }
    let mut recipe = family.clone();
    recipe["occurrences"][0]["origin_mm"] = json!([path[0][0], path[0][1], origin[2]]);
    recipe["path_xy_mm"] = json!(path
        .iter()
        .map(|p| [p[0] - path[0][0], p[1] - path[0][1]])
        .collect::<Vec<_>>());
    recipe["explicit_station_offsets_mm"] = json!(offsets);
    recipe["terminal_supports"] = json!(external);
    Ok(
        json!({"schema":"tomoai.source-railing-terminal-resolution/1","prior_progressive_receipt_sha256":prior_sha,"prior_checkpoint_sha256":cp_sha,"original_registered_path_mm":original,"corrected_path_mm":path,"original_source_witness":w,"actual_terminal_faces":faces,"removed_source_terminal_posts":removed,"retained_source_posts":stations.values().collect::<Vec<_>>(),"recipe":recipe,"source_support_surface_verified":false,"measurement_verified":false,"structural_load_verified":false}),
    )
}

fn verify_recipe_source(
    scope: &Value,
    w: &Value,
    f: &Value,
    occ: &Value,
    class: &str,
) -> Result<()> {
    let origin = point2(&occ["origin_mm"])?;
    let z = occ["origin_mm"][2]
        .as_i64()
        .ok_or_else(|| bad("actual family nominal level"))?;
    if class == "stair" {
        let interval = &w["actual_structural_interval"];
        if !arr(&scope["matching_source_structural_interval_candidates"])?.contains(interval)
            && !scope["selected_nominal_source_interval_candidates"]
                .as_array()
                .is_some_and(|rows| rows.contains(interval))
        {
            return Err(bad(
                "nominal stair interval not observed in actual source audit",
            ));
        }
        let lower = interval["lower_elevation_m"]
            .as_f64()
            .ok_or_else(|| bad("actual interval lower"))?
            * 1000.;
        let upper = interval["upper_elevation_m"]
            .as_f64()
            .ok_or_else(|| bad("actual interval upper"))?
            * 1000.;
        let flights = arr(&f["flights"])?;
        let total = flights
            .iter()
            .try_fold(0i64, |sum, fl| sum.checked_add(fl["rise_mm"].as_i64()?))
            .ok_or_else(|| bad("stair rise"))?;
        if (z as f64 - lower).abs() > 0.5 + 1e-8 || ((z + total) as f64 - upper).abs() > 0.5 + 1e-8
        {
            return Err(bad(
                "stair nominal endpoints differ from selected structural interval",
            ));
        }
        let placement = &w["actual_registered_plan_corners"];
        if placement["actual_full_source_extent"] == true {
            let full = &w["actual_full_return_stair_evidence"];
            let treads = full["actual_full_tread_count_per_flight"]
                .as_i64()
                .filter(|n| *n > 0)
                .ok_or_else(|| bad("actual full stair tread count"))?;
            let pitch = full["actual_tread_depth_mm"]
                .as_i64()
                .filter(|n| *n > 0)
                .ok_or_else(|| bad("actual full stair tread depth"))?;
            let risers = treads
                .checked_add(1)
                .ok_or_else(|| bad("actual full stair riser count"))?;
            if flights.len() != 2
                || !flights.iter().all(|fl| {
                    fl["terminal_riser_at_landing"] == true
                        && fl["riser_count"].as_i64() == Some(risers)
                        && fl["tread_depth_mm"].as_i64() == Some(pitch)
                })
            {
                return Err(bad("recipe full stair R/T differs from actual source"));
            }
            let section = crate::dxf_stair_railing_source::full_return_source_rise_proof(
                full,
                treads,
                z,
                z.checked_add(total)
                    .ok_or_else(|| bad("actual full stair rise"))?,
                interval["actual_lower_finished_datum"]["actual_datum_pair"]["level_key"].as_str(),
            )
            .ok_or_else(|| {
                bad("actual full stair source section/finished datum binding differs")
            })?;
            if section != interval["actual_section_evidence"] {
                return Err(bad("actual full stair section evidence differs"));
            }
        }
        let expected = arr(&placement["registered_nominal_flight_plan_corners_mm"])?
            .iter()
            .map(bounds)
            .collect::<Result<Vec<_>>>()?;
        let mut actual = Vec::new();
        for fl in flights {
            let (axis, sign) = match fl["direction"].as_str() {
                Some("positive_x") => (0, 1.),
                Some("negative_x") => (0, -1.),
                Some("positive_y") => (1, 1.),
                Some("negative_y") => (1, -1.),
                _ => return Err(bad("stair direction")),
            };
            let raw = point2(&fl["origin_xy_mm"])?;
            let start = [raw[0] + origin[0], raw[1] + origin[1]];
            let length = fl["riser_count"]
                .as_f64()
                .zip(fl["tread_depth_mm"].as_f64())
                .map(|(a, b)| {
                    (a - if fl["terminal_riser_at_landing"] == true {
                        1.
                    } else {
                        0.
                    }) * b
                })
                .ok_or_else(|| bad("flight run"))?;
            let width = fl["clear_width_mm"]
                .as_f64()
                .ok_or_else(|| bad("flight width"))?;
            let mut lo = start;
            let mut hi = start;
            lo[axis] = (start[axis] + sign * length).min(start[axis]);
            hi[axis] = (start[axis] + sign * length).max(start[axis]);
            hi[1 - axis] += width;
            actual.push([lo, hi]);
        }
        if expected.len() != 2
            || actual.len() != 2
            || !((extent_matches(expected[0], actual[0]) && extent_matches(expected[1], actual[1]))
                || (extent_matches(expected[0], actual[1])
                    && extent_matches(expected[1], actual[0])))
        {
            return Err(bad(
                "recipe stair plan spans differ from actual registered source",
            ));
        }
        let po = point2(&f["platform"]["origin_xy_mm"])?;
        let size = point2(&f["platform"]["size_xy_mm"])?;
        let p0 = [po[0] + origin[0], po[1] + origin[1]];
        if !extent_matches(
            [p0, [p0[0] + size[0], p0[1] + size[1]]],
            bounds(&placement["registered_nominal_platform_corners_mm"])?,
        ) {
            return Err(bad(
                "recipe platform footprint differs from selected actual outline",
            ));
        }
    } else {
        let placement = arr(&scope["registered_candidate_placements"])?
            .iter()
            .find(|p| p["rail_candidate_id"] == w["candidate_id"])
            .ok_or_else(|| bad("registered rail source placement"))?;
        let expected = arr(&placement["registered_nominal_path_xy_mm"])?;
        let actual = arr(&f["path_xy_mm"])?;
        if actual.len() != expected.len() {
            return Err(bad("rail source path count differs"));
        }
        for (a, b) in actual.iter().zip(expected) {
            let a = point2(a)?;
            let b = point2(b)?;
            if (0..2).any(|i| (a[i] + origin[i] - b[i]).abs() > 0.5 + 1e-8) {
                return Err(bad("recipe railing path differs from actual source"));
            }
        }
        if w["declared_nominal_railing_datum_mm"]
            .as_i64()
            .or_else(|| w["first_floor_owner_finished_datum_mm"].as_i64())
            != Some(z)
        {
            return Err(bad(
                "rail nominal datum differs from declared adjustable datum",
            ));
        }
    }
    Ok(())
}
pub fn run_source_family_stage_receipt(raw: &[u8]) -> Result<Value> {
    let req: Request =
        serde_json::from_slice(raw).map_err(|_| bad("invalid source family receipt request"))?;
    if req.schema != "tomoai.dxf-source-family-stage-receipt-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
    {
        return Err(bad("fresh source family receipt destination required"));
    }
    let (_, recipe) = read(&req.recipe)?;
    let (_, binding) = read(&req.source_binding)?;
    let (audit_raw, audit) = read(&req.source_audit)?;
    let (_, native) = read(&req.native_result)?;
    let (_, cp) = read(&req.native_checkpoint)?;
    if binding["source_recipe_sha256"] != req.recipe.sha256
        || binding["source_evidence_audit_sha256"] != req.source_audit.sha256
        || native["binding"]["source_evidence"]["source_stage_binding"] != binding
        || native["actual_geometry_generated"] != true
        || native["state"] != "isolated_native_document_verified"
        || native["project_write_authorized"] != false
    {
        return Err(bad(
            "native result does not identify actual accepted source family stage",
        ));
    }
    let doc = &native["native_document"];
    if doc["native_graph_verified"] != true
        || doc["actual_native_document_written"] != true
        || doc["native_checkpoint_sha256"] != req.native_checkpoint.sha256
        || doc["native_revision"] != cp["revision"]
    {
        return Err(bad("native family checkpoint or graph proof differs"));
    }
    let edits = arr(&cp["edits"])?;
    let cursor = cp["cursor"]
        .as_u64()
        .ok_or_else(|| bad("checkpoint cursor"))? as usize;
    if cursor != edits.len() {
        return Err(bad("native source stage is not current history head"));
    }
    let graph = edits
        .iter()
        .rev()
        .find_map(|e| e.get("document").filter(|x| x.is_object()))
        .ok_or_else(|| bad("actual native document graph absent"))?;
    // Replay the exact identifier lowering used by the analytic native compiler.
    // Keep raw source keys for evidence identity, and require the lowered group and
    // instance identities to match actual native membership (never select by proximity).
    let mut normalized_recipe = recipe.clone();
    let aliases = crate::component_layout::normalize_identifiers(&mut normalized_recipe)?;
    let native_key = |key: &str| aliases.get(key).cloned().unwrap_or_else(|| key.to_owned());
    let mut accepted = Vec::new();
    let mut levels: BTreeMap<String, (i64, Value)> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut instances = BTreeSet::new();
    let witnesses = arr(&binding["stage_witnesses"])?;
    for w in witnesses {
        let key = text(w, "key")?;
        let actual_key = native_key(key);
        let (class, logical_name, family, rel, occ) = {
            let mut found = None;
            for (class, collection, proof, logical) in [
                (
                    "stair",
                    "switchback_stair_families",
                    "switchback_stair_family_proof",
                    "logical_stair",
                ),
                (
                    "railing",
                    "railing_families",
                    "rectangular_railing_family_proof",
                    "logical_railing",
                ),
            ] {
                for f in recipe[collection].as_array().into_iter().flatten() {
                    for o in arr(&f["occurrences"])? {
                        if o["key"] == key {
                            let rel = native[proof]["native_relations"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .find(|r| r[logical]["instance_key"] == actual_key)
                                .ok_or_else(|| bad("actual native family relation absent"))?;
                            if found.is_some() {
                                return Err(bad("source family instance key ambiguous"));
                            }
                            found = Some((class, logical, f, rel, o));
                        }
                    }
                }
            }
            found.ok_or_else(|| bad("source family recipe instance absent"))?
        };
        let logical = &rel[logical_name];
        let instance = find(&graph["instances"], "id", &logical["instance_uuid"])?;
        let definition = find(&graph["definitions"], "id", &logical["definition_uuid"])?;
        if instance["name"] != actual_key
            || instance["definition"] != definition["id"]
            || !instances.insert(text(instance, "id")?.to_owned())
        {
            return Err(bad("native logical family instance differs"));
        }
        let declared_group = text(occ, "group")?;
        let expected_group = native_key(declared_group);
        let group = arr(&graph["groups"])?
            .iter()
            .find(|g| {
                g["name"] == expected_group
                    && g["members"]
                        .as_array()
                        .is_some_and(|m| m.contains(&instance["id"]))
            })
            .ok_or_else(|| bad("actual native family group absent"))?;
        let group_name = text(group, "name")?.to_owned();
        let level = occ["origin_mm"][2]
            .as_i64()
            .ok_or_else(|| bad("nominal family datum missing"))?;
        let basis = json!({"basis":"explicit_adjustable_source_family_nominal_datum","source_witness":w,"declared_level_group":declared_group,"native_level_group":group_name,"assumptions":binding["assumptions"],"measurement_verified":false});
        if levels.get(&group_name).is_some_and(|(v, _)| *v != level) {
            return Err(bad("source family group datum conflict"));
        }
        levels
            .entry(group_name.clone())
            .or_insert((level, basis.clone()));
        let members = arr(&logical["members"])?;
        let def_members = arr(&definition["members"])?;
        if members.len() != def_members.len() {
            return Err(bad("family native member count differs"));
        }
        let mut occurrences = Vec::new();
        for member in members {
            let object = find(&graph["objects"], "id", &member["object_uuid"])?;
            if !def_members.contains(&object["id"])
                || !seen.insert(format!("{key}:{}", text(object, "id")?))
            {
                return Err(bad("actual native family member duplicate or absent"));
            }
            let entity = &object["geometry"]["entity"];
            if entity["kind"] != "body" {
                return Err(bad("native family member not an actual body"));
            }
            let archive: Value = serde_json::from_str(text(entity, "archive")?)
                .map_err(|_| bad("native family archive JSON"))?;
            if archive["schema"] != "tomo.brep/2" || archive["id"] != member["body_id"] {
                return Err(bad("native family body archive identity differs"));
            }
            occurrences.push(json!({"source_body_id":archive["id"],"object_id":object["id"],"instance_path":[instance["id"]],
              "definition_id":definition["id"],"metre_transform":instance["metre_transform"],"logical_part_role":member.get("kind").cloned().unwrap_or(json!("material_part"))}));
        }
        let scope = audit["source_scope_evidence"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| {
                s["scope_id"] == w["scope_id"]
                    && s["source_review_sha256"] == w["source_review_sha256"]
            })
            .ok_or_else(|| bad("actual source family witness scope absent"))?;
        if class == "railing" && w["actual_terminal_resolution"].is_object() {
            let prior = &w["actual_terminal_resolution"];
            let replay = resolve_railing_terminals(
                Path::new(text(prior, "prior_receipt_path")?),
                text(prior, "prior_progressive_receipt_sha256")?,
                scope,
                &prior["original_source_witness"],
                &prior["original_recipe"],
            )?;
            if replay != prior["resolution"] || replay["recipe"] != *family {
                return Err(bad("actual source rail terminal resolution differs"));
            }
        } else {
            verify_recipe_source(scope, w, family, occ, class)?;
        }
        let refs = references(scope, w, class)?;
        let component_id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!([req.source_audit.sha256, w["candidate_id"], key]))
                .expect("serializable source component identity"),
        );
        accepted.push(json!({"component_id":component_id,"class":class,"level_group":group_name,"nominal_level_elevation_mm":level,
         "source_id":scope["source_id"],"source_scope_id":w["scope_id"],"native_instance_key":actual_key,"declared_instance_key":key,"declared_level_group":declared_group,"native_prototype_key":definition["name"],
         "native_part_count":occurrences.len(),"native_binding_verified":true,"native_occurrences":occurrences,
         "ifc_geometry_profile":"planar_facets","source_segment_references":refs,
         "vertical_dimension_basis":"explicit_adjustable_native_family_from_source_evidence","vertical_datum_evidence":basis,
         "source_family_recipe":family,"native_family_relation":rel,"semantic_verified":false,"geometry_basis":"actual_source_bound_native_parameter_family"}));
    }
    if seen.len() as u64
        != native["analytic_occurrence_proof"]["verified_world_component_count"]
            .as_u64()
            .unwrap_or(0)
        || instances.len() != graph["instances"].as_array().map(Vec::len).unwrap_or(0)
    {
        return Err(bad(
            "native occurrence coverage differs from source family stage",
        ));
    }
    let levels = levels
        .into_iter()
        .map(|(g, (z, b))| json!({"level_group":g,"elevation_mm":z,"basis":b}))
        .collect::<Vec<_>>();
    fs::create_dir(&req.out).map_err(|_| bad("fresh source family receipt directory"))?;
    save(&req.out.join("source-collection.json"), &audit_raw)?;
    let mut result = json!({"schema":"tomoai.dxf-component-draft/1","source_collection":"source-collection.json","source_collection_sha256":req.source_audit.sha256,
      "native_checkpoint_sha256":req.native_checkpoint.sha256,"native_geometry_written":true,"native_result":native,
      "level_elevations_mm":levels,"accepted_component_candidates":accepted,"unresolved_component_candidates":binding["unresolved_candidates"],
      "planned_logical_instances":instances.len(),"planned_native_material_parts":seen.len(),"planned_unique_definitions":doc["native_definition_count"],
      "measurement_verified":false,"physical_registration_verified":false,"provider_calls":0});
    let source_assumptions = result["accepted_component_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            c["vertical_datum_evidence"]["source_witness"]["actual_structural_interval"]
                .get("source_assumption")
                .cloned()
        })
        .collect::<Vec<_>>();
    if !source_assumptions.is_empty() {
        result["source_assumptions"] = json!(source_assumptions);
    }
    save(
        &req.out.join("component-draft.json"),
        &serde_json::to_vec(&result).map_err(|_| bad("source family component draft JSON"))?,
    )?;
    Ok(result)
}
