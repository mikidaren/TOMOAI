//! Source-bound horizontal stage planning. Source plan names, local H notes,
//! and pinned structural datum tables—not guessed storey heights—select stages.
use crate::{
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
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
    level_table: PathBuf,
    level_table_sha256: String,
    inventories: Vec<InventoryPin>,
    out: PathBuf,
    case_inputs: Option<PathBuf>,
    case_inputs_sha256: Option<String>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn read(p: &Path, pin: &str) -> Result<Value> {
    if !p.is_absolute() || digest_file(p, u64::MAX)? != pin {
        return Err(bad("horizontal source receipt pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("horizontal source receipt read"))?)
        .map_err(|_| bad("horizontal source receipt JSON"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(
        p,
        serde_json::to_vec(v).map_err(|_| bad("horizontal source receipt encoding"))?,
    )
    .map_err(|_| bad("horizontal source receipt write"))
}
fn title_role(text: &str, role: &str) -> Option<String> {
    let t = text.trim();
    if t.chars().count() > 80
        || t.contains(['。', '；', ';'])
        || t.contains("楼梯")
        || t.to_ascii_lowercase().contains("stair")
    {
        return None;
    }
    let z = match role {
        "plan" => "结构平面图",
        "beam" => "结构梁配筋图",
        "slab" => "结构板配筋图",
        _ => return None,
    };
    if let Some(prefix) = t.strip_suffix(z) {
        return Some(format!("{prefix}结构平面图"));
    }
    let lower = t.to_ascii_lowercase();
    let en = match role {
        "plan" => "structural plan",
        "beam" => "beam reinforcement plan",
        "slab" => "slab reinforcement plan",
        _ => return None,
    };
    lower.contains(en).then(|| t.to_owned())
}
fn matches(text: &str, key: &str, role: &str) -> bool {
    title_role(text, role)
        .is_some_and(|t| crate::dxf_case_input::actual_plan_title_matches(&t, key))
}
fn choose<'a>(
    scopes: &[&'a Value],
    key: &str,
    role: &str,
) -> Option<(&'a Value, &'a Value, usize)> {
    let mut found = Vec::new();
    for s in scopes {
        for t in s["title_candidates"].as_array().into_iter().flatten() {
            let raw = t["raw_text"].as_str().unwrap_or("");
            if matches(raw, key, role) {
                let distance = t["distance_to_grid_bounds_m"].as_f64()?;
                found.push((distance, *s, t));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (d, s, t) = *found.first()?;
    if !d.is_finite() || found.get(1).is_some_and(|v| (v.0 - d).abs() < 1e-7) {
        return None;
    }
    // A nearby title from another role/ordinal cannot silently become the plan
    // for that floor; text in notes is not a title candidate for its own role.
    if s["title_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|x| {
            let text = x["raw_text"].as_str().unwrap_or("");
            title_role(text, role).is_some()
                && !matches(text, key, role)
                && x["distance_to_grid_bounds_m"]
                    .as_f64()
                    .is_some_and(|v| v < d)
        })
    {
        return None;
    }
    Some((s, t, found.len()))
}
fn dist(s: &Value, p: [f64; 3]) -> Option<f64> {
    let b: [f64; 4] = serde_json::from_value(s["grid_bounds_xy_m"].clone()).ok()?;
    Some(
        (b[0] - p[0])
            .max(0.)
            .max(p[0] - b[2])
            .hypot((b[1] - p[1]).max(0.).max(p[1] - b[3])),
    )
}
fn notes(inv: &Value, scopes: &[&Value], scope: &Value, re: &Regex) -> Vec<Value> {
    inv["native_label_evidence"]["labels"].as_array().into_iter().flatten().filter_map(|r|{
        let a=&r["native_row"];let t=a["display_text"].as_str()?;
        let caps=re.captures(t)?;
        let xy:[f64;3]=serde_json::from_value(a["nominal_world_anchor_metres"].clone()).ok()?;
        let mut near=scopes.iter().filter_map(|s|Some((dist(s,xy)?,*s))).collect::<Vec<_>>();
        near.sort_by(|a,b|a.0.total_cmp(&b.0));let first=near.first()?;
        if first.1["sheet_grid_candidate_id"]!=scope["sheet_grid_candidate_id"] || near.get(1).is_some_and(|x|x.0-first.0<=1e-7){return None;}
        Some(json!({"native_label":r,"distance_to_candidate_grid_m":first.0,"capture":caps.get(1).map(|x|x.as_str()),"measurement_verified":false}))
    }).collect()
}
fn make_selection(
    scope: &Value,
    dim: &Value,
    iv: &Value,
    group: f64,
    owner_basis: bool,
    top_key: &str,
    key: &str,
    class: &str,
) -> Value {
    json!({"source_id":"structural","sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"owner_nominal_level_m":group,
        "nominal_level_basis":if owner_basis{"owner_finished_floor"}else{"source_structural_interval_lower"},
        "logical_level_instance":format!("horizontal_{key}"),"allowed_classes":[class],
        "dimension_evidence_scope_ids":[dim["sheet_grid_candidate_id"]],"derive_source_slab_panels":class=="slab",
        "vertical_level_binding":{"mode":"top_structure_level","lower_level_key":iv["lower_level_key"],"upper_level_key":top_key}})
}
pub fn run_horizontal_plan_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("horizontal plan request JSON"))?,
    )
    .map_err(|_| bad("horizontal plan request"))?;
    if req.schema != "tomoai.dxf-case-horizontal-plan-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
    {
        return Err(bad("fresh source horizontal output required"));
    }
    let reg = read(&req.registration, &req.registration_sha256)?;
    let tab = read(&req.level_table, &req.level_table_sha256)?;
    let source = req
        .inventories
        .iter()
        .find(|i| i.source_id == "structural")
        .ok_or_else(|| bad("structural inventory required"))?;
    let inv = load_inventory(source, &req.native, &req.native_sha256)?;
    if reg["schema"] != "tomoai.dxf-sheet-registration/1"
        || tab["schema"] != "tomoai.dxf-source-level-tables/1"
        || tab["inventory_sha256"] != source.inventory_sha256
        || tab["source_sha256"] != source.source_sha256
        || tab["native_sha256"] != inv["native_sha256"]
    {
        return Err(bad(
            "horizontal source registration or table provenance differs",
        ));
    }
    let owner = match (&req.case_inputs, &req.case_inputs_sha256) {
        (Some(p), Some(pin)) => read(p, pin)?,
        (None, None) => Value::Null,
        _ => return Err(bad("case owner input pin must be paired")),
    };
    let scopes = reg["source_sheet_comparisons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| {
            s["source_id"] == source.source_id
                && s["source_sha256"] == source.source_sha256
                && s["inventory_sha256"] == source.inventory_sha256
                && s["comparison"]["nominal_mapping"].is_object()
        })
        .collect::<Vec<_>>();
    let direct = Regex::new(
        r"(?i)(?:梁顶基准标高为\s*H|beam top (?:datum|elevation)\s*H)\s*=\s*(-?\d+(?:\.\d+)?)",
    )
    .unwrap();
    let beam_h=Regex::new(r"(?i)(?:梁顶基准标高为\s*H\s*见层高表|beam top (?:datum|elevation).*see (?:the )?level table)").unwrap();
    let plan_h=Regex::new(r"(?i)(?:本图中\s*H\s*为结构板面标高.*H\s*详层高表|H (?:denotes|is) structural slab (?:top|surface) elevation.*level table)").unwrap();
    let mut candidates = Vec::new();
    for iv in tab["consensus_interval_rows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(key) = iv["interval_key"].as_str() else {
            continue;
        };
        if iv["state"] != "consistent_source_structural_interval" {
            continue;
        }
        let Some((plan, pt, pn)) = choose(&scopes, key, "plan") else {
            candidates.push(json!({"interval_key":key,"state":"unresolved_plan"}));
            continue;
        };
        let Some((beam, bt, bn)) = choose(&scopes, key, "beam") else {
            candidates.push(json!({"interval_key":key,"state":"unresolved_beam_sheet"}));
            continue;
        };
        let explicit = notes(&inv, &scopes, beam, &direct);
        let values = explicit
            .iter()
            .filter_map(|x| x["capture"].as_str()?.parse::<f64>().ok().map(f64::to_bits))
            .collect::<BTreeSet<_>>();
        let side = if values.len() == 1 {
            let v = f64::from_bits(*values.iter().next().unwrap());
            ["lower", "upper"]
                .into_iter()
                .find(|k| iv[format!("{k}_elevation_m")].as_f64() == Some(v))
        } else {
            None
        };
        let pnotes = notes(&inv, &scopes, plan, &plan_h);
        let bnotes = notes(&inv, &scopes, beam, &beam_h);
        candidates.push(json!({"interval_key":key,"state":"candidate","interval":iv,"plan":plan,"plan_title":pt,"plan_title_candidates":pn,
            "beam":beam,"beam_title":bt,"beam_title_candidates":bn,"explicit_top_notes":explicit,"direct_table_side":side,
            "plan_H_table_notes":pnotes,"beam_H_table_notes":bnotes}));
    }
    let direct_sides = candidates
        .iter()
        .filter_map(|x| x["direct_table_side"].as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>();
    // A repeated H table note can inherit row-side interpretation only from a
    // directly authored, unambiguous same-source member. Otherwise keep unknown.
    let anchor = if direct_sides.len() == 1 {
        direct_sides.iter().next().cloned()
    } else {
        None
    };
    let mut beams = Vec::new();
    let mut slabs = Vec::new();
    for c in &mut candidates {
        if c["state"] != "candidate" {
            continue;
        }
        let side = c["direct_table_side"].as_str().or_else(|| {
            if c["explicit_top_notes"]
                .as_array()
                .is_some_and(Vec::is_empty)
                && c["plan_H_table_notes"]
                    .as_array()
                    .is_some_and(|x| !x.is_empty())
                && c["beam_H_table_notes"]
                    .as_array()
                    .is_some_and(|x| !x.is_empty())
            {
                anchor.as_deref()
            } else {
                None
            }
        });
        let Some(side) = side else {
            c["state"] = json!("unresolved_top_datum");
            continue;
        };
        let key = c["interval_key"].as_str().unwrap();
        let iv = &c["interval"];
        let Some(top) = iv[format!("{side}_level_key")].as_str() else {
            continue;
        };
        let Some(lower) = iv["lower_elevation_m"].as_f64() else {
            continue;
        };
        let group_levels = owner["owner_hints"]["finished_level_elevations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| {
                crate::dxf_case_input::plan_level_key(x["label"].as_str().unwrap_or("")).as_deref()
                    == Some(key)
            })
            .filter_map(|x| x["elevation_m"].as_f64().map(f64::to_bits))
            .collect::<BTreeSet<_>>();
        let own = group_levels.len() == 1;
        let group = if own {
            f64::from_bits(*group_levels.iter().next().unwrap())
        } else {
            lower
        };
        let beam = make_selection(&c["plan"], &c["beam"], iv, group, own, top, key, "beam");
        let mut slab = make_selection(&c["plan"], &c["beam"], iv, group, own, top, key, "slab");
        // Slab top is the same source plane only when the plan tells us H is
        // structural slab surface. Other explicitly different roof levels stay unresolved.
        let slab_ready = c["plan_H_table_notes"]
            .as_array()
            .is_some_and(|a| !a.is_empty());
        if let Some((s, t, _)) = choose(&scopes, key, "slab") {
            slab["dimension_evidence_scope_ids"]
                .as_array_mut()
                .unwrap()
                .push(s["sheet_grid_candidate_id"].clone());
            c["slab_title"] = t.clone();
        }
        beams.push(beam.clone());
        if slab_ready {
            slabs.push(slab.clone());
        }
        c["beam_selection"] = beam;
        c["slab_selection"] = if slab_ready { slab } else { Value::Null };
        c["state"] = json!("nominal_horizontal_selection_ready");
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh horizontal plan output"))?;
    let draft = |name: &str, selection: &Vec<Value>| {
        json!({"schema":"tomoai.dxf-component-draft-request/1","native":req.native,"native_sha256":req.native_sha256,
        "out":req.out.join(name),"sources":[],"vertical_rules":{},"allow_isolated_draft":true,"allow_nominal_band_end_closure":true,"join_overlapping_material":true,"native_append_stage":true,"nominal_quantization_max_residual_mm":0.5,
        "scoped_registration":{"registration":req.registration,"registration_sha256":req.registration_sha256,"inventories":req.inventories,
        "level_table_receipt":{"path":req.level_table,"sha256":req.level_table_sha256},"selections":selection}})
    };
    if !beams.is_empty() {
        save(
            &req.out.join("beam-request.json"),
            &draft("beam-draft", &beams),
        )?;
    }
    if !slabs.is_empty() {
        save(
            &req.out.join("slab-request.json"),
            &draft("slab-draft", &slabs),
        )?;
    }
    let result = json!({"schema":"tomoai.dxf-case-horizontal-plan/1","state":if beams.is_empty(){"unresolved"}else{"nominal_source_selections_ready"},"beam_selections":beams.len(),"slab_selections":slabs.len(),
        "actual_source_registration_sha256":req.registration_sha256,"source_level_table_sha256":req.level_table_sha256,"source_plane_candidates":candidates,"same_source_direct_table_side":anchor,
        "native_geometry_written":false,"physical_registration_verified":false,"measurement_verified":false,"provider_calls":0});
    save(&req.out.join("horizontal-plan.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_ranges_are_role_bound_not_detail_or_note() {
        assert!(matches("二~四层结构梁配筋图", "floor_3", "beam"));
        assert!(!matches("二~四层结构梁配筋图", "floor_5", "beam"));
        assert!(!matches("二~四层结构梁配筋图", "floor_3", "plan"));
        assert!(!matches("楼梯二层结构平面图", "floor_2", "plan"));
        assert!(!matches("1.本图说明；首层结构梁配筋图", "floor_1", "beam"));
        assert!(matches(
            "first floor beam reinforcement plan",
            "floor_1",
            "beam"
        ));
        assert!(matches("屋面层结构梁配筋图", "roof", "beam"));
        assert!(!matches("标准层结构板配筋图", "floor_3", "slab"));
    }
}
