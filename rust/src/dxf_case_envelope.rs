//! Produce explicit per-source-plan envelope stages using actual architectural
//! finished levels and next structural datum. No guessed storey heights.
use crate::{
    dxf_sheet_registration::InventoryPin,
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    registration: PathBuf,
    registration_sha256: String,
    source_datums: PathBuf,
    source_datums_sha256: String,
    structural_level_table: PathBuf,
    structural_level_table_sha256: String,
    inventories: Vec<InventoryPin>,
    out: PathBuf,
    #[serde(default)]
    include_levels: BTreeSet<String>,
    #[serde(default)]
    support_component_receipts: Vec<Value>,
    #[serde(default)]
    adjustable_window_sill_concept_mm: Option<i64>,
    #[serde(default)]
    source_resolution_mode: crate::source_resolution_policy::SourceResolutionMode,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn read(p: &Path, pin: &str) -> Result<Value> {
    if !p.is_absolute() || digest_file(p, u64::MAX)? != pin {
        return Err(bad("envelope source receipt pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("envelope source receipt read"))?)
        .map_err(|_| bad("envelope source JSON"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(
        p,
        serde_json::to_vec(v).map_err(|_| bad("envelope plan encoding"))?,
    )
    .map_err(|_| bad("envelope plan write"))
}
// Grid navigation keeps all nearby title-like text, including an origin
// annotation inside the plan. It is not necessarily the name of a sheet.
fn main_plan_title_role(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let plan = text.contains("平面") || lower.contains("plan");
    let explicit_plan_title =
        text.contains("平面图") || lower.contains("floor plan") || lower.contains("roof plan");
    plan && !["楼梯", "大样", "详图", "剖面", "立面"]
        .iter()
        .any(|s| text.contains(s))
        && !["stair", "detail", "section", "elevation"]
            .iter()
            .any(|s| lower.contains(s))
        && (explicit_plan_title || !(text.contains("原点") || lower.contains("origin")))
}
fn main_plan_title(text: &str, key: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if !main_plan_title_role(text) {
        return false;
    }
    if key.starts_with("floor_")
        && (text.contains("负") || text.contains("地下") || lower.contains("basement"))
    {
        return false;
    }
    // A roof plan is a distinct real source role even when its title omits
    // the storey suffix. It must not be built as an ordinary floor envelope.
    if key == "roof"
        && !text.contains("机房")
        && !lower.contains("machine room")
        && (text.contains("屋面") || text.contains("屋顶") || lower.contains("roof plan"))
    {
        return true;
    }
    crate::dxf_case_input::actual_plan_title_matches(text, key)
}
pub(crate) fn primary_main_plan_title<'a>(scope: &'a Value, key: &str) -> Option<&'a Value> {
    let mut titles: Vec<_> = scope["title_candidates"]
        .as_array()?
        .iter()
        .filter(|t| main_plan_title_role(t["raw_text"].as_str().unwrap_or("")))
        .filter_map(|t| {
            Some((
                t["distance_to_grid_bounds_m"]
                    .as_f64()
                    .filter(|d| d.is_finite() && *d >= 0.)?,
                t,
            ))
        })
        .collect();
    titles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (distance, title) = *titles.first()?;
    // Two equally near actual plan titles that disagree about the floor
    // cannot silently become one plan. Ignore only non-plan annotations.
    titles
        .iter()
        .take_while(|(d, _)| (*d - distance).abs() <= 1e-7)
        .all(|(_, t)| main_plan_title(t["raw_text"].as_str().unwrap_or(""), key))
        .then_some(title)
}
fn title_locator(title: &Value) -> String {
    json!([
        title["source"],
        title["occurrence_path"],
        title["native_label_receipt_sha256"],
        title["raw_text"]
    ])
    .to_string()
}
fn scope_frame_same(a: &Value, b: &Value, tolerance_m: f64) -> bool {
    let a = &a["comparison"]["nominal_mapping"];
    let b = &b["comparison"]["nominal_mapping"];
    a["linear_matrix"] == b["linear_matrix"]
        && a["translation_m"]
            .as_array()
            .zip(b["translation_m"].as_array())
            .is_some_and(|(x, y)| {
                x.len() == 2
                    && y.len() == 2
                    && x.iter().zip(y).all(|(x, y)| {
                        x.as_f64()
                            .zip(y.as_f64())
                            .is_some_and(|(x, y)| (x - y).abs() <= tolerance_m)
                    })
            })
}
fn title_projection(scope: &Value, title: &Value) -> Option<[f64; 2]> {
    let m = &scope["comparison"]["nominal_mapping"];
    let mat = serde_json::from_value::<[[f64; 2]; 2]>(m["linear_matrix"].clone()).ok()?;
    let tr = serde_json::from_value::<[f64; 2]>(m["translation_m"].clone()).ok()?;
    let a = serde_json::from_value::<[f64; 2]>(title["anchor_xy_m"].clone()).ok()?;
    let p = std::array::from_fn(|i| mat[i][0] * a[0] + mat[i][1] * a[1] + tr[i]);
    p.iter().all(|v| v.is_finite()).then_some(p)
}
fn primary_authored_chart_title(scope: &Value) -> Option<&Value> {
    let mut titles = scope["title_candidates"]
        .as_array()?
        .iter()
        .filter(|t| {
            let text = t["raw_text"].as_str().unwrap_or("").trim();
            let lower = text.to_ascii_lowercase();
            main_plan_title_role(text)
                && (text.ends_with("平面图")
                    || text.ends_with("平面布置图")
                    || lower.ends_with("floor plan")
                    || lower.ends_with("roof plan"))
        })
        .filter_map(|t| Some((t["distance_to_grid_bounds_m"].as_f64()?, t)))
        .collect::<Vec<_>>();
    titles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (distance, title) = *titles.first()?;
    (!titles
        .iter()
        .skip(1)
        .any(|(d, t)| (*d - distance).abs() <= 1e-7 && title_locator(t) != title_locator(title)))
    .then_some(title)
}
/// Compare the same authored title under competing real axis mappings to an
/// independently anchored title band in the same source drawing. This does
/// not infer a new affine matrix or use an absolute title position.
fn authored_title_band_scope<'a>(
    scopes: &[&'a Value],
    reg: &Value,
    key: &str,
) -> Option<(Vec<&'a Value>, Value)> {
    use std::collections::BTreeMap;
    let target = *scopes.first()?;
    let target_title = primary_main_plan_title(target, key)?;
    let target_id = title_locator(target_title);
    if scopes
        .iter()
        .any(|s| primary_main_plan_title(s, key).is_none_or(|t| title_locator(t) != target_id))
    {
        return None;
    }
    let tol = reg["axis_match_tolerance_mm"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.)?
        * 0.001;
    let mut groups = BTreeMap::<String, Vec<(&Value, &Value)>>::new();
    for scope in reg["source_sheet_comparisons"].as_array()? {
        if scope["source_id"] != target["source_id"]
            || scope["source_sha256"] != target["source_sha256"]
            || scope["inventory_sha256"] != target["inventory_sha256"]
            || !scope["comparison"]["nominal_mapping"].is_object()
            || scope["comparison"]["best_distinct_axis_match_count"]
                .as_u64()
                .unwrap_or(0)
                == 0
        {
            continue;
        }
        let Some(title) = primary_authored_chart_title(scope) else {
            continue;
        };
        let id = title_locator(title);
        if id != target_id {
            groups.entry(id).or_default().push((scope, title));
        }
    }
    let mut anchors = vec![];
    let mut points = vec![];
    let mut chart_scale = f64::INFINITY;
    for group in groups.values() {
        let Some((first, _)) = group.first() else {
            continue;
        };
        let best = group.iter().max_by_key(|(s, _)| {
            s["comparison"]["best_distinct_axis_match_count"]
                .as_u64()
                .unwrap_or(0)
        })?;
        // Do not use a disputed transform as an independent band exemplar.
        if !group.iter().all(|(s, _)| scope_frame_same(first, s, tol)) {
            continue;
        }
        let (scope, title) = *best;
        let Some(point) = title_projection(scope, title) else {
            continue;
        };
        let Ok(b) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()) else {
            continue;
        };
        let scale = (b[2] - b[0]).min(b[3] - b[1]);
        if scale <= 0. || !scale.is_finite() {
            continue;
        }
        chart_scale = chart_scale.min(scale);
        points.push(point);
        anchors.push(json!({"actual_scope_id":scope["sheet_grid_candidate_id"],"actual_title":title,"actual_nominal_mapping":scope["comparison"]["nominal_mapping"],"nominal_title_anchor_m":point,"actual_grid_bounds_xy_m":b}));
    }
    if points.len() < 3 {
        return None;
    }
    let lo: [f64; 2] =
        std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min));
    let hi: [f64; 2] = std::array::from_fn(|i| {
        points
            .iter()
            .map(|p| p[i])
            .fold(f64::NEG_INFINITY, f64::max)
    });
    let spread: [f64; 2] = std::array::from_fn(|i| (hi[i] - lo[i]).max(tol));
    // Only a spatially coherent title arrangement is evidence for a band.
    if spread.iter().any(|v| *v >= chart_scale * 0.5) {
        return None;
    }
    let mut selected = vec![];
    let mut projections = vec![];
    for scope in scopes {
        let title = primary_main_plan_title(scope, key)?;
        let point = title_projection(scope, title)?;
        let inside = scope["comparison"]["best_distinct_axis_match_count"]
            .as_u64()
            .unwrap_or(0)
            > 0
            && (0..2).all(|i| point[i] >= lo[i] - spread[i] && point[i] <= hi[i] + spread[i]);
        projections.push(json!({"actual_scope_id":scope["sheet_grid_candidate_id"],"actual_title":title,"actual_nominal_mapping":scope["comparison"]["nominal_mapping"],"nominal_title_anchor_m":point,"within_observed_title_band":inside}));
        if inside {
            selected.push(*scope);
        }
    }
    let chosen = *selected.first()?;
    if selected.iter().any(|s| !scope_frame_same(chosen, s, tol)) {
        return None;
    }
    Some((
        selected,
        json!({"basis":"same_source_independent_authored_plan_title_band","actual_independent_title_anchors":anchors,"nominal_observed_band_min_m":lo,"nominal_observed_band_max_m":hi,"observed_spread_margin_m":spread,"actual_candidate_title_projections":projections,"measurement_verified":false,"physical_registration_verified":false}),
    ))
}

/// A perimeter-label stub can prove a nominal axis transform without
/// representing the main plan's finite model extent. Prefer the one actual
/// connected grid only when its title, frame, and axis match are the same and
/// its finite span is larger (no arbitrary sheet padding or union).
fn same_frame_connected_model_grid<'a>(scopes: &[&'a Value], key: &str) -> Option<&'a Value> {
    let model = scopes
        .iter()
        .copied()
        .filter(|s| s["source_grid_extent_basis"] == "connected_drawn_axes")
        .collect::<Vec<_>>();
    let [model] = model.as_slice() else {
        return None;
    };
    let title = primary_main_plan_title(model, key)?;
    let bounds = |s: &Value| -> Option<[f64; 4]> {
        serde_json::from_value(s["grid_bounds_xy_m"].clone()).ok()
    };
    let [x0, y0, x1, y1] = bounds(model)?;
    let count = model["comparison"]["best_distinct_axis_match_count"].as_u64()?;
    let others = scopes
        .iter()
        .copied()
        .filter(|s| *s != *model)
        .collect::<Vec<_>>();
    if others.is_empty() {
        return None;
    }
    others
        .iter()
        .all(|s| {
            let Some([a, b, c, d]) = bounds(s) else {
                return false;
            };
            s["source_grid_extent_basis"] == "opposed_labelled_perimeter_axis_stubs"
                && s["source_id"] == model["source_id"]
                && s["source_sha256"] == model["source_sha256"]
                && s["inventory_sha256"] == model["inventory_sha256"]
                && primary_main_plan_title(s, key)
                    .is_some_and(|t| title_locator(t) == title_locator(title))
                && scope_frame_same(model, s, 0.001)
                && s["comparison"]["best_distinct_axis_match_count"].as_u64() == Some(count)
                && x1 - x0 >= c - a - 0.001
                && y1 - y0 >= d - b - 0.001
                && (x1 - x0 > c - a + 0.001 || y1 - y0 > d - b + 0.001)
        })
        .then_some(*model)
}

