//! Join actual source-only stair/rail observations and nominal sheet registration.
//! A candidate is not a verified staircase or level: only explicit selections
//! and adjustable controls can produce a native family recipe.
use crate::{
    dxf_stair_railing_source::{
        registered_railing_recipe, switchback_stair_recipe, RailControls, SwitchbackControls,
    },
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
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
struct Selection {
    source_id: String,
    scope_id: String,
    candidate_id: String,
    kind: String,
    controls: Value,
    #[serde(default)]
    interval_key: Option<String>,
    basis_note: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    source_reviews: Vec<Pin>,
    registration: Pin,
    #[serde(default)]
    level_table: Option<Pin>,
    #[serde(default)]
    source_datums: Option<Pin>,
    #[serde(default)]
    source_resolution_mode: crate::source_resolution_policy::SourceResolutionMode,
    #[serde(default)]
    recipe_base: Option<Value>,
    #[serde(default)]
    selections: Vec<Selection>,
    out: PathBuf,
}
fn read(p: &Pin) -> Result<Value> {
    if digest_file(&p.path, 512 * 1024 * 1024)? != p.sha256 {
        return Err(bad("source-family input pin differs"));
    }
    serde_json::from_slice(&fs::read(&p.path).map_err(|_| bad("source-family input read"))?)
        .map_err(|_| bad("source-family input JSON"))
}
fn save(p: &Path, v: &Value) -> Result<String> {
    let bytes = serde_json::to_vec(v).map_err(|_| bad("source-family result JSON"))?;
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .and_then(|mut f| f.write_all(&bytes))
        .map_err(|_| bad("fresh source-family output"))?;
    Ok(crate::agent_loop::hash(&bytes))
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn map_point(m: [[f64; 2]; 2], t: [f64; 2], x: f64, y: f64) -> [f64; 2] {
    [
        m[0][0] * x + m[0][1] * y + t[0] * 1000.,
        m[1][0] * x + m[1][1] * y + t[1] * 1000.,
    ]
}
fn map_box(m: [[f64; 2]; 2], t: [f64; 2], b: [f64; 4]) -> Vec<[f64; 2]> {
    [b[0], b[2]]
        .into_iter()
        .flat_map(|x| [b[1], b[3]].into_iter().map(move |y| map_point(m, t, x, y)))
        .collect()
}
fn placements(scope: &Value, mapping: &Value) -> Vec<Value> {
    let Ok(m) = serde_json::from_value::<[[f64; 2]; 2]>(mapping["linear_matrix"].clone()) else {
        return Vec::new();
    };
    let Ok(t) = serde_json::from_value::<[f64; 2]>(mapping["translation_m"].clone()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in rows(&scope["parallel_return_flight_candidates"]) {
        let Some(axis) = c["run_axis"]
            .as_u64()
            .filter(|x| *x < 2)
            .map(|x| x as usize)
        else {
            continue;
        };
        let Ok(runs) = serde_json::from_value::<[[f64; 2]; 2]>(c["run_spans_mm"].clone()) else {
            continue;
        };
        let Ok(crosses) = serde_json::from_value::<[[f64; 2]; 2]>(c["cross_spans_mm"].clone())
        else {
            continue;
        };
        let boxes = (0..2)
            .map(|i| {
                let mut b = [0.; 4];
                b[axis] = runs[i][0];
                b[axis + 2] = runs[i][1];
                b[1 - axis] = crosses[i][0];
                b[3 - axis] = crosses[i][1];
                map_box(m, t, b)
            })
            .collect::<Vec<_>>();
        for (index, p) in rows(&c["platform_outline_candidates"]).enumerate() {
            let Ok(b) =
                serde_json::from_value::<[f64; 4]>(p["nominal_platform_region_xy_mm"].clone())
            else {
                continue;
            };
            out.push(json!({"return_candidate_id":c["candidate_id"],"platform_candidate_index":index,"actual_far_edge_continuous":p["actual_far_edge_continuous"],"registered_nominal_flight_plan_corners_mm":boxes,"registered_nominal_platform_corners_mm":map_box(m,t,b),"ascent_or_stair_level_binding_verified":false}));
        }
    }
    for r in rows(&scope["railing_path_candidates"]).chain(rows(&scope["railing_strip_candidates"]))
    {
        let Ok(raw) =
            serde_json::from_value::<Vec<[f64; 3]>>(r["nominal_source_path_xyz_mm"].clone())
        else {
            continue;
        };
        out.push(json!({"rail_candidate_id":r["candidate_id"],"registered_nominal_path_xy_mm":raw.into_iter().map(|p|map_point(m,t,p[0],p[1])).collect::<Vec<_>>(),"railing_role_and_level_binding_verified":false}));
    }
    out
}
fn row<'a>(v: &'a Value, k: &str, id: &str) -> Option<&'a Value> {
    rows(v).find(|x| x[k].as_str() == Some(id))
}
fn mm(v: &Value) -> Result<i64> {
    let z = v
        .as_f64()
        .ok_or_else(|| bad("actual nominal structural elevation missing"))?
        * 1000.;
    if !z.is_finite() || (z - z.round()).abs() > 0.5 || z.abs() > 1e9 {
        return Err(bad("nominal source level not representable"));
    }
    Ok(z.round() as i64)
}
// Only actual architectural plan title occurrences, never axis-origin notes,
// can identify source finished floors. Reconcile the annotated section's
// endpoints with two separately registered source plan titles.
fn finished_plan_level(scope: &Value) -> Option<(i64, Value)> {
    if scope["source_id"] != "architectural"
        || scope["nominal_registration_state"] != "actual_nominal_mapping"
    {
        return None;
    }
    let re = regex::Regex::new(r"([+±-]\d+\.\d+)").ok()?;
    let matches = rows(&scope["actual_source_title_candidates"])
        .filter_map(|t| {
            let text = t["raw_text"].as_str()?;
            let lower = text.to_lowercase();
            if !(text.contains("建筑平面图") || lower.contains("floor plan"))
                || text.contains("原点")
                || text.contains("楼梯")
                || text.contains("剖面")
                || text.contains("投影")
            {
                return None;
            }
            let v = re
                .captures(text)?
                .get(1)?
                .as_str()
                .replace('±', "+")
                .parse::<f64>()
                .ok()?;
            Some(((v * 1000.).round() as i64, t.clone()))
        })
        .collect::<Vec<_>>();
    (matches.len() == 1).then(|| matches[0].clone())
}
fn registered_stair_footprint(scope: &Value, c: &Value, index: u64) -> Option<Vec<i64>> {
    let p = rows(&scope["registered_candidate_placements"]).find(|p| {
        p["return_candidate_id"] == c["candidate_id"]
            && p["platform_candidate_index"] == index
            && p["actual_far_edge_continuous"] == true
    })?;
    let mut corners = Vec::new();
    for f in rows(&p["registered_nominal_flight_plan_corners_mm"]) {
        let mut points = rows(f)
            .map(|p| {
                [
                    p[0].as_f64().unwrap_or(f64::NAN),
                    p[1].as_f64().unwrap_or(f64::NAN),
                ]
            })
            .collect::<Vec<_>>();
        if points.len() != 4 || points.iter().flatten().any(|x| !x.is_finite()) {
            return None;
        }
        points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        corners.push(
            points
                .into_iter()
                .flatten()
                .map(|x| x.round() as i64)
                .collect::<Vec<_>>(),
        );
    }
    corners.sort();
    Some(corners.into_iter().flatten().collect())
}
fn observed_family_selections(evidence: &mut [Value]) {
    let levels = evidence.iter().map(finished_plan_level).collect::<Vec<_>>();
    for i in 0..evidence.len() {
        let Some((floor, title)) = levels[i].clone() else {
            continue;
        };
        let scope = evidence[i].clone();
        let mut selections = Vec::new();
        let mut finished_intervals = Vec::new();
        for c in rows(&scope["source_geometry_candidates"]["parallel_return_flight_candidates"]) {
            let a = &c["actual_annotated_stair_controls"];
            let sec = &a["section"];
            if !sec.is_object() || sec["lower_finished_level_mm"] != floor {
                continue;
            }
            let Some(upper) = sec["upper_finished_level_mm"].as_i64() else {
                continue;
            };
            let Some(index) = a["platform_candidate_index"].as_u64() else {
                continue;
            };
            let Some(foot) = registered_stair_footprint(&scope, c, index) else {
                continue;
            };
            let matches = evidence
                .iter()
                .enumerate()
                .filter(|(j, s)| {
                    *j != i
                        && s["source_id"] == scope["source_id"]
                        && s["source_sha256"] == scope["source_sha256"]
                        && levels[*j].as_ref().is_some_and(|(z, _)| *z == upper)
                })
                .filter(|(_, s)| {
                    rows(&s["source_geometry_candidates"]["parallel_return_flight_candidates"]).any(
                        |other| {
                            other["actual_annotated_stair_controls"]["platform_candidate_index"]
                                .as_u64()
                                .and_then(|n| registered_stair_footprint(s, other, n))
                                .as_ref()
                                == Some(&foot)
                        },
                    )
                })
                .collect::<Vec<_>>();
            if matches.len() != 1 {
                continue;
            }
            let (j, up) = matches[0];
            let key = format!("finished-{}", &c["candidate_id"].as_str().unwrap()[..12]);
            let interval = json!({"interval_key":key,"lower_level_key":scope["scope_id"],"upper_level_key":up["scope_id"],"lower_elevation_m":floor as f64/1000.,"upper_elevation_m":upper as f64/1000.,"basis":"actual_registered_architectural_finished_plan_titles_and_annotated_section","actual_lower_plan_title":title,"actual_upper_plan_title":levels[j].as_ref().unwrap().1,"actual_section_evidence":sec,"measurement_verified":false});
            finished_intervals.push(interval.clone());
            let name = format!("stair-{}", &c["candidate_id"].as_str().unwrap()[..10]);
            selections.push(json!({"kind":"stair","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":c["candidate_id"],"interval_key":key,"basis_note":"Source R/T marks, actual ascent arrows, opposed section profiles, landing and two finished-floor titles. Written board+finish selected as adjustable nominal; graphic thickness discrepancy retained, support/headroom unverified.","controls":{"key":name,"group":format!("source-stair-{floor}"),"platform_candidate_index":index,"first_ascending_flight_index":a["first_ascending_flight_index"],"source_intervals_interpreted_as_risers":false,"intermediate_level_mm":sec["intermediate_finished_level_mm"],"slab_vertical_thickness_mm":sec["authored_board_thickness_mm"],"finish_thickness_mm":sec["authored_finish_thickness_mm"],"structure_material":"nominal-stair-structure","finish_material":"nominal-stair-finish","nominal_rounding_tolerance_mm":0.5}}));
        }
        for c in rows(&scope["source_geometry_candidates"]["railing_path_candidates"]) {
            let a = &c["actual_guard_controls"];
            if a["state"] != "actual_accessible_terrace_and_matching_guard_detail"
                || a["nominal_base_elevation_mm"] != floor
            {
                continue;
            }
            let obs = &a["actual_detail_infill"];
            let infill = if let (Some(w), Some(gap), Some(bottom)) = (
                obs["bar_width_mm"].as_i64(),
                obs["actual_bar_clear_gap_mm"].as_i64(),
                obs["actual_bar_bottom_clearance_mm"].as_i64(),
            ) {
                // Source elevation supplies bar width and clearance, not depth or
                // bottom member. Explicit adjustable nominal lower-rail/depth choice.
                if bottom >= w && w > 0 && gap > 0 {
                    json!({"kind":"vertical_balusters","depth_mm":w+(w%2),"width_mm":w,"max_clear_gap_mm":gap,"bottom_clearance_mm":bottom-w,"lower_rail_height_mm":w,"material":"nominal-guard-metal"})
                } else {
                    json!({"kind":"none"})
                }
            } else {
                json!({"kind":"none"})
            };
            let name = format!("guard-{}", &c["candidate_id"].as_str().unwrap()[..10]);
            selections.push(json!({"kind":"railing","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":c["candidate_id"],"basis_note":"Actual accessible terrace label, paired rail edges, post centers and matching guard detail. Nominal adjustable infill depth and lower rail; not load or code verification. Non-accessible/projected roof paths excluded.","controls":{"key":name,"group":format!("source-guard-{floor}"),"source_path_interpreted_as_centerline":true,"registered_origin_mm":[0,0,floor],"base_mm":0,"height_mm":a["height_mm"],"max_post_spacing_mm":c["actual_max_post_station_spacing_mm"],"post_size_mm":a["post_size_mm"],"handrail_width_mm":a["handrail_width_mm"],"handrail_height_mm":a["handrail_height_mm"],"post_material":"nominal-guard-metal","handrail_material":"nominal-guard-metal","edge_role":"balcony_edge","infill":infill,"nominal_rounding_tolerance_mm":0.5}}));
        }
        evidence[i]["observed_source_family_selections"] = json!(selections);
        evidence[i]["actual_finished_interval_candidates"] = json!(finished_intervals);
        evidence[i]["adjacent_source_interval_candidates"]
            .as_array_mut()
            .expect("actual interval list")
            .extend(finished_intervals);
    }
}
pub(crate) fn full_stair_placement(scope: &Value, c: &Value) -> Option<Value> {
    let full = &c["actual_full_return_stair_evidence"];
    if !full.is_object() {
        return None;
    }
    let axis = c["run_axis"].as_u64().filter(|n| *n < 2)? as usize;
    let runs =
        serde_json::from_value::<[[f64; 2]; 2]>(full["actual_full_flight_run_spans_mm"].clone())
            .ok()?;
    let crosses = serde_json::from_value::<[[f64; 2]; 2]>(c["cross_spans_mm"].clone()).ok()?;
    let m = serde_json::from_value::<[[f64; 2]; 2]>(
        scope["actual_nominal_mapping"]["linear_matrix"].clone(),
    )
    .ok()?;
    let t = serde_json::from_value::<[f64; 2]>(
        scope["actual_nominal_mapping"]["translation_m"].clone(),
    )
    .ok()?;
    let landing =
        serde_json::from_value::<[f64; 4]>(full["actual_landing_bounds_mm"].clone()).ok()?;
    let boxes = (0..2)
        .map(|i| {
            let mut b = [0.; 4];
            b[axis] = runs[i][0];
            b[axis + 2] = runs[i][1];
            b[1 - axis] = crosses[i][0];
            b[3 - axis] = crosses[i][1];
            map_box(m, t, b)
        })
        .collect::<Vec<_>>();
    Some(
        json!({"return_candidate_id":c["candidate_id"],"actual_far_edge_continuous":true,"registered_nominal_flight_plan_corners_mm":boxes,"registered_nominal_platform_corners_mm":map_box(m,t,landing),"actual_full_source_extent":true,"ascent_or_stair_level_binding_verified":false}),
    )
}
fn full_stair_signature(placement: &Value) -> Option<Vec<i64>> {
    let quantized = |v: &Value| -> Option<Vec<i64>> {
        let mut points = serde_json::from_value::<Vec<[f64; 2]>>(v.clone()).ok()?;
        if points.len() != 4 || points.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        Some(
            points
                .into_iter()
                .flatten()
                .map(|v| v.round() as i64)
                .collect(),
        )
    };
    let mut flights = rows(&placement["registered_nominal_flight_plan_corners_mm"])
        .map(quantized)
        .collect::<Option<Vec<_>>>()?;
    if flights.len() != 2 {
        return None;
    }
    flights.sort();
    let mut sig = flights.into_iter().flatten().collect::<Vec<_>>();
    sig.extend(quantized(
        &placement["registered_nominal_platform_corners_mm"],
    )?);
    Some(sig)
}
fn observed_full_stair_selections(evidence: &mut [Value], datum: &Value, reg: &Value) {
    use crate::source_resolution_policy::{
        SourceAssumption, SourceAssumptionBasis, SourceResolutionMode,
    };
    // Bind only actual nominal finished-plan datum pairs to the exact source
    // role/scope chosen by the existing envelope title resolver.
    let mut finished = Vec::<(u32, i64, usize, Value)>::new();
    for pair in rows(&datum["paired_architectural_structural_datums"]) {
        if pair["state"] != "nominal_source_datum_pair" {
            continue;
        }
        let Some(key) = pair["level_key"].as_str() else {
            continue;
        };
        let Some(n) = key
            .strip_prefix("floor_")
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(z) = pair["architectural_elevation_mm"].as_i64() else {
            continue;
        };
        let scopes = rows(&reg["source_sheet_comparisons"])
            .filter(|s| {
                s["source_id"] == "architectural"
                    && s["source_sha256"] == datum["architectural_source_sha256"]
                    && s["inventory_sha256"] == datum["architectural_inventory_sha256"]
                    && s["comparison"]["nominal_mapping"].is_object()
                    && crate::dxf_case_envelope::primary_main_plan_title(s, key).is_some()
            })
            .collect::<Vec<_>>();
        let Some(scope) = crate::dxf_case_envelope::autonomous_envelope_scope(&scopes, reg, key)
        else {
            continue;
        };
        let Some(i) = evidence.iter().position(|e| {
            e["source_id"] == scope["source_id"]
                && e["scope_id"] == scope["sheet_grid_candidate_id"]
        }) else {
            continue;
        };
        let Some(title) = crate::dxf_case_envelope::primary_main_plan_title(scope, key) else {
            continue;
        };
        finished.push((n,z,i,json!({"actual_datum_pair":pair,"actual_plan_title":title,"actual_registered_scope_id":scope["sheet_grid_candidate_id"]})));
    }
    let mut additions = Vec::new();
    for (n, lower, i, lower_ref) in &finished {
        let uppers = finished
            .iter()
            .filter(|(u, _, _, _)| *u == n + 1)
            .collect::<Vec<_>>();
        let [(_, upper, j, upper_ref)] = uppers.as_slice() else {
            continue;
        };
        let scope = &evidence[*i];
        let up = &evidence[*j];
        let mut seen = BTreeSet::new();
        for c in rows(&scope["source_geometry_candidates"]["parallel_return_flight_candidates"]) {
            let full = &c["actual_full_return_stair_evidence"];
            if !full.is_object() {
                continue;
            }
            let Some(treads) = full["actual_full_tread_count_per_flight"]
                .as_i64()
                .filter(|n| *n > 0)
            else {
                continue;
            };
            let rise = *upper - *lower;
            if rise <= 0 {
                continue;
            }
            let key = format!("floor_{n}");
            let Some(section_rise) = crate::dxf_stair_railing_source::full_return_source_rise_proof(
                full,
                treads,
                *lower,
                *upper,
                Some(&key),
            ) else {
                continue;
            };
            let Some(place) = full_stair_placement(scope, c) else {
                continue;
            };
            let Some(sig) = full_stair_signature(&place) else {
                continue;
            };
            let upper_match = rows(
                &up["source_geometry_candidates"]["parallel_return_flight_candidates"],
            )
            .any(|other| {
                other["actual_full_return_stair_evidence"]["actual_source_stair_id"]
                    == full["actual_source_stair_id"]
                    && full_stair_placement(up, other)
                        .and_then(|p| full_stair_signature(&p))
                        .as_ref()
                        == Some(&sig)
            });
            if !upper_match || !seen.insert((full["actual_source_stair_id"].to_string(), sig)) {
                continue;
            }
            // Source geometry is real; materials/independent thickness are an
            // editable concept initial value, not a recovered construction section.
            let thickness = full["actual_nominal_board_thickness_mm"]
                .as_i64()
                .filter(|z| *z > 0)
                .unwrap_or(150);
            let finish = full["actual_nominal_finish_thickness_mm"]
                .as_i64()
                .filter(|z| *z >= 0)
                .unwrap_or(0);
            let assumed=SourceAssumption::new(SourceResolutionMode::AutonomousComplete,SourceAssumptionBasis::ArchitecturalNominalPrior,vec![full.clone(),lower_ref.clone(),(*upper_ref).clone()],
                format!("Source full flight/landing and named section rise bind nominal finished floors. Editable vertical board/landing {thickness} mm and finish {finish} mm; thickness/width construction, clearance and support not verified."));
            let tag = crate::agent_loop::hash(
                &serde_json::to_vec(&json!([scope["scope_id"], c["candidate_id"], lower])).unwrap(),
            );
            let name = format!("stair-{}", &tag[..10]);
            let ikey = format!("finished-{}", &tag[..12]);
            let interval = json!({"interval_key":ikey,"lower_level_key":scope["scope_id"],"upper_level_key":up["scope_id"],"lower_elevation_m":*lower as f64*0.001,"upper_elevation_m":*upper as f64*0.001,"basis":"actual_registered_full_stair_named_section_and_finished_datum_pairs","actual_lower_plan_title":lower_ref["actual_plan_title"],"actual_upper_plan_title":upper_ref["actual_plan_title"],"actual_lower_finished_datum":lower_ref,"actual_upper_finished_datum":upper_ref,"actual_section_evidence":section_rise,"actual_full_return_stair_evidence":full,"source_assumption":assumed,"measurement_verified":false});
            let select = json!({"kind":"stair","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":c["candidate_id"],"interval_key":ikey,"basis_note":"Actual full stair boundaries, R/T, ascent, named section and finished datum pairs. Adjustable nominal independent board/landing, finish/support and clearance unresolved.","controls":{"key":name,"group":format!("source-stair-{lower}"),"platform_candidate_index":0,"use_full_return_source_extent":true,"source_finished_level_key":key,"first_ascending_flight_index":full["first_ascending_flight_index"],"source_intervals_interpreted_as_risers":false,"intermediate_level_mm":lower+rise/2,"slab_vertical_thickness_mm":thickness,"finish_thickness_mm":finish,"structure_material":"nominal-stair-structure","finish_material":"nominal-stair-finish","nominal_rounding_tolerance_mm":0.5}});
            additions.push((*i, interval, select));
        }
    }
    for (i, interval, select) in additions {
        if evidence[i]["observed_source_family_selections"].is_null() {
            evidence[i]["observed_source_family_selections"] = json!([]);
        }
        if evidence[i]["actual_finished_interval_candidates"].is_null() {
            evidence[i]["actual_finished_interval_candidates"] = json!([]);
        }
        evidence[i]["observed_source_family_selections"]
            .as_array_mut()
            .unwrap()
            .push(select);
        evidence[i]["actual_finished_interval_candidates"]
            .as_array_mut()
            .unwrap()
            .push(interval.clone());
        evidence[i]["adjacent_source_interval_candidates"]
            .as_array_mut()
            .unwrap()
            .push(interval);
    }
}
fn prepare_selection(s: &Selection, scope: &mut Value) -> Result<(Value, Value)> {
    if s.basis_note.trim().is_empty() {
        return Err(bad("explicit adjustable source-family basis required"));
    }
    let mapping = scope["actual_nominal_mapping"].clone();
    if !mapping.is_object() {
        return Err(bad("no unique actual nominal source mapping"));
    }
    let mut controls = s.controls.clone();
    if !controls.is_object() {
        return Err(bad("typed family controls required"));
    }
    let candidates = &scope["source_geometry_candidates"];
    if s.kind == "stair" {
        let c = row(
            &candidates["parallel_return_flight_candidates"],
            "candidate_id",
            &s.candidate_id,
        )
        .ok_or_else(|| bad("actual return candidate absent"))?
        .clone();
        let index = controls["platform_candidate_index"]
            .as_u64()
            .ok_or_else(|| bad("explicit platform candidate selection required"))?;
        let full = controls["use_full_return_source_extent"] == true;
        let p = if full {
            if !rows(&scope["observed_source_family_selections"]).any(|r| {
                r["candidate_id"] == s.candidate_id
                    && r["interval_key"].as_str() == s.interval_key.as_deref()
                    && r["controls"] == s.controls
            }) {
                return Err(bad(
                    "full stair selection must be bound to actual autonomous source evidence",
                ));
            }
            full_stair_placement(scope, &c)
                .ok_or_else(|| bad("actual full stair placement absent"))?
        } else {
            rows(&scope["registered_candidate_placements"])
                .find(|x| {
                    x["return_candidate_id"] == s.candidate_id
                        && x["platform_candidate_index"] == index
                        && x["actual_far_edge_continuous"] == true
                })
                .ok_or_else(|| bad("selected source platform incomplete"))?
                .clone()
        };
        let key = s
            .interval_key
            .as_deref()
            .ok_or_else(|| bad("explicit nominal source interval selection required"))?;
        let interval = row(
            &scope["adjacent_source_interval_candidates"],
            "interval_key",
            key,
        )
        .ok_or_else(|| bad("selected source interval not present"))?
        .clone();
        controls["nominal_registration"] = mapping;
        controls["lower_level_mm"] = json!(mm(&interval["lower_elevation_m"])?);
        controls["upper_level_mm"] = json!(mm(&interval["upper_elevation_m"])?);
        controls["source_basis_note"] = json!(s.basis_note);
        let ctl: SwitchbackControls =
            serde_json::from_value(controls).map_err(|_| bad("invalid switchback controls"))?;
        let family = switchback_stair_recipe(&c, ctl)?;
        let selected = scope["selected_nominal_source_interval_candidates"]
            .as_array_mut()
            .expect("initialized source interval list");
        if !selected.contains(&interval) {
            selected.push(interval.clone());
        }
        let mut witness = json!({"key":family["key"],"candidate_id":s.candidate_id,"scope_id":s.scope_id,"source_review_sha256":scope["source_review_sha256"],"actual_structural_interval":interval,"actual_interval_basis":interval["basis"],"actual_annotated_stair_controls":if !s.controls["source_intervals_interpreted_as_risers"].as_bool().unwrap_or(true){c["actual_annotated_stair_controls"].clone()}else{Value::Null},"actual_registered_plan_corners":p,"nominal_selected_source_platform_bounds_mm":if full{c["actual_full_return_stair_evidence"]["actual_landing_bounds_mm"].clone()}else{c["platform_outline_candidates"][index as usize]["nominal_platform_region_xy_mm"].clone()},"actual_source_flight_plan_bounds_mm":{"run_spans_mm":if full{c["actual_full_return_stair_evidence"]["actual_full_flight_run_spans_mm"].clone()}else{c["run_spans_mm"].clone()},"cross_spans_mm":c["cross_spans_mm"]},"ascent_verified":false,"finished_elevations_verified":false,"nominal_selection_basis":s.basis_note});
        if full {
            witness["actual_full_return_stair_evidence"] =
                c["actual_full_return_stair_evidence"].clone();
        }
        Ok((family, witness))
    } else if s.kind == "railing" {
        let c = rows(&candidates["railing_path_candidates"])
            .chain(rows(&candidates["railing_strip_candidates"]))
            .find(|x| x["candidate_id"] == s.candidate_id)
            .ok_or_else(|| bad("actual source railing candidate absent"))?;
        if c["actual_guard_controls"]["state"]
            == "excluded_projection_or_non_accessible_source_role"
        {
            return Err(bad(
                "actual source railing projection or non-accessible roof exclusion",
            ));
        }
        let p = rows(&scope["registered_candidate_placements"])
            .find(|x| x["rail_candidate_id"] == s.candidate_id)
            .ok_or_else(|| bad("actual registered rail source path absent"))?;
        let tol = controls
            .get("nominal_rounding_tolerance_mm")
            .and_then(Value::as_f64)
            .unwrap_or(0.5);
        controls
            .as_object_mut()
            .unwrap()
            .remove("nominal_rounding_tolerance_mm");
        let c0: RailControls =
            serde_json::from_value(controls).map_err(|_| bad("invalid railing controls"))?;
        let z = c0.registered_origin_mm[2];
        let family = registered_railing_recipe(c, &mapping, c0, tol)?;
        Ok((
            family.clone(),
            json!({"key":family["key"],"scope_id":s.scope_id,"candidate_id":s.candidate_id,"source_review_sha256":scope["source_review_sha256"],"actual_registered_source_path_xy_mm":p["registered_nominal_path_xy_mm"],"declared_nominal_railing_datum_mm":z,"nominal_selection_basis":s.basis_note,"finished_elevations_verified":false,"rail_role_verified":false}),
        ))
    } else {
        Err(bad("source family kind must be stair or railing"))
    }
}

pub fn run_registered_source_family_request(raw: &[u8]) -> Result<Value> {
    let req: Request =
        serde_json::from_slice(raw).map_err(|_| bad("invalid registered source-family request"))?;
    if req.schema != "tomoai.dxf-source-family-registration-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
        || req.source_reviews.is_empty()
    {
        return Err(bad(
            "fresh registered source-family output and actual source reviews required",
        ));
    }
    let reg = read(&req.registration)?;
    if reg["schema"] != "tomoai.dxf-sheet-registration/1" {
        return Err(bad("actual sheet registration schema"));
    }
    let levels = req
        .level_table
        .as_ref()
        .map(read)
        .transpose()?
        .unwrap_or(Value::Null);
    if !levels.is_null()
        && (levels["schema"] != "tomoai.dxf-source-level-tables/1"
            || !rows(&reg["source_sheet_comparisons"]).any(|r| {
                r["source_id"] == levels["source_id"]
                    && r["source_sha256"] == levels["source_sha256"]
            }))
    {
        return Err(bad("level table not bound to actual registered source"));
    }
    let intervals = rows(&levels["consensus_interval_rows"])
        .filter(|r| r["state"] == "consistent_source_structural_interval")
        .cloned()
        .collect::<Vec<_>>();
    let mut evidence = Vec::new();
    let mut seen = BTreeSet::new();
    for pin in &req.source_reviews {
        let review = read(pin)?;
        if review["schema"] != "tomoai.dxf-stair-railing-source-review/1"
            || review["geometry_written"] != false
        {
            return Err(bad("actual source-only stair/rail review required"));
        }
        for scope in rows(&review["scope_results"]) {
            let mut matches = rows(&reg["source_sheet_comparisons"]).filter(|r| {
                r["source_id"] == review["source_id"]
                    && r["source_sha256"] == review["source_sha256"]
                    && r["inventory_sha256"] == review["inventory_sha256"]
                    && r["sheet_grid_candidate_id"] == scope["scope_id"]
            });
            let r = matches.next();
            if matches.next().is_some() {
                return Err(bad("ambiguous duplicate actual scope registration"));
            }
            if r.is_some_and(|r| r["grid_bounds_xy_m"] != scope["region_xy_m"]) {
                return Err(bad("actual source review scope bounds differ"));
            }
            if !seen.insert((
                review["source_id"].to_string(),
                scope["scope_id"].to_string(),
            )) {
                return Err(bad("duplicate source-family review scope"));
            }
            let mapping = r
                .map(|row| &row["comparison"]["nominal_mapping"])
                .unwrap_or(&Value::Null);
            let titles = r
                .map(|row| row["title_candidates"].clone())
                .unwrap_or_else(|| json!([]));
            let places = placements(scope, mapping);
            evidence.push(json!({"source_id":review["source_id"],"source_sha256":review["source_sha256"],"source_inventory_sha256":review["inventory_sha256"],"source_review_sha256":pin.sha256,"scope_id":scope["scope_id"],"actual_nominal_mapping":mapping,"actual_source_title_candidates":titles,"nominal_registration_state":if mapping.is_object(){"actual_nominal_mapping"}else{"unknown_no_unique_mapping"},"source_geometry_candidates":scope,"registered_candidate_placements":places,"structural_and_finished_table_candidates_separate":levels["consensus_level_rows"],"adjacent_source_interval_candidates":intervals,"matching_source_structural_interval_candidates":[],"selected_nominal_source_interval_candidates":[],"source_title_interval_binding_verified":false,"finished_floor_elevation_verified":false,"level_verified":false,"measurement_verified":false}));
        }
    }
    observed_family_selections(&mut evidence);
    if req.source_resolution_mode.permits_autonomous_draft() {
        if let Some(pin) = &req.source_datums {
            let datum = read(pin)?;
            if datum["schema"] != "tomoai.local-source-vertical-datum-reconciliation/1"
                || datum["actual_structural_table_sha256"]
                    != req
                        .level_table
                        .as_ref()
                        .map(|p| p.sha256.as_str())
                        .unwrap_or("")
                || datum["architectural_source_sha256"] != reg["reference_source_sha256"]
                || datum["architectural_inventory_sha256"] != reg["reference_inventory_sha256"]
            {
                return Err(bad("full stair finished datum source pin differs"));
            }
            observed_full_stair_selections(&mut evidence, &datum, &reg);
        }
    }

    let mut recipe = req.recipe_base;
    let mut stages = Vec::new();
    let mut rejected = Vec::new();
    if let Some(base) = &mut recipe {
        if base["schema"] != "tomoai.component-layout/2"
            || base["prototypes"].as_array().is_none_or(|x| !x.is_empty())
            || base["instances"].as_array().is_none_or(|x| !x.is_empty())
            || base.as_object().is_none_or(|b| {
                b.iter().any(|(k, v)| {
                    k.ends_with("_families") && v.as_array().is_some_and(|x| !x.is_empty())
                })
            })
        {
            return Err(bad(
                "source-only family recipe base may not contain pre-existing geometry",
            ));
        }
        let mut stairs = Vec::new();
        let mut rails = Vec::new();
        let mut keys = BTreeSet::new();
        for s in &req.selections {
            let result = evidence
                .iter_mut()
                .find(|e| e["source_id"] == s.source_id && e["scope_id"] == s.scope_id)
                .ok_or_else(|| bad("selected actual source scope unresolved"))
                .and_then(|scope| prepare_selection(s, scope));
            match result{
                Ok((family,w))=>{let k=family["key"].to_string();if !keys.insert(k){return Err(bad("duplicate source-family native key"));}if s.kind=="stair"{stairs.push(family);}else{rails.push(family);}stages.push(w);},
                Err(error)=>rejected.push(json!({"source_id":s.source_id,"scope_id":s.scope_id,"candidate_id":s.candidate_id,"kind":s.kind,"reason":error.message})),
            }
        }
        let obj = base.as_object_mut().expect("validated recipe base");
        if stairs.is_empty() {
            obj.remove("switchback_stair_families");
        } else {
            obj.insert("switchback_stair_families".into(), json!(stairs));
        }
        if rails.is_empty() {
            obj.remove("railing_families");
        } else {
            obj.insert("railing_families".into(), json!(rails));
        }
    } else if !req.selections.is_empty() {
        return Err(bad("family selections require explicit recipe base"));
    }
    let audit = json!({"schema":"tomoai.dxf-registered-source-family-evidence/1","registration_sha256":req.registration.sha256,"level_table_sha256":req.level_table.as_ref().map(|p|&p.sha256),"source_scope_evidence":evidence,"geometry_written":false,"measurement_verified":false,"physical_registration_verified":false,"provider_calls":0});
    fs::create_dir(&req.out).map_err(|_| bad("registered source-family output directory"))?;
    let pin = save(&req.out.join("source-evidence.json"), &audit)?;
    let mut recipe_pin = None;
    let mut binding_pin = None;
    if let Some(recipe) = recipe.filter(|_| !stages.is_empty()) {
        let rp = save(&req.out.join("source-stage-recipe.json"), &recipe)?;
        let binding = json!({"schema":"tomoai.dxf-registered-source-family-stage-binding/1","source_evidence_audit_sha256":pin,"source_recipe_sha256":rp,"stage_witnesses":stages,"unresolved_candidates":rejected,"assumptions":{"nominal_source_only":true,"vertical_and_role_interpretation_explicit_adjustable":true},"measurement_verified":false,"structural_verified":false,"project_write_authorized":false});
        binding_pin = Some(save(&req.out.join("source-stage-binding.json"), &binding)?);
        recipe_pin = Some(rp);
    }
    Ok(
        json!({"schema":"tomoai.dxf-registered-source-family-result/1","source_evidence_sha256":pin,"source_scope_count":audit["source_scope_evidence"].as_array().unwrap().len(),"source_recipe_sha256":recipe_pin,"source_binding_sha256":binding_pin,"explicit_accepted_family_count":stages.len(),"unresolved_selections":rejected,"geometry_written":false,"measurement_verified":false,"provider_calls":0}),
    )
}

/// Only an owning local host can bind real source review/registration pins.
/// Agent tool arguments carry IDs and adjustable controls, never file paths.
pub const TOOL: &str = "registered_source_families";
/// Exact one-use locally prepared artifact receipt. Constructed only by a
/// host-bound source MCP session, never from model-provided paths or digests.
pub(crate) struct PreparedSourceFamilyArtifacts {
    pub(crate) root: PathBuf,
    pub(crate) evidence_sha256: String,
    pub(crate) recipe_sha256: String,
    pub(crate) binding_sha256: String,
}
pub struct RegisteredSourceFamilySession {
    host_request: Value,
    root: PathBuf,
    audit: Value,
    audit_sha256: String,
    prepared: Option<PreparedSourceFamilyArtifacts>,
    next: u64,
}
impl RegisteredSourceFamilySession {
    pub fn open(host_request: &[u8]) -> Result<Self> {
        let request: Value =
            serde_json::from_slice(host_request).map_err(|_| bad("host source-family context"))?;
        if !request["recipe_base"].is_null() || rows(&request["selections"]).next().is_some() {
            return Err(bad("host must bind source evidence before agent choices"));
        }
        let root = PathBuf::from(
            request["out"]
                .as_str()
                .ok_or_else(|| bad("host source-family output"))?,
        );
        let receipt = run_registered_source_family_request(host_request)?;
        let pin = receipt["source_evidence_sha256"]
            .as_str()
            .ok_or_else(|| bad("host source-family pin"))?
            .to_owned();
        let audit = read(&Pin {
            path: root.join("source-evidence.json"),
            sha256: pin.clone(),
        })?;
        Ok(Self {
            host_request: request,
            root,
            audit,
            audit_sha256: pin,
            prepared: None,
            next: 0,
        })
    }
    /// Local execution adapter must consume these exact artifacts and preserve
    /// the source binding in the normal native family candidate. No Apply.
    pub fn take_prepared(&mut self) -> Option<PathBuf> {
        self.prepared.take().map(|p| p.root)
    }
    pub(crate) fn has_prepared(&self) -> bool {
        self.prepared.is_some()
    }
    pub(crate) fn take_prepared_pinned(&mut self) -> Option<PreparedSourceFamilyArtifacts> {
        self.prepared.take()
    }
    pub(crate) fn query(&mut self, a: &Value) -> Result<Value> {
        match a["operation"].as_str() {
            Some("catalog") => {
                if a.as_object().is_none_or(|o| {
                    o.keys()
                        .any(|k| !matches!(k.as_str(), "operation" | "offset" | "limit"))
                }) {
                    return Err(bad("catalog accepts only paging"));
                }
                let offset = a["offset"].as_u64().unwrap_or(0) as usize;
                let limit = a["limit"].as_u64().unwrap_or(16).clamp(1, 64) as usize;
                let scopes = self.audit["source_scope_evidence"]
                    .as_array()
                    .ok_or_else(|| bad("source family catalog"))?;
                let selected=scopes.iter().skip(offset).take(limit).map(|s|{let candidates=&s["source_geometry_candidates"];json!({"source_id":s["source_id"],"scope_id":s["scope_id"],"source_review_sha256":s["source_review_sha256"],"nominal_registration_state":s["nominal_registration_state"],"title_candidates":rows(&s["actual_source_title_candidates"]).map(|t|json!({"raw_text":t["raw_text"],"source":t["source"],"native_label_receipt_sha256":t["native_label_receipt_sha256"]})).collect::<Vec<_>>(),"observed_source_family_selections":s["observed_source_family_selections"],"stair_return_candidates":rows(&candidates["parallel_return_flight_candidates"]).map(|c|json!({"candidate_id":c["candidate_id"],"observed_parameters":c["planning_parameters"],"complete_platform_candidate_indices":rows(&c["platform_outline_candidates"]).enumerate().filter_map(|(i,p)|(p["actual_far_edge_continuous"]==true).then_some(i)).collect::<Vec<_>>()})).collect::<Vec<_>>(),"railing_candidates":rows(&candidates["railing_path_candidates"]).chain(rows(&candidates["railing_strip_candidates"])).map(|c|json!({"candidate_id":c["candidate_id"],"closed":c["closed"],"point_count":c["nominal_source_path_xyz_mm"].as_array().map(Vec::len)})).collect::<Vec<_>>(),"level_verified":false})}).collect::<Vec<_>>();
                let intervals=scopes.first().map(|s|rows(&s["adjacent_source_interval_candidates"]).map(|r|json!({"interval_key":r["interval_key"],"lower_level_key":r["lower_level_key"],"upper_level_key":r["upper_level_key"],"lower_elevation_m":r["lower_elevation_m"],"upper_elevation_m":r["upper_elevation_m"],"finished_floor_verified":false})).collect::<Vec<_>>()).unwrap_or_default();
                Ok(
                    json!({"schema":"tomoai.registered-source-family-catalog/1","source_evidence_sha256":self.audit_sha256,"total_scopes":scopes.len(),"offset":offset,"next_offset":if offset.saturating_add(selected.len())<scopes.len(){Some(offset+selected.len())}else{None},"scopes":selected,"actual_structural_interval_candidates":intervals,"measurement_verified":false,"geometry_written":false}),
                )
            }
            Some("inspect") => {
                if a.as_object().is_none_or(|o| {
                    o.keys()
                        .any(|k| !matches!(k.as_str(), "operation" | "source_id" | "scope_id"))
                }) {
                    return Err(bad("inspect accepts only actual source and scope IDs"));
                }
                let s = rows(&self.audit["source_scope_evidence"])
                    .find(|s| s["source_id"] == a["source_id"] && s["scope_id"] == a["scope_id"])
                    .ok_or_else(|| bad("actual source family scope not found"))?;
                Ok(
                    json!({"schema":"tomoai.registered-source-family-scope/1","source_evidence_sha256":self.audit_sha256,"actual_scope":s,"geometry_written":false}),
                )
            }
            Some("prepare") => {
                if a.as_object().is_none_or(|o| {
                    o.keys()
                        .any(|k| !matches!(k.as_str(), "operation" | "recipe_base" | "selections"))
                }) || !a["recipe_base"].is_object()
                    || !a["selections"].is_array()
                {
                    return Err(bad(
                        "explicit source-family selections and recipe base required",
                    ));
                }
                self.prepared = None;
                self.next += 1;
                let out = self.root.join(format!("prepared-{:06}", self.next));
                let mut request = self.host_request.clone();
                request["out"] = json!(out);
                request["recipe_base"] = a["recipe_base"].clone();
                request["selections"] = a["selections"].clone();
                let receipt = run_registered_source_family_request(
                    &serde_json::to_vec(&request)
                        .map_err(|_| bad("source-family request encoding"))?,
                )?;
                let recipe = if let Some(sha) = receipt["source_recipe_sha256"].as_str() {
                    let recipe = read(&Pin {
                        path: out.join("source-stage-recipe.json"),
                        sha256: sha.to_owned(),
                    })?;
                    let evidence = receipt["source_evidence_sha256"]
                        .as_str()
                        .ok_or_else(|| bad("prepared source evidence pin absent"))?
                        .to_owned();
                    let binding = receipt["source_binding_sha256"]
                        .as_str()
                        .ok_or_else(|| bad("prepared source binding pin absent"))?
                        .to_owned();
                    self.prepared = Some(PreparedSourceFamilyArtifacts {
                        root: out.clone(),
                        evidence_sha256: evidence,
                        recipe_sha256: sha.to_owned(),
                        binding_sha256: binding,
                    });
                    recipe
                } else {
                    Value::Null
                };
                Ok(
                    json!({"schema":"tomoai.registered-source-family-recipe/1","receipt":receipt,"typed_family_recipe":recipe,"native_draft_written":false,"project_write_authorized":false}),
                )
            }
            _ => Err(bad("choose catalog, inspect or prepare")),
        }
    }
}
pub fn tool_schema() -> Value {
    let int = json!({"type":"integer"});
    let positive = json!({"type":"integer","minimum":1});
    let text = json!({"type":"string"});
    let controls_stair = json!({"type":"object","additionalProperties":false,"properties":{"key":text,"group":text,"platform_candidate_index":{"type":"integer","minimum":0},"use_full_return_source_extent":{"type":"boolean","description":"Only a host-catalog bound actual full return source extent in autonomous mode."},"source_finished_level_key":{"type":"string"},"first_ascending_flight_index":{"enum":[0,1]},"source_intervals_interpreted_as_risers":{"type":"boolean","description":"True: legacy observed intervals are risers; false: require actual annotated 13R/12T-style terminal landing riser evidence and finished-floor section."},"intermediate_level_mm":{"anyOf":[int,{"type":"null"}]},"slab_vertical_thickness_mm":positive,"finish_thickness_mm":{"type":"integer","minimum":0},"structure_material":text,"finish_material":text,"nominal_rounding_tolerance_mm":{"type":"number","minimum":0,"maximum":0.5}},"required":["key","group","platform_candidate_index","first_ascending_flight_index","source_intervals_interpreted_as_risers","slab_vertical_thickness_mm","finish_thickness_mm","structure_material","finish_material","nominal_rounding_tolerance_mm"]});
    let controls_rail = json!({"type":"object","additionalProperties":false,"properties":{"key":text,"group":text,"source_path_interpreted_as_centerline":{"const":true},"registered_origin_mm":{"type":"array","items":int,"minItems":3,"maxItems":3,"description":"XY ignored; actual source registration supplies horizontal position. Z explicitly adjustable nominal datum."},"base_mm":int,"height_mm":positive,"max_post_spacing_mm":positive,"post_size_mm":positive,"handrail_width_mm":positive,"handrail_height_mm":positive,"post_material":text,"handrail_material":text,"edge_role":{"enum":["roof_edge","landing_edge","balcony_edge","other_edge"]},"infill":{"type":"object","description":"Existing rectangular_railing/1 infill controls; kind none/glass_panel/solid_panel/vertical_balusters."},"nominal_rounding_tolerance_mm":{"type":"number","minimum":0,"maximum":0.5}},"required":["key","group","source_path_interpreted_as_centerline","registered_origin_mm","base_mm","height_mm","max_post_spacing_mm","post_size_mm","handrail_width_mm","handrail_height_mm","post_material","handrail_material","edge_role","infill"]});
    json!({"type":"object","oneOf":[{"type":"object","additionalProperties":false,"properties":{"operation":{"const":"catalog"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":64}},"required":["operation"]},{"type":"object","additionalProperties":false,"properties":{"operation":{"const":"inspect"},"source_id":text,"scope_id":text},"required":["operation","source_id","scope_id"]},{"type":"object","additionalProperties":false,"properties":{"operation":{"const":"prepare"},"recipe_base":{"type":"object","description":"Actual analytic component-layout/2 base. Empty prototypes/instances and no pre-existing families; explicit_concept evidence, materials, building key and isolated destination."},"selections":{"type":"array","items":{"oneOf":[{"type":"object","additionalProperties":false,"properties":{"kind":{"const":"stair"},"source_id":text,"scope_id":text,"candidate_id":text,"interval_key":text,"basis_note":text,"controls":controls_stair},"required":["kind","source_id","scope_id","candidate_id","interval_key","basis_note","controls"]},{"type":"object","additionalProperties":false,"properties":{"kind":{"const":"railing"},"source_id":text,"scope_id":text,"candidate_id":text,"basis_note":text,"controls":controls_rail},"required":["kind","source_id","scope_id","candidate_id","basis_note","controls"]}]}}},"required":["operation","recipe_base","selections"]}]})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::LocalAgentMcp;
    use std::time::{Duration, Instant};
    fn rpc(host: &mut LocalAgentMcp, id: u32, method: &str, params: Value) -> Value {
        let q = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let raw = host
            .exchange(
                &serde_json::to_vec(&q).unwrap(),
                Instant::now() + Duration::from_secs(60),
            )
            .unwrap()
            .unwrap();
        serde_json::from_slice(&raw).unwrap()
    }
    fn init(host: &mut LocalAgentMcp) {
        assert!(rpc(host,1,"initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"actual-source-family-fixture","version":"1"}}))["result"].is_object());
        host.exchange(
            br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            Instant::now() + Duration::from_secs(60),
        )
        .unwrap();
    }
    fn prepare_generic_host(request: &[u8]) -> (LocalAgentMcp, Value) {
        let mut unbound = LocalAgentMcp::default();
        init(&mut unbound);
        assert!(
            !rows(&rpc(&mut unbound, 2, "tools/list", json!({}))["result"]["tools"])
                .any(|v| v["name"] == TOOL)
        );
        let session = RegisteredSourceFamilySession::open(request).unwrap();
        let mut host = LocalAgentMcp::with_registered_source_families(session);
        init(&mut host);
        assert!(
            rows(&rpc(&mut host, 2, "tools/list", json!({}))["result"]["tools"])
                .any(|v| v["name"] == TOOL && v["inputSchema"].is_object())
        );
        let call = |h: &mut LocalAgentMcp, id: u32, args: Value| {
            let r = rpc(h, id, "tools/call", json!({"name":TOOL,"arguments":args}));
            assert_eq!(r["result"]["isError"], false, "{r}");
            r["result"]["structuredContent"].clone()
        };
        let cat = call(&mut host, 3, json!({"operation":"catalog","limit":8}));
        let scope = rows(&cat["scopes"])
            .find(|s| {
                s["nominal_registration_state"] == "actual_nominal_mapping"
                    && rows(&s["railing_candidates"])
                        .any(|c| c["point_count"].as_u64().unwrap_or(0) > 2)
            })
            .unwrap();
        let id = rows(&scope["railing_candidates"])
            .find(|c| c["point_count"].as_u64().unwrap_or(0) > 2)
            .unwrap()["candidate_id"]
            .clone();
        let full = call(
            &mut host,
            4,
            json!({"operation":"inspect","source_id":scope["source_id"],"scope_id":scope["scope_id"]}),
        );
        let p = rows(&full["actual_scope"]["registered_candidate_placements"])
            .find(|p| p["rail_candidate_id"] == id)
            .unwrap();
        let res = call(
            &mut host,
            5,
            json!({"operation":"prepare","recipe_base":{"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"source-family-generic","evidence":{"kind":"explicit_concept"},"materials":[{"key":"steel","rgb":[100,100,100]}],"prototypes":[],"instances":[]},"selections":[{"kind":"railing","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":id,"basis_note":"Generic explicit adjustable guard centerline, no verified height or level.","controls":{"key":"guard","group":"floor","source_path_interpreted_as_centerline":true,"registered_origin_mm":[0,0,0],"base_mm":0,"height_mm":1000,"max_post_spacing_mm":1000,"post_size_mm":60,"handrail_width_mm":60,"handrail_height_mm":40,"post_material":"steel","handrail_material":"steel","edge_role":"other_edge","infill":{"kind":"none"}}}]}),
        );
        assert_eq!(res["receipt"]["explicit_accepted_family_count"], 1);
        assert_eq!(res["native_draft_written"], false);
        let rail = &res["typed_family_recipe"]["railing_families"][0];
        let origin = &rail["occurrences"][0]["origin_mm"];
        for (p, q) in rows(&p["registered_nominal_path_xy_mm"]).zip(rows(&rail["path_xy_mm"])) {
            for axis in 0..2 {
                assert!(
                    (p[axis].as_f64().unwrap()
                        - q[axis].as_f64().unwrap()
                        - origin[axis].as_f64().unwrap())
                    .abs()
                        <= 0.5
                );
            }
        }
        (host, res)
    }
    #[test]
    #[ignore = "actual local native-derived generic source review and sheet registration required"]
    fn actual_registered_source_family_mcp_host() {
        let pin = std::env::var_os("TOMOAI_A5_REGISTERED_GENERIC_HOST_REQUEST")
            .expect("actual generic host request");
        let (mut host, res) = prepare_generic_host(&fs::read(pin).unwrap());
        let local = host.take_registered_source_family_artifacts().unwrap();
        assert!(host.take_registered_source_family_artifacts().is_none());
        assert_eq!(
            digest_file(&local.join("source-stage-recipe.json"), 512 * 1024 * 1024).unwrap(),
            res["receipt"]["source_recipe_sha256"].as_str().unwrap()
        );
        assert_eq!(
            digest_file(&local.join("source-stage-binding.json"), 512 * 1024 * 1024).unwrap(),
            res["receipt"]["source_binding_sha256"].as_str().unwrap()
        );
    }
    #[test]
    #[ignore = "actual native carrier and generic source-registered fixture required"]
    fn actual_registered_source_family_mcp_native_handoff() {
        use crate::dxf_source_family_execute::{
            execute_registered_source_family_stage, SourceFamilyStageHost,
        };
        let input = std::env::var_os("TOMOAI_A5_REGISTERED_GENERIC_HOST_REQUEST")
            .expect("actual pinned generic source request");
        let root = PathBuf::from(
            std::env::var_os("TOMOAI_A5_REGISTERED_HANDOFF_OUT").expect("fresh native proof root"),
        );
        let native = PathBuf::from(
            std::env::var_os("TOMOAI_A5_REGISTERED_HANDOFF_NATIVE").expect("actual native carrier"),
        );
        let pin = std::env::var("TOMOAI_A5_REGISTERED_HANDOFF_NATIVE_SHA256").expect("native pin");
        fs::create_dir(&root).unwrap();
        let mut req: Value = serde_json::from_slice(&fs::read(input).unwrap()).unwrap();
        req["out"] = json!(root.join("source-mcp-session"));
        let (mut mcp, prepared) = prepare_generic_host(&serde_json::to_vec(&req).unwrap());
        let out = root.join("isolated-family-stage");
        let pending = execute_registered_source_family_stage(
            &mut mcp,
            &SourceFamilyStageHost {
                native: &native,
                native_sha256: &pin,
                out: &out,
                isolated_draft_approved: false,
            },
        )
        .unwrap();
        assert_eq!(pending["state"], "awaiting_isolated_draft_approval");
        assert_eq!(pending["native_geometry_written"], false);
        assert_eq!(pending["apply_performed"], false);
        assert!(!out.exists());
        let result = execute_registered_source_family_stage(
            &mut mcp,
            &SourceFamilyStageHost {
                native: &native,
                native_sha256: &pin,
                out: &out,
                isolated_draft_approved: true,
            },
        )
        .unwrap();
        assert_eq!(
            result["state"],
            "isolated_native_source_family_stage_verified"
        );
        assert_eq!(
            result["source_recipe_sha256"],
            prepared["receipt"]["source_recipe_sha256"]
        );
        assert_eq!(
            result["source_binding_sha256"],
            prepared["receipt"]["source_binding_sha256"]
        );
        assert_eq!(result["apply_performed"], false);
        assert_eq!(result["native_geometry_written"], true);
        assert_eq!(result["accepted_logical_component_count"], 1);
        let cp = PathBuf::from(result["checkpoint_path"].as_str().unwrap());
        let draft = PathBuf::from(result["component_draft_path"].as_str().unwrap());
        assert_eq!(
            digest_file(&cp, 512 * 1024 * 1024).unwrap(),
            result["checkpoint_sha256"].as_str().unwrap()
        );
        assert_eq!(
            digest_file(&draft, 512 * 1024 * 1024).unwrap(),
            result["component_draft_sha256"].as_str().unwrap()
        );
        let stage: Value = serde_json::from_slice(&fs::read(draft).unwrap()).unwrap();
        assert_eq!(stage["schema"], "tomoai.dxf-component-draft/1");
        assert_eq!(
            stage["native_result"]["native_document"]["native_graph_verified"],
            true
        );
        assert_eq!(
            stage["accepted_component_candidates"][0]["class"],
            "railing"
        );
        assert_eq!(
            stage["accepted_component_candidates"][0]["native_binding_verified"],
            true
        );
        assert!(
            stage["accepted_component_candidates"][0]["native_occurrences"]
                .as_array()
                .unwrap()
                .len()
                > 1
        );
        assert_eq!(
            stage["source_collection_sha256"],
            result["source_evidence_sha256"]
        );
        assert!(execute_registered_source_family_stage(
            &mut mcp,
            &SourceFamilyStageHost {
                native: &native,
                native_sha256: &pin,
                out: &root.join("repeat"),
                isolated_draft_approved: true
            }
        )
        .is_err());
        assert!(!root.join("repeat").exists());
        fs::write(
            root.join("handoff-result.json"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
    #[test]
    #[ignore = "actual native-derived generic staircase, schedule and registration required"]
    fn actual_registered_stair_only_native_handoff() {
        use crate::dxf_source_family_execute::{
            execute_registered_source_family_stage, SourceFamilyStageHost,
        };
        let input = PathBuf::from(std::env::var_os("TOMOAI_A5_STAIR_ONLY_SOURCE_ROOT").unwrap());
        let root = PathBuf::from(std::env::var_os("TOMOAI_A5_STAIR_ONLY_OUT").unwrap());
        let native =
            PathBuf::from(std::env::var_os("TOMOAI_A5_REGISTERED_HANDOFF_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_A5_REGISTERED_HANDOFF_NATIVE_SHA256").unwrap();
        let source = input.join("source.dxf");
        let inventory = input.join("inventory-anchor/semantic-inventory.json");
        let digest = |p: &Path| digest_file(p, 512 * 1024 * 1024).unwrap();
        let source_pin = digest(&source);
        fs::create_dir(&root).unwrap();
        let table_dir = root.join("actual-levels");
        let table = crate::dxf_level_tables::run_level_table_request(&serde_json::to_vec(&json!({
            "schema":"tomoai.dxf-source-level-table-request/1","native":native,
            "native_sha256":pin,"out":table_dir,
            "source":{"source_id":"generic-stair-only","drawing":source,"source_sha256":source_pin,
            "inventory":inventory,"inventory_sha256":digest(&inventory),"unit_assumption":null}
        })).unwrap()).unwrap();
        let interval = rows(&table["consensus_interval_rows"])
            .find(|i| {
                i["state"] == "consistent_source_structural_interval"
                    && i["actual_source_interval_rows"][0]["height_column_evidence"]["state"]
                        == "agrees_with_adjacent_datums"
            })
            .expect("actual consistent structural source interval");
        let mut req: Value =
            serde_json::from_slice(&fs::read(input.join("host-request.json")).unwrap()).unwrap();
        let levels = table_dir.join("level-tables.json");
        req["level_table"] = json!({"path":levels,"sha256":digest(&levels)});
        req["out"] = json!(root.join("mcp-session"));
        let session =
            RegisteredSourceFamilySession::open(&serde_json::to_vec(&req).unwrap()).unwrap();
        let mut host = LocalAgentMcp::with_registered_source_families(session);
        init(&mut host);
        let call = |h: &mut LocalAgentMcp, id, arguments| {
            let reply = rpc(
                h,
                id,
                "tools/call",
                json!({"name":TOOL,"arguments":arguments}),
            );
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            reply["result"]["structuredContent"].clone()
        };
        let catalog = call(&mut host, 3, json!({"operation":"catalog","limit":8}));
        let scope = rows(&catalog["scopes"])
            .find(|s| {
                s["nominal_registration_state"] == "actual_nominal_mapping"
                    && rows(&s["stair_return_candidates"]).any(|c| {
                        rows(&c["complete_platform_candidate_indices"])
                            .next()
                            .is_some()
                    })
            })
            .unwrap();
        assert!(
            rows(&scope["railing_candidates"]).next().is_some(),
            "negative family selection must have real alternatives"
        );
        let candidate = rows(&scope["stair_return_candidates"])
            .find(|c| {
                rows(&c["complete_platform_candidate_indices"])
                    .next()
                    .is_some()
            })
            .unwrap();
        let platform_index = &candidate["complete_platform_candidate_indices"][0];
        let inspected = call(
            &mut host,
            4,
            json!({"operation":"inspect","source_id":scope["source_id"],"scope_id":scope["scope_id"]}),
        );
        let placement = rows(&inspected["actual_scope"]["registered_candidate_placements"])
            .find(|p| {
                p["return_candidate_id"] == candidate["candidate_id"]
                    && p["platform_candidate_index"] == *platform_index
            })
            .unwrap();
        assert_eq!(placement["actual_far_edge_continuous"], true);
        let prepared = call(
            &mut host,
            5,
            json!({"operation":"prepare",
            "recipe_base":{"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"source-stair-only-generic","evidence":{"kind":"explicit_concept"},"materials":[{"key":"concrete","rgb":[145,145,145]}],"prototypes":[],"instances":[]},
            "selections":[{"kind":"stair","source_id":scope["source_id"],"scope_id":scope["scope_id"],"candidate_id":candidate["candidate_id"],"interval_key":interval["interval_key"],
                "basis_note":"Explicit generic adjustable ascent and structural interval, not verified finished elevations.",
                "controls":{"key":"return-stair","group":"lower-floor","platform_candidate_index":platform_index,"first_ascending_flight_index":0,"source_intervals_interpreted_as_risers":true,"intermediate_level_mm":null,"slab_vertical_thickness_mm":150,"finish_thickness_mm":0,"structure_material":"concrete","finish_material":"concrete","nominal_rounding_tolerance_mm":0.5}
            }]}),
        );
        assert_eq!(
            prepared["receipt"]["explicit_accepted_family_count"], 1,
            "{prepared}"
        );
        assert!(prepared["typed_family_recipe"]
            .get("railing_families")
            .is_none());
        let family = &prepared["typed_family_recipe"]["switchback_stair_families"][0];
        let rise: i64 = rows(&family["flights"])
            .map(|f| f["rise_mm"].as_i64().unwrap())
            .sum();
        assert_eq!(
            rise,
            mm(&interval["upper_elevation_m"]).unwrap()
                - mm(&interval["lower_elevation_m"]).unwrap()
        );
        for (flight, pitch) in
            rows(&family["flights"]).zip(rows(&candidate["observed_parameters"]["tread_depths_mm"]))
        {
            assert_eq!(flight["tread_depth_mm"], *pitch);
        }
        let out = root.join("isolated-native-stage");
        let execute = |host: &mut LocalAgentMcp, approved| {
            execute_registered_source_family_stage(
                host,
                &SourceFamilyStageHost {
                    native: &native,
                    native_sha256: &pin,
                    out: &out,
                    isolated_draft_approved: approved,
                },
            )
        };
        assert_eq!(
            execute(&mut host, false).unwrap()["state"],
            "awaiting_isolated_draft_approval"
        );
        assert!(!out.exists());
        let result = execute(&mut host, true).unwrap();
        assert_eq!(
            result["state"],
            "isolated_native_source_family_stage_verified"
        );
        assert_eq!(result["apply_performed"], false);
        assert_eq!(
            result["source_recipe_sha256"],
            prepared["receipt"]["source_recipe_sha256"]
        );
        let draft = PathBuf::from(result["component_draft_path"].as_str().unwrap());
        assert_eq!(
            digest(&draft),
            result["component_draft_sha256"].as_str().unwrap()
        );
        let stage: Value = serde_json::from_slice(&fs::read(&draft).unwrap()).unwrap();
        assert_eq!(
            stage["accepted_component_candidates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let stair = &stage["accepted_component_candidates"][0];
        assert_eq!(stair["class"], "stair");
        assert_eq!(stair["native_binding_verified"], true);
        assert!(rows(&stair["native_occurrences"]).count() >= 3);
        assert!(rows(&stair["source_segment_references"]).count() >= 3);
        assert_eq!(
            stage["native_result"]["native_document"]["native_graph_verified"],
            true
        );
        assert_eq!(digest(&source), source_pin);
        fs::write(
            root.join("handoff-result.json"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
}
