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
fn title_elevation_suffix() -> &'static Regex {
    static PATTERN: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)\s*[(（]?\s*H\s*[=＝]\s*([+-]?\d+(?:\.\d+)?)\s*(?:m|米)?\s*[)）]?\s*$")
            .unwrap()
    })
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
    // A signed H annotation on a sheet title is not a dimension or an
    // independent top datum. Strip only a complete trailing elevation note
    // for role/ordinal matching, retaining the actual title in the receipt.
    let h = title_elevation_suffix();
    let t = h.find(t).map_or(t, |m| t[..m.start()].trim_end());
    if role == "combined" {
        for suffix in [
            "梁板结构平面图",
            "结构梁板平面图",
            "梁板配筋平面图",
            "梁板配筋图",
        ] {
            if let Some(prefix) = t.strip_suffix(suffix) {
                let prefix = match prefix.trim() {
                    "屋面" | "屋顶" => "屋面层",
                    p => p,
                };
                return Some(format!("{prefix}结构平面图"));
            }
        }
        let low = t.to_ascii_lowercase();
        for suffix in [
            "beam and slab structural plan",
            "structural beam and slab plan",
            "beam and slab reinforcement plan",
            "beam and slab plan",
        ] {
            if let Some(prefix) = low.strip_suffix(suffix) {
                return Some(if prefix.trim() == "roof" {
                    "屋面层结构平面图".into()
                } else {
                    format!("{prefix}structural plan")
                });
            }
        }
        return None;
    }
    let z = match role {
        "plan" => "结构平面图",
        "beam" => "结构梁配筋图",
        "slab" => "结构板配筋图",
        _ => return None,
    };
    if let Some(prefix) = t.strip_suffix(z) {
        if role == "plan" && prefix.contains("梁板") {
            return None;
        }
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
// A local authored top statement supplies its own role, not a plate
// thickness, beam depth, or automatic interpretation of a title-only H.
fn direct_top_pattern(role: &str) -> Regex {
    let role = match role {
        "beam" => {
            r"(?:梁顶(?:\s*(?:及|和|与|、)\s*板面)?|beam top(?:\s*(?:and|&)\s*slab (?:top|surface))?)"
        }
        "slab" => {
            r"(?:板面(?:\s*(?:及|和|与|、)\s*梁顶)?|(?:structural )?slab (?:top|surface)(?:\s*(?:and|&)\s*beam top)?)"
        }
        _ => unreachable!(),
    };
    Regex::new(&format!(r"(?i){role}\s*(?:基准)?\s*(?:标高|datum|elevation)?\s*(?:为|is|[:：])?\s*H\s*[=＝]\s*([+-]?\d+(?:\.\d+)?)")).unwrap()
}
fn unconditional_top_note(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ![
        "局部",
        "除",
        "当",
        "若",
        "如果",
        "unless",
        "except",
        "if ",
        "local only",
        "where ",
    ]
    .iter()
    .any(|w| lower.contains(w))
}
fn direct_top_notes(inv: &Value, scopes: &[&Value], scope: &Value, role: &str) -> Vec<Value> {
    let pattern = direct_top_pattern(role);
    notes(inv, scopes, scope, &pattern)
        .into_iter()
        .map(|mut v| {
            let text = v["native_label"]["native_row"]["display_text"]
                .as_str()
                .unwrap_or("");
            let admitted = unconditional_top_note(text) && pattern.captures_iter(text).count() == 1;
            v["unconditional_top_note"] = json!(admitted);
            v
        })
        .collect()
}
fn direct_table_side(explicit: &[Value], iv: &Value) -> Option<&'static str> {
    let values = explicit
        .iter()
        .filter(|v| v["unconditional_top_note"] == true)
        .filter_map(|x| {
            let v = x["capture"].as_str()?.parse::<f64>().ok()?;
            v.is_finite()
                .then_some(if v == 0. { 0f64.to_bits() } else { v.to_bits() })
        })
        .collect::<BTreeSet<_>>();
    if values.len() != 1 {
        return None;
    }
    let v = f64::from_bits(*values.iter().next()?);
    let mut sides = ["lower", "upper"].into_iter().filter(|k| {
        iv[format!("{k}_elevation_m")]
            .as_f64()
            .is_some_and(|x| (x - v).abs() <= 1e-9)
    });
    let side = sides.next()?;
    sides.next().is_none().then_some(side)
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
        "dimension_evidence_scope_ids":if scope["sheet_grid_candidate_id"] == dim["sheet_grid_candidate_id"] {vec![]} else {vec![dim["sheet_grid_candidate_id"].clone()]},"derive_source_slab_panels":class=="slab",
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
        // For separately titled floor and reinforcement drawings retain the
        // existing floor-interval behavior. A combined beam/slab sheet is
        // instead tied to its explicitly NAMED upper endpoint (including roof),
        // not reused on the next interval where that datum becomes the lower.
        let plan_only = choose(&scopes, key, "plan");
        let beam_only = choose(&scopes, key, "beam");
        let separate = plan_only.zip(beam_only);
        let combined = iv["upper_level_key"]
            .as_str()
            .and_then(|top| choose(&scopes, top, "combined"));
        let (plan, pt, pn, beam, bt, bn, combined_role) = match (separate, combined) {
            (Some(((p, pt, pn), (b, bt, bn))), _) => (p, pt, pn, b, bt, bn, false),
            (None, Some((s, t, n))) => (s, t, n, s, t, n, true),
            _ => {
                candidates.push(json!({"interval_key":key,"state":if plan_only.is_none(){"unresolved_plan"}else{"unresolved_beam_sheet"}}));
                continue;
            }
        };
        let explicit = direct_top_notes(&inv, &scopes, beam, "beam");
        let slab_explicit = direct_top_notes(&inv, &scopes, plan, "slab");
        let side = direct_table_side(&explicit, iv);
        let slab_side = direct_table_side(&slab_explicit, iv);
        let title_top = title_elevation_suffix()
            .captures(bt["raw_text"].as_str().unwrap_or(""))
            .and_then(|m| m[1].parse::<f64>().ok());
        let title_consistent = title_top.is_none_or(|h| {
            iv["upper_elevation_m"]
                .as_f64()
                .is_some_and(|x| (x - h).abs() <= 1e-9)
        });
        let side = if combined_role && (side != Some("upper") || !title_consistent) {
            None
        } else {
            side
        };
        let slab_side = if combined_role && (slab_side != Some("upper") || !title_consistent) {
            None
        } else {
            slab_side
        };
        let pnotes = notes(&inv, &scopes, plan, &plan_h);
        let bnotes = notes(&inv, &scopes, beam, &beam_h);
        candidates.push(json!({"interval_key":key,"state":"candidate","interval":iv,"plan":plan,"plan_title":pt,"plan_title_candidates":pn,
            "beam":beam,"beam_title":bt,"beam_title_candidates":bn,"explicit_top_notes":explicit,"direct_table_side":side,
            "combined_role_scope":combined_role,"combined_title_nominal_elevation_m":if combined_role{title_top}else{None},"combined_title_matches_interval_upper":if combined_role{Some(title_consistent)}else{None},"explicit_slab_top_notes":slab_explicit,"slab_direct_table_side":slab_side,
            "plan_H_table_notes":pnotes,"beam_H_table_notes":bnotes}));
    }
    let direct_sides = candidates
        .iter()
        .filter(|x| x["combined_role_scope"] != true)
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
            if c["combined_role_scope"] != true
                && c["explicit_top_notes"]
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
        let slab_side = c["slab_direct_table_side"].as_str().or_else(|| {
            if c["combined_role_scope"] != true
                && c["explicit_slab_top_notes"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
                && c["plan_H_table_notes"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty())
            {
                side
            } else {
                None
            }
        });
        let key = c["interval_key"].as_str().unwrap();
        let iv = &c["interval"];
        let top = side.and_then(|s| iv[format!("{s}_level_key")].as_str());
        let slab_top = slab_side.and_then(|s| iv[format!("{s}_level_key")].as_str());
        if top.is_none() && slab_top.is_none() {
            c["state"] = json!("unresolved_top_datum");
            continue;
        }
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
        let beam =
            top.map(|top| make_selection(&c["plan"], &c["beam"], iv, group, own, top, key, "beam"));
        let mut slab_title = None;
        let slab = slab_top.map(|top| {
            let mut slab = make_selection(&c["plan"], &c["beam"], iv, group, own, top, key, "slab");
            if c["combined_role_scope"] != true {
                if let Some((s, t, _)) = choose(&scopes, key, "slab") {
                    let ids = slab["dimension_evidence_scope_ids"].as_array_mut().unwrap();
                    let id = &s["sheet_grid_candidate_id"];
                    if !ids.contains(id) {
                        ids.push(id.clone());
                    }
                    slab_title = Some(t.clone());
                }
            }
            slab
        });
        if let Some(t) = slab_title {
            c["slab_title"] = t;
        }
        if let Some(v) = &beam {
            beams.push(v.clone());
        }
        if let Some(v) = &slab {
            slabs.push(v.clone());
        }
        c["beam_selection"] = beam.unwrap_or(Value::Null);
        c["slab_selection"] = slab.unwrap_or(Value::Null);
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
    let result = json!({"schema":"tomoai.dxf-case-horizontal-plan/1","state":if beams.is_empty() && slabs.is_empty(){"unresolved"}else{"nominal_source_selections_ready"},"beam_selections":beams.len(),"slab_selections":slabs.len(),
        "actual_source_registration_sha256":req.registration_sha256,"source_level_table_sha256":req.level_table_sha256,"source_plane_candidates":candidates,"same_source_direct_table_side":anchor,
        "native_geometry_written":false,"physical_registration_verified":false,"measurement_verified":false,"provider_calls":0});
    save(&req.out.join("horizontal-plan.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combined_titles_and_local_role_notes_bind_only_actual_unique_endpoint() {
        assert!(matches(
            "四层梁板结构平面图 H=+7.250",
            "floor_4",
            "combined"
        ));
        assert!(matches(
            "屋面梁板结构平面图（H=+9.800m）",
            "roof",
            "combined"
        ));
        assert!(matches(
            "second floor structural beam and slab plan H=+2.500",
            "floor_2",
            "combined"
        ));
        assert!(!matches(
            "四层梁板结构平面图 H=+7.250",
            "floor_3",
            "combined"
        ));
        assert!(!matches("四层梁板结构平面图 H=+7.250", "floor_4", "plan"));
        assert!(!matches("四层梁板节点详图 H=+7.250", "floor_4", "combined"));
        let scope = json!({"sheet_grid_candidate_id":"a","grid_bounds_xy_m":[0.,0.,10.,10.],"title_candidates":[{"raw_text":"四层梁板结构平面图 H=+7.250","distance_to_grid_bounds_m":0.3}]});
        let remote = json!({"sheet_grid_candidate_id":"b","grid_bounds_xy_m":[30.,0.,40.,10.]});
        let scopes = vec![&scope, &remote];
        let iv = json!({"lower_elevation_m":4.125,"upper_elevation_m":7.25,"lower_level_key":"floor_3","upper_level_key":"floor_4"});
        assert_eq!(
            choose(&scopes, "floor_4", "combined").unwrap().0["sheet_grid_candidate_id"],
            "a"
        );
        let row = |text: &str, x: f64| json!({"native_row":{"display_text":text,"nominal_world_anchor_metres":[x,5.,0.]}});
        let inv = json!({"native_label_evidence":{"labels":[row("板面及梁顶 H=+7.250",4.), row("梁顶 H=+4.125",35.), row("局部梁顶 H=+4.125",3.), row("B1 h=110",5.)]}});
        let beam = direct_top_notes(&inv, &scopes, &scope, "beam");
        let slab = direct_top_notes(&inv, &scopes, &scope, "slab");
        assert_eq!(beam.len(), 2);
        assert_eq!(slab.len(), 1);
        assert_eq!(direct_table_side(&beam, &iv), Some("upper"));
        assert_eq!(direct_table_side(&slab, &iv), Some("upper"));
        assert!(
            make_selection(&scope, &scope, &iv, 4.125, false, "floor_4", "floor_3", "slab")
                ["dimension_evidence_scope_ids"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let split = json!({"native_label_evidence":{"labels":[row("Beam top datum H=+7.250",4.), row("Slab top elevation H=+4.125",5.)]}});
        assert_eq!(
            direct_table_side(&direct_top_notes(&split, &scopes, &scope, "beam"), &iv),
            Some("upper")
        );
        assert_eq!(
            direct_table_side(&direct_top_notes(&split, &scopes, &scope, "slab"), &iv),
            Some("lower")
        );
        let conflict = json!({"native_label_evidence":{"labels":[row("板面及梁顶 H=+7.250",4.), row("梁顶 H=+4.125",5.)]}});
        assert_eq!(
            direct_table_side(&direct_top_notes(&conflict, &scopes, &scope, "beam"), &iv),
            None
        );
        assert_eq!(
            direct_table_side(&direct_top_notes(&conflict, &scopes, &scope, "slab"), &iv),
            Some("upper")
        );
        let title_only =
            json!({"native_label_evidence":{"labels":[row("四层梁板结构平面图 H=+7.250",4.)]}});
        assert!(direct_top_notes(&title_only, &scopes, &scope, "beam").is_empty());
    }
    #[test]
    #[ignore = "requires actual retained source-only receipts and pinned native carrier"]
    fn actual_retained_horizontal_and_envelope_role_plans() {
        for (name, run, count_keys) in [
            (
                "TOMOAI_ACTUAL_HORIZONTAL_REQUEST",
                run_horizontal_plan_request as fn(&[u8]) -> Result<Value>,
                vec!["beam_selections", "slab_selections"],
            ),
            (
                "TOMOAI_ACTUAL_ENVELOPE_REQUEST",
                crate::dxf_case_envelope::run_envelope_plan_request as fn(&[u8]) -> Result<Value>,
                vec!["ready_stage_count"],
            ),
        ] {
            let path = PathBuf::from(std::env::var_os(name).unwrap());
            let raw = fs::read(&path).unwrap();
            let pin = digest_file(&path, u64::MAX).unwrap();
            let answer = run(&raw).unwrap();
            assert_eq!(answer["native_geometry_written"], false);
            assert_eq!(answer["provider_calls"], 0);
            assert_eq!(answer["physical_registration_verified"], false);
            for key in count_keys {
                assert!(
                    answer[key].as_u64().unwrap_or(0) > 0,
                    "{name}: {key} unresolved"
                );
                println!("{name}: {key}={}", answer[key]);
            }
            assert_eq!(digest_file(&path, u64::MAX).unwrap(), pin);
        }
    }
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