pub(crate) fn autonomous_envelope_scope<'a>(
    scopes: &[&'a Value],
    reg: &Value,
    key: &str,
) -> Option<&'a Value> {
    if let [s] = scopes {
        return Some(*s);
    }
    if let Some(model) = same_frame_connected_model_grid(scopes, key) {
        return Some(model);
    }
    if key == "floor_1" {
        let first = scopes
            .iter()
            .filter(|s| s["sheet_grid_candidate_id"] == reg["reference_scope_id"])
            .copied()
            .collect::<Vec<_>>();
        if let [s] = first.as_slice() {
            return Some(*s);
        }
    }
    let title_band = authored_title_band_scope(scopes, reg, key);
    let scopes = title_band
        .as_ref()
        .map(|(s, _)| s.as_slice())
        .unwrap_or(scopes);
    let initial = *scopes.first()?;
    let title = primary_main_plan_title(initial, key)?;
    let map = &initial["comparison"]["nominal_mapping"];
    let same_frame = |scope: &Value| {
        let m = &scope["comparison"]["nominal_mapping"];
        let translations = m["translation_m"]
            .as_array()
            .zip(map["translation_m"].as_array());
        primary_main_plan_title(scope, key).is_some_and(|t| {
            t["source"] == title["source"]
                && t["occurrence_path"] == title["occurrence_path"]
                && t["native_label_receipt_sha256"] == title["native_label_receipt_sha256"]
        }) && m["linear_matrix"] == map["linear_matrix"]
            && translations.is_some_and(|(a, b)| {
                a.len() == 2
                    && b.len() == 2
                    && a.iter().zip(b).all(|(x, y)| {
                        x.as_f64()
                            .zip(y.as_f64())
                            .is_some_and(|(x, y)| (x - y).abs() <= 0.001)
                    })
            })
    };
    if !scopes.iter().all(|s| same_frame(s)) {
        return None;
    }
    let mut ranked = scopes
        .iter()
        .filter_map(|s| {
            Some((
                s["comparison"]["best_distinct_axis_match_count"].as_u64()?,
                primary_main_plan_title(s, key)?["distance_to_grid_bounds_m"].as_f64()?,
                *s,
            ))
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.total_cmp(&b.1)));
    let (count, distance, scope) = *ranked.first()?;
    (!ranked
        .iter()
        .skip(1)
        .any(|r| r.0 == count && (r.1 - distance).abs() <= 1e-7))
    .then_some(scope)
}
pub fn run_envelope_plan_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("envelope plan JSON"))?,
    )
    .map_err(|_| bad("envelope plan fields"))?;
    if req.schema != "tomoai.dxf-case-envelope-plan-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
    {
        return Err(bad("fresh envelope plan output required"));
    }
    let reg = read(&req.registration, &req.registration_sha256)?;
    let datum = read(&req.source_datums, &req.source_datums_sha256)?;
    let table = read(
        &req.structural_level_table,
        &req.structural_level_table_sha256,
    )?;
    let arch = req
        .inventories
        .iter()
        .find(|i| i.source_id == "architectural")
        .ok_or_else(|| bad("architectural source inventory required"))?;
    if reg["schema"] != "tomoai.dxf-sheet-registration/1"
        || datum["schema"] != "tomoai.local-source-vertical-datum-reconciliation/1"
        || datum["actual_structural_table_sha256"] != req.structural_level_table_sha256
        || datum["architectural_inventory_sha256"] != arch.inventory_sha256
        || datum["architectural_source_sha256"] != arch.source_sha256
        || table["source_sha256"] != datum["structural_source_sha256"]
        || table["inventory_sha256"] != datum["structural_inventory_sha256"]
    {
        return Err(bad(
            "same actual source datum and registration evidence required",
        ));
    }
    fs::create_dir(&req.out).map_err(|_| bad("new envelope plan directory"))?;
    let mut decisions = Vec::new();
    let mut count = 0usize;
    for z in datum["paired_architectural_structural_datums"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(key) = z["level_key"].as_str() else {
            continue;
        };
        if !req.include_levels.is_empty() && !req.include_levels.contains(key) {
            continue;
        }
        let mut decision =
            json!({"level_key":key,"actual_architectural_datum":z,"state":"unresolved"});
        let regional = req.source_resolution_mode.permits_autonomous_draft()
            && z["actual_source_roof_local_domains"]
                .as_array()
                .is_some_and(|v| !v.is_empty());
        let direct_finished = req.source_resolution_mode.permits_autonomous_draft()
            && (z["upper_structural_level_key"].is_string() || regional);
        if z["state"] != "nominal_source_datum_pair"
            && !(direct_finished && z["state"] == "nominal_source_owner_finished_datum")
        {
            decisions.push(decision);
            continue;
        }
        let Some(ffl) = z["architectural_elevation_mm"].as_i64() else {
            decisions.push(decision);
            continue;
        };
        let scopes = reg["source_sheet_comparisons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| {
                s["source_id"] == arch.source_id
                    && s["source_sha256"] == arch.source_sha256
                    && s["inventory_sha256"] == arch.inventory_sha256
                    && s["comparison"]["nominal_mapping"].is_object()
                    && primary_main_plan_title(s, key).is_some()
            })
            .collect::<Vec<_>>();
        let intervals = table["consensus_interval_rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                r["interval_key"] == key && r["state"] == "consistent_source_structural_interval"
            })
            .collect::<Vec<_>>();
        decision["candidate_scope_count"] = json!(scopes.len());
        decision["actual_structural_interval_count"] = json!(intervals.len());
        if key == "roof" {
            // Roof usability, parapets, stair/plant enclosures and local
            // roof heights require their own source-bound scope. A roof
            // datum and a title alone are not an ordinary wall storey.
            decision["unresolved_reason"] = json!("roof_requires_separate_source_enclosure_role");
            if let [scope] = scopes.as_slice() {
                decision["actual_primary_plan_title"] =
                    primary_main_plan_title(scope, key).unwrap().clone();
            }
            decisions.push(decision);
            continue;
        }
        let inferred = req.source_resolution_mode.permits_autonomous_draft()
            && z["basis"] == "repeated_ordered_owner_anchored_plan_datum_inference";
        let scope = if direct_finished {
            let exact = scopes
                .iter()
                .filter(|s| s["sheet_grid_candidate_id"] == z["actual_architectural_scope_id"])
                .copied()
                .collect::<Vec<_>>();
            if let [s] = exact.as_slice() {
                Some(*s)
            } else {
                None
            }
        } else if req.source_resolution_mode.permits_autonomous_draft() {
            autonomous_envelope_scope(&scopes, &reg, key)
        } else if let [s] = scopes.as_slice() {
            Some(*s)
        } else {
            None
        };
        let Some(scope) = scope else {
            if req.source_resolution_mode.permits_autonomous_draft() {
                decision["unresolved_reason"] = json!("actual_plan_scope_not_unique");
                decision["competing_source_scopes"] = json!(scopes);
            }
            decisions.push(decision);
            continue;
        };
        if req.source_resolution_mode.permits_autonomous_draft() && scopes.len() > 1 {
            let assumption=crate::source_resolution_policy::SourceAssumption::new(
                req.source_resolution_mode,
                crate::source_resolution_policy::SourceAssumptionBasis::SourceSupportedInference,
                scopes.iter().map(|s|json!({"source_scope_id":s["sheet_grid_candidate_id"],"title":primary_main_plan_title(s,key),"nominal_mapping":s["comparison"]["nominal_mapping"],"axis_match_count":s["comparison"]["best_distinct_axis_match_count"],"source_grid_extent_basis":s["source_grid_extent_basis"],"actual_grid_bounds_xy_m":s["grid_bounds_xy_m"]})).collect(),
                "Selected unique owner reference or best same-title/same-frame scope for nominal envelope; alternatives preserved.".into());
            decision["source_scope_selection"] = json!({"selected_scope_id":scope["sheet_grid_candidate_id"],"competing_source_scopes":scopes,"source_assumption":assumption});
            if let Some((_, band)) = authored_title_band_scope(&scopes, &reg, key) {
                decision["source_scope_selection"]["actual_authored_title_band"] = band;
            }
        }
        if regional {
            let mut selections = Vec::new();
            let domains = z["actual_source_roof_local_domains"].as_array().unwrap();
            for (i, d) in domains.iter().enumerate() {
                let Some(top) = d["architectural_upper_elevation_mm"]
                    .as_i64()
                    .filter(|t| *t > ffl)
                else {
                    continue;
                };
                let Ok(rect) =
                    serde_json::from_value::<[[i64; 2]; 2]>(d["nominal_region_xy_mm"].clone())
                else {
                    continue;
                };
                if (0..2).any(|k| rect[0][k] >= rect[1][k]) {
                    continue;
                }
                let mut sel = json!({"source_id":arch.source_id,"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"owner_nominal_level_m":ffl as f64*0.001,
                    "nominal_level_basis":"source_architectural_finished_floor_candidate","architectural_level_key":key,"logical_level_instance":format!("architectural_{key}_roof_domain_{i}"),
                    "allowed_classes":["wall","door","window","curtain_wall"],"nominal_component_regions_mm":[rect],
                    "vertical_rules_override":{"wall":{"base_offset_mm":0,"height_mm":top-ffl}}});
                if z["structural_datum_mm"].is_null() {
                    sel["nominal_level_basis"] = json!("explicit_adjustable_nominal");
                    sel.as_object_mut()
                        .unwrap()
                        .remove("architectural_level_key");
                }
                selections.push(sel);
            }
            if selections.len() != domains.len() || selections.is_empty() {
                decisions.push(decision);
                continue;
            }
            let draft = json!({"schema":"tomoai.dxf-component-draft-request/1","native":req.native,"native_sha256":req.native_sha256,
                "out":req.out.join(format!("{key}-draft")),"sources":[],"vertical_rules":{},"allow_isolated_draft":true,"allow_nominal_band_end_closure":true,"join_overlapping_material":true,"native_append_stage":true,"nominal_quantization_max_residual_mm":0.5,"source_resolution_mode":req.source_resolution_mode,
                "scoped_registration":{"registration":req.registration,"registration_sha256":req.registration_sha256,"inventories":req.inventories,"level_table_receipt":{"path":req.structural_level_table,"sha256":req.structural_level_table_sha256},
                "architectural_datum_receipt":{"path":req.source_datums,"sha256":req.source_datums_sha256},"support_component_receipts":req.support_component_receipts,"trim_new_walls_against_verified_rectangular_supports":!req.support_component_receipts.is_empty(),"selections":selections}});
            let leaf = format!("{key}-request.json");
            save(&req.out.join(&leaf), &draft)?;
            decision["state"] = json!("source_envelope_selection_ready");
            decision["actual_scope"] = (*scope).clone();
            decision["actual_primary_plan_title"] =
                primary_main_plan_title(scope, key).unwrap().clone();
            decision["actual_source_roof_local_domains"] = json!(domains);
            decision["actual_structural_interval"] = json!({"basis":"actual_local_architectural_roof_domains_not_uniform_structural_top","actual_source_assumption":z["source_assumption"],"structural_top_verified":false});
            decision["request_leaf"] = json!(leaf);
            count += 1;
            decisions.push(decision);
            continue;
        }
        let inferred_interval;
        let iv = if direct_finished {
            inferred_interval = json!({"lower_level_key":z["actual_structural_level_key"],"upper_level_key":z["upper_structural_level_key"],"upper_elevation_m":z["upper_structural_datum_mm"].as_i64().unwrap_or(0) as f64*0.001,"basis":z["basis"],"source_assumption":z["source_assumption"]});
            &inferred_interval
        } else if inferred {
            let Some(n) = key
                .strip_prefix("floor_")
                .and_then(|s| s.parse::<u32>().ok())
            else {
                decisions.push(decision);
                continue;
            };
            let next_key = format!("floor_{}", n + 1);
            let next = datum["paired_architectural_structural_datums"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["level_key"] == next_key && p["basis"] == z["basis"]);
            let Some(next) = next else {
                decisions.push(decision);
                continue;
            };
            inferred_interval = json!({"lower_level_key":z["actual_structural_level_key"],"upper_level_key":next["actual_structural_level_key"],"lower_elevation_m":z["structural_datum_mm"].as_i64().unwrap_or(0) as f64*0.001,"upper_elevation_m":next["structural_datum_mm"].as_i64().unwrap_or(0) as f64*0.001,"basis":"actual_ordered_nominal_plan_datum_pair","source_assumption":z["source_assumption"],"next_source_assumption":next["source_assumption"]});
            &inferred_interval
        } else if let [iv] = intervals.as_slice() {
            *iv
        } else {
            decisions.push(decision);
            continue;
        };

        if iv["upper_elevation_m"]
            .as_f64()
            .is_none_or(|v| v * 1000. <= ffl as f64)
        {
            decisions.push(decision);
            continue;
        }
        let mut sel = json!({"source_id":arch.source_id,"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"owner_nominal_level_m":ffl as f64*0.001,
        "nominal_level_basis":"source_architectural_finished_floor_candidate","architectural_level_key":key,"logical_level_instance":format!("architectural_{key}"),
        "allowed_classes":["wall","door","window","curtain_wall"],"vertical_level_binding":{"mode":"owner_bottom_to_structure_top","lower_level_key":iv["lower_level_key"],"upper_level_key":iv["upper_level_key"]}});
        if direct_finished && z["structural_datum_mm"].is_null() {
            sel["nominal_level_basis"] = json!(if z["basis"]
                == "explicit_owner_finished_floor_with_actual_next_structural_datum"
            {
                "owner_finished_floor"
            } else {
                "explicit_adjustable_nominal"
            });
            sel.as_object_mut()
                .unwrap()
                .remove("architectural_level_key");
        }
        let mut draft = json!({"schema":"tomoai.dxf-component-draft-request/1","native":req.native,"native_sha256":req.native_sha256,
        "out":req.out.join(format!("{key}-draft")),"sources":[],"vertical_rules":{},"allow_isolated_draft":true,"allow_nominal_band_end_closure":true,"join_overlapping_material":true,
        "native_append_stage":true,"nominal_quantization_max_residual_mm":0.5,
        "scoped_registration":{"registration":req.registration,"registration_sha256":req.registration_sha256,"inventories":req.inventories,
        "level_table_receipt":{"path":req.structural_level_table,"sha256":req.structural_level_table_sha256},
        "architectural_datum_receipt":{"path":req.source_datums,"sha256":req.source_datums_sha256},
        "support_component_receipts":req.support_component_receipts,"trim_new_walls_against_verified_rectangular_supports":!req.support_component_receipts.is_empty(),"selections":[sel]}});
        if req.source_resolution_mode.permits_autonomous_draft() {
            draft["source_resolution_mode"] = json!(req.source_resolution_mode);
        }
        // Canonical level keys are numbers or a declared roof. Never use source text
        // as a file path.
        let safe = key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !safe {
            decisions.push(decision);
            continue;
        }
        let leaf = format!("{key}-request.json");
        save(&req.out.join(&leaf), &draft)?;
        decision["state"] = json!("source_envelope_selection_ready");
        decision["actual_scope"] = (*scope).clone();
        decision["actual_primary_plan_title"] =
            primary_main_plan_title(scope, key).unwrap().clone();
        decision["actual_structural_interval"] = (*iv).clone();
        decision["request_leaf"] = json!(leaf);
        if let Some(sill) = req.adjustable_window_sill_concept_mm {
            if sill < 0 {
                return Err(bad("adjustable sill must be nonnegative"));
            }
            let mut proposal = draft;
            proposal["out"] = json!(req.out.join(format!("{key}-window-proposal-draft")));
            proposal["adjustable_window_sill_concept_mm"] = json!(sill);
            proposal["scoped_registration"]["selections"][0]["allowed_classes"] =
                json!(["window", "curtain_wall"]);
            let f = format!("{key}-window-proposal-request.json");
            save(&req.out.join(&f), &proposal)?;
            decision["separate_adjustable_window_proposal_request_leaf"] = json!(f);
        }
        count += 1;
        decisions.push(decision);
    }
    let mut result = json!({"schema":"tomoai.dxf-case-envelope-plan/1","state":if count>0{"source_envelope_selections_ready"}else{"unresolved"},"ready_stage_count":count,"source_datum_receipt_sha256":req.source_datums_sha256,
  "registration_sha256":req.registration_sha256,"actual_source_level_selections":decisions,"native_geometry_written":false,"provider_calls":0,"physical_registration_verified":false});
    if req.source_resolution_mode.permits_autonomous_draft() {
        result["source_assumptions"] = json!(result["actual_source_level_selections"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r["source_scope_selection"]
                .get("source_assumption")
                .cloned())
            .collect::<Vec<_>>());
    }
    save(&req.out.join("envelope-plan.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basement_and_stair_do_not_compete_with_main_floor() {
        assert!(main_plan_title("首层建筑平面图", "floor_1"));
        assert!(!main_plan_title("负一层平面图", "floor_1"));
        assert!(!main_plan_title("地下二层平面图", "floor_2"));
        assert!(!main_plan_title("楼梯二层平面图", "floor_2"));
    }
    #[test]
    fn real_plan_roles_ignore_origin_annotations_but_keep_competing_floor_titles() {
        let title = |raw: &str, d: f64| json!({"raw_text":raw,"distance_to_grid_bounds_m":d});
        let mut scope = json!({"title_candidates":[
            title("G/8 ±0.000 平面原点",0.),
            title("二层建筑平面图 +2.850",0.6),
            title("楼梯详图",0.2)
        ]});
        assert_eq!(
            primary_main_plan_title(&scope, "floor_2").unwrap()["raw_text"],
            "二层建筑平面图 +2.850"
        );
        assert!(primary_main_plan_title(&scope, "floor_1").is_none());
        scope["title_candidates"]
            .as_array_mut()
            .unwrap()
            .push(title("首层建筑平面图", 0.3));
        assert!(primary_main_plan_title(&scope, "floor_2").is_none());
        assert!(primary_main_plan_title(&scope, "floor_1").is_some());
        scope["title_candidates"]
            .as_array_mut()
            .unwrap()
            .push(title("二层建筑平面图", 0.3));
        assert!(primary_main_plan_title(&scope, "floor_1").is_none());
        assert!(primary_main_plan_title(&scope, "floor_2").is_none());
        let roof = json!({"title_candidates":[title("Plan origin G/8",0.),title("屋面建筑平面图 +5.700",0.7)]});
        assert!(primary_main_plan_title(&roof, "roof").is_some());
        assert!(primary_main_plan_title(&roof, "floor_2").is_none());
    }
}

#[cfg(test)]
mod autonomous_repeated_scope_tests {
    use super::*;
    #[test]
    #[ignore = "actual retained source grid extent and registration pins"]
    fn actual_retained_connected_grid_beats_perimeter_stub() {
        let reg_path = PathBuf::from(std::env::var("TOMOAI_ACTUAL_ENVELOPE_REGISTRATION").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_ENVELOPE_REGISTRATION_SHA").unwrap();
        let mut reg = read(&reg_path, &pin).unwrap();
        let inv_path = PathBuf::from(std::env::var("TOMOAI_ACTUAL_ENVELOPE_INVENTORY").unwrap());
        let inv_pin = std::env::var("TOMOAI_ACTUAL_ENVELOPE_INVENTORY_SHA").unwrap();
        let inventory = read(&inv_path, &inv_pin).unwrap();
        let source = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .unwrap();
        for row in reg["source_sheet_comparisons"].as_array_mut().unwrap() {
            if row["source_id"] != "architectural" {
                continue;
            }
            assert_eq!(row["inventory_sha256"], inv_pin);
            let actual = source
                .iter()
                .find(|s| s["sheet_grid_candidate_id"] == row["sheet_grid_candidate_id"])
                .unwrap();
            assert_eq!(row["grid_bounds_xy_m"], actual["grid_bounds_xy_m"]);
            // Same projection as the new registration receipt, using original pinned source candidates.
            row["source_grid_extent_basis"] = json!(actual["source_grid_basis"]
                .as_str()
                .unwrap_or("connected_drawn_axes"));
        }
        let n = std::env::var("TOMOAI_ACTUAL_ENVELOPE_SCOPE_COUNT")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        for i in 1..=n {
            let key = format!("floor_{i}");
            let candidates = reg["source_sheet_comparisons"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| {
                    s["source_id"] == "architectural"
                        && s["comparison"]["nominal_mapping"].is_object()
                        && primary_main_plan_title(s, &key).is_some()
                })
                .collect::<Vec<_>>();
            let actual = autonomous_envelope_scope(&candidates, &reg, &key).unwrap();
            assert_eq!(actual["source_grid_extent_basis"], "connected_drawn_axes");
            assert!(candidates
                .iter()
                .any(|s| s["source_grid_extent_basis"] == "opposed_labelled_perimeter_axis_stubs"));
            eprintln!(
                "{key}: actual connected grid {} extent {}",
                actual["sheet_grid_candidate_id"], actual["grid_bounds_xy_m"]
            );
        }
    }
    #[test]
    #[ignore = "actual retained registration scope candidates only"]
    fn actual_retained_same_frame_envelope_scopes() {
        let path = PathBuf::from(std::env::var("TOMOAI_ACTUAL_ENVELOPE_REGISTRATION").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_ENVELOPE_REGISTRATION_SHA").unwrap();
        let reg = read(&path, &pin).unwrap();
        let n = std::env::var("TOMOAI_ACTUAL_ENVELOPE_SCOPE_COUNT")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        for i in 1..=n {
            let key = format!("floor_{i}");
            let scopes = reg["source_sheet_comparisons"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| {
                    s["source_id"] == "architectural"
                        && s["comparison"]["nominal_mapping"].is_object()
                        && primary_main_plan_title(s, &key).is_some()
                })
                .collect::<Vec<_>>();
            assert!(scopes.len() > 1);
            let actual = autonomous_envelope_scope(&scopes, &reg, &key).unwrap();
            assert!(actual["comparison"]["nominal_mapping"].is_object());
        }
    }
}

#[cfg(test)]
mod actual_autonomous_envelope_plan_tests {
    use super::*;
    #[test]
    #[ignore = "retained actual source-only envelope requests, no native write"]
    fn actual_retained_autonomous_same_frame_envelope_plan() {
        let path = PathBuf::from(std::env::var("TOMOAI_ACTUAL_ENVELOPE_REQUEST").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_ENVELOPE_REQUEST_SHA").unwrap();
        let out = PathBuf::from(std::env::var("TOMOAI_ACTUAL_ENVELOPE_OUT").unwrap());
        let expected = std::env::var("TOMOAI_ACTUAL_ENVELOPE_SCOPE_COUNT")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let mut req = read(&path, &pin).unwrap();
        fs::create_dir(&out).unwrap();
        req["out"] = json!(out.join("strict"));
        let strict = run_envelope_plan_request(&serde_json::to_vec(&req).unwrap()).unwrap();
        req["out"] = json!(out.join("autonomous"));
        req["source_resolution_mode"] = json!("autonomous_complete");
        let auto = run_envelope_plan_request(&serde_json::to_vec(&req).unwrap()).unwrap();
        assert_eq!(auto["ready_stage_count"], expected);
        assert!(strict["ready_stage_count"].as_u64().unwrap() < expected);
        assert_eq!(auto["native_geometry_written"], false);
        assert_eq!(
            auto["source_assumptions"].as_array().unwrap().len() as u64,
            expected
        );
        assert_eq!(digest_file(&path, u64::MAX).unwrap(), pin);
    }
}

#[cfg(test)]
mod actual_title_band_tests {
    use super::*;
    #[test]
    #[ignore = "retained actual registered source chart evidence only"]
    fn actual_retained_authored_title_band_envelopes() {
        let path = PathBuf::from(std::env::var("TOMOAI_ACTUAL_TITLE_BAND_REQUEST").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_TITLE_BAND_REQUEST_SHA").unwrap();
        let out = PathBuf::from(std::env::var("TOMOAI_ACTUAL_TITLE_BAND_OUT").unwrap());
        let expected = std::env::var("TOMOAI_ACTUAL_TITLE_BAND_EXPECTED")
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let mut req = read(&path, &pin).unwrap();
        req["out"] = json!(out);
        let result = run_envelope_plan_request(&serde_json::to_vec(&req).unwrap()).unwrap();
        assert_eq!(result["ready_stage_count"], expected);
        assert_eq!(result["native_geometry_written"], false);
        let band_rows = result["actual_source_level_selections"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["source_scope_selection"]["actual_authored_title_band"].is_object())
            .collect::<Vec<_>>();
        assert!(!band_rows.is_empty());
        for row in band_rows {
            let proof = &row["source_scope_selection"]["actual_authored_title_band"];
            assert!(
                proof["actual_independent_title_anchors"]
                    .as_array()
                    .unwrap()
                    .len()
                    >= 3
            );
            assert_eq!(proof["measurement_verified"], false);
        }
        assert_eq!(digest_file(&path, u64::MAX).unwrap(), pin);
    }
}
