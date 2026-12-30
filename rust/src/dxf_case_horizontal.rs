//! Source-bound horizontal stage planning. Source plan names, local H notes,
//! and pinned structural datum tables—not guessed storey heights—select stages.
use crate::{
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::digest_file,
    source_resolution_policy::{SourceAssumption, SourceAssumptionBasis, SourceResolutionMode},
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
    #[serde(default)]
    source_resolution_mode: SourceResolutionMode,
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
// A vertical-member layout may terminate at a slab datum, but is not a
// horizontal structural layout. Filter the actual role qualifier immediately
// before the layout suffix, not any mention of a wall/column in the title.
fn member_only_plan_prefix(prefix: &str) -> bool {
    let p = prefix.trim_end();
    ["墙柱", "柱墙", "墙", "柱"]
        .iter()
        .any(|suffix| p.ends_with(*suffix))
        || ["wall", "walls", "column", "columns"]
            .iter()
            .any(|suffix| p.to_ascii_lowercase().ends_with(&format!(" {suffix}")))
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
        if role == "plan" && (prefix.contains("梁板") || member_only_plan_prefix(prefix)) {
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
    if role == "plan"
        && lower
            .split_once(en)
            .is_some_and(|(prefix, _)| member_only_plan_prefix(prefix))
    {
        return None;
    }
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
// These are actual sheet-role title variants, not floor numbers inferred
// from neighbouring drawings. Keep the original strict matcher unchanged.
fn auto_role_title(text: &str, role: &str) -> Option<String> {
    if let Some(v) = title_role(text, role) {
        return Some(v);
    }
    let text = text.trim();
    if text.chars().count() > 80 || text.contains([';', '\u{ff1b}']) {
        return None;
    }
    let suffixes: &[&str] = match role {
        "plan" => &[
            "\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{5e03}\u{7f6e}\u{56fe}",
            "\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{53ca}\u{677f}\u{914d}\u{7b4b}\u{56fe}",
            "\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{53ca}\u{697c}\u{677f}\u{914d}\u{7b4b}\u{56fe}",
        ],
        "beam" => &["\u{6881}\u{914d}\u{7b4b}\u{56fe}"],
        "slab" => &["\u{677f}\u{914d}\u{7b4b}\u{56fe}"],
        _ => return None,
    };
    suffixes.iter().find_map(|suffix| {
        text.strip_suffix(suffix)
            .filter(|p| role != "plan" || !member_only_plan_prefix(p))
            .map(|p| format!("{p}\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{56fe}"))
    })
}
fn auto_choose<'a>(scopes: &[&'a Value], key: &str, role: &str) -> Option<(&'a Value, &'a Value)> {
    if role != "plan" {
        if let Some((s, t, _)) = choose(scopes, key, role) {
            return Some((s, t));
        }
    }
    let mut found = Vec::new();
    for scope in scopes {
        let Some((distance, title)) = scope["title_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| {
                auto_role_title(t["raw_text"].as_str().unwrap_or(""), role)
                    .is_some_and(|p| crate::dxf_case_input::actual_plan_title_matches(&p, key))
            })
            .filter_map(|t| Some((t["distance_to_grid_bounds_m"].as_f64()?, t)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
        else {
            continue;
        };
        found.push((distance, *scope, title));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (d, s, t) = *found.first()?;
    if !d.is_finite() || found.get(1).is_some_and(|v| (v.0 - d).abs() < 1e-7) {
        return None;
    }
    if s["title_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|v| {
            auto_role_title(v["raw_text"].as_str().unwrap_or(""), role)
                .is_some_and(|p| !crate::dxf_case_input::actual_plan_title_matches(&p, key))
                && v["distance_to_grid_bounds_m"]
                    .as_f64()
                    .is_some_and(|x| x < d)
        })
    {
        return None;
    }
    Some((s, t))
}
/// For a named repeated plan, bind the entire actual H value set to one
/// ordered structural interval side. Matching only one value or nearest Z
/// would incorrectly duplicate a shared plan at the wrong level.
fn authored_h_side(title: &str, intervals: &[Value], authored: &[f64]) -> Option<&'static str> {
    let actual = authored
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| (v * 1000.).round() as i64)
        .collect::<BTreeSet<_>>();
    let named = intervals
        .iter()
        .filter(|r| {
            r["state"] == "consistent_source_structural_interval"
                && crate::dxf_case_input::actual_plan_title_matches(
                    title,
                    r["interval_key"].as_str().unwrap_or(""),
                )
        })
        .collect::<Vec<_>>();
    if named.is_empty() || actual.len() != named.len() {
        return None;
    }
    let matches = |side: &str| {
        named
            .iter()
            .map(|r| {
                r[format!("{side}_elevation_m")]
                    .as_f64()
                    .map(|v| (v * 1000.).round() as i64)
            })
            .collect::<Option<BTreeSet<_>>>()
            .is_some_and(|v| v == actual)
    };
    match (matches("lower"), matches("upper")) {
        (true, false) => Some("lower"),
        (false, true) => Some("upper"),
        _ => None,
    }
}
// A title outside the axis rectangle establishes its own sheet-title band.
// Accept a uniquely associated datum inside the grid or between the title's
// offset and the same grid edge, with tangential projection on that edge.
fn actual_title_band(bounds: [f64; 4], title: [f64; 2], point: [f64; 2]) -> bool {
    let in_span = |axis: usize, p: f64| bounds[axis] <= p && p <= bounds[axis + 2];
    if in_span(0, point[0]) && in_span(1, point[1]) {
        return true;
    }
    (0..2).any(|axis| {
        let tangent = 1 - axis;
        in_span(tangent, title[tangent])
            && in_span(tangent, point[tangent])
            && ((title[axis] < bounds[axis]
                && title[axis] <= point[axis]
                && point[axis] <= bounds[axis])
                || (title[axis] > bounds[axis + 2]
                    && bounds[axis + 2] <= point[axis]
                    && point[axis] <= title[axis]))
    })
}

fn auto_scope_plan_notes(
    inv: &Value,
    scopes: &[&Value],
    plan: &Value,
    tab: &Value,
    title: &Value,
) -> Option<(&'static str, Vec<Value>)> {
    let normalized = auto_role_title(title["raw_text"].as_str()?, "plan")?;
    let units = tab["actual_tables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["table_role"] == "structural_elevation")
        .filter_map(|r| r["source_unit_to_metres"].as_f64().map(f64::to_bits))
        .collect::<BTreeSet<_>>();
    let unit = (units.len() == 1).then(|| f64::from_bits(*units.iter().next().unwrap()))?;
    let h=Regex::new(r"(?i)^\s*H\s*[=\u{ff1d}]\s*([+-]?[0-9]+(?:\.[0-9]+)?)\s*(mm|m|\u{6beb}\u{7c73}|\u{7c73})?\s*$").unwrap();
    let bounds: [f64; 4] = serde_json::from_value(plan["grid_bounds_xy_m"].clone()).ok()?;
    let anchor: [f64; 2] = serde_json::from_value(title["anchor_xy_m"].clone()).ok()?;
    let nearby = notes(inv, scopes, plan, &h);
    // A numbered, explicit drawing-wide baseline is stronger than a
    // standalone H label. Its authored exception clause distinguishes
    // the nominal datum from separate local heights. A note at the
    // title-strip corner is allowed only when both the mapped grid and
    // actual competing plan titles support the same physical source.
    let baseline=Regex::new(r"(?i)^\s*(?:\d+[.\u{3001}]\s*)?(?:\u{9664}(?:\u{7279}\u{6b8a})?(?:\u{6ce8}\u{660e}|\u{6807}\u{6ce8})\u{5916}[\u{ff0c},\u{ff1a}:\s]*\u{677f}\u{9762}\u{6807}\u{9ad8}\u{5747}\u{4e3a}(?:\u{7ed3}\u{6784})?\u{57fa}\u{51c6}(?:\u{697c}\u{9762})?\u{6807}\u{9ad8}|unless (?:otherwise )?noted[, :]+slab (?:top|surface) (?:datum|elevation)(?: is)?\s*)\s*H\s*[=\u{ff1d}]\s*([+-]?[0-9]+(?:\.[0-9]+)?)\s*(mm|m|\u{6beb}\u{7c73}|\u{7c73})?\s*[\u{3002}.]?\s*$").unwrap();
    let extent = (bounds[2] - bounds[0]).hypot(bounds[3] - bounds[1]);
    let mut defaults = notes(inv, scopes, plan, &baseline)
        .into_iter()
        .filter(|v| {
            let Ok(p) = serde_json::from_value::<[f64; 3]>(
                v["native_label"]["native_row"]["nominal_world_anchor_metres"].clone(),
            ) else {
                return false;
            };
            // Do not assign distant notes on another sheet solely by nearest
            // grid. For corner notes the title-relative distance and grid
            // association must agree, including other authored plan titles.
            let d = (p[0] - anchor[0]).hypot(p[1] - anchor[1]);
            if d > extent
                || v["distance_to_candidate_grid_m"]
                    .as_f64()
                    .is_none_or(|g| g > extent)
            {
                return false;
            }
            !scopes
                .iter()
                .flat_map(|s| s["title_candidates"].as_array().into_iter().flatten())
                .filter(|t| {
                    t["source"] != title["source"]
                        || t["occurrence_path"] != title["occurrence_path"]
                })
                .filter(|t| {
                    t["raw_text"].as_str().is_some_and(|t| {
                        auto_role_title(t, "plan").is_some()
                            || auto_role_title(t, "beam").is_some()
                            || auto_role_title(t, "slab").is_some()
                    })
                })
                .filter_map(|t| serde_json::from_value::<[f64; 2]>(t["anchor_xy_m"].clone()).ok())
                .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) <= d + 1e-7)
        })
        .collect::<Vec<_>>();
    if !defaults.is_empty() {
        let authored = defaults
            .iter()
            .map(|r| {
                let c =
                    baseline.captures(r["native_label"]["native_row"]["display_text"].as_str()?)?;
                let u = c
                    .get(2)
                    .map(|v| {
                        if v.as_str().eq_ignore_ascii_case("mm") || v.as_str() == "\u{6beb}\u{7c73}"
                        {
                            0.001
                        } else {
                            1.
                        }
                    })
                    .unwrap_or(unit);
                Some(c[1].parse::<f64>().ok()? * u)
            })
            .collect::<Option<Vec<_>>>()?;
        let side = authored_h_side(
            &normalized,
            tab["consensus_interval_rows"].as_array()?,
            &authored,
        )?;
        for r in &mut defaults {
            r["actual_source_global_default_top"] = json!(true);
        }
        for mut r in nearby {
            let Some(c) = r["native_label"]["native_row"]["display_text"]
                .as_str()
                .and_then(|t| h.captures(t))
            else {
                continue;
            };
            let u = c
                .get(2)
                .map(|v| {
                    if v.as_str().eq_ignore_ascii_case("mm") || v.as_str() == "\u{6beb}\u{7c73}" {
                        0.001
                    } else {
                        1.
                    }
                })
                .unwrap_or(unit);
            let Some(z) = c[1].parse::<f64>().ok().map(|v| v * u) else {
                continue;
            };
            if !authored.iter().any(|a| (*a - z).abs() < 1e-9) {
                r["actual_local_height_exception_not_applied"] = json!(true);
                defaults.push(r);
            }
        }
        return Some((side, defaults));
    }
    let (evidence, outside_band): (Vec<_>, Vec<_>) = nearby.into_iter().partition(|v| {
        serde_json::from_value::<[f64; 3]>(
            v["native_label"]["native_row"]["nominal_world_anchor_metres"].clone(),
        )
        .is_ok_and(|p| actual_title_band(bounds, anchor, [p[0], p[1]]))
    });
    let authored_height = |r: &Value| {
        let t = r["native_label"]["native_row"]["display_text"].as_str()?;
        let c = h.captures(t)?;
        let u = c
            .get(2)
            .map(|v| {
                if v.as_str().eq_ignore_ascii_case("mm") || v.as_str() == "\u{6beb}\u{7c73}" {
                    0.001
                } else {
                    1.
                }
            })
            .unwrap_or(unit);
        Some(c[1].parse::<f64>().ok()? * u)
    };
    let authored = evidence
        .iter()
        .filter_map(authored_height)
        .collect::<Vec<_>>();
    // A distinct H elsewhere within this plan's unique source association
    // may describe a different local level (e.g. roof plant room). Do not
    // apply one full-plan top until that local extent is identified.
    if outside_band
        .iter()
        .filter_map(authored_height)
        .any(|z| !authored.iter().any(|a| (*a - z).abs() < 1e-9))
    {
        return None;
    }
    let side = authored_h_side(
        &normalized,
        tab["consensus_interval_rows"].as_array()?,
        &authored,
    )?;
    Some((side, evidence))
}
fn actual_scope_key_z(table: &Value, key: &str) -> Option<f64> {
    let rows = table["consensus_level_rows"]
        .as_array()?
        .iter()
        .filter(|r| {
            r["level_key"] == key
                && r["table_role"] == "structural_elevation"
                && r["state"] == "consistent_source_table_elevation"
        })
        .collect::<Vec<_>>();
    let [row] = rows.as_slice() else { return None };
    row["nominal_elevation_m"]
        .as_f64()
        .filter(|v| v.is_finite())
}
fn already_selected(selections: &[Value], scope: &Value, top: f64, table: &Value) -> bool {
    selections.iter().any(|s| {
        s["sheet_grid_candidate_id"] == *scope
            && s["vertical_level_binding"]["upper_level_key"]
                .as_str()
                .and_then(|k| actual_scope_key_z(table, k))
                .is_some_and(|z| (z - top).abs() < 1e-9)
    })
}
fn auto_source_assumption(source_refs: Vec<Value>, selection: &Value, summary: &str) -> Value {
    let mut a = serde_json::to_value(SourceAssumption::new(
        SourceResolutionMode::AutonomousComplete,
        SourceAssumptionBasis::SourceSupportedInference,
        source_refs,
        summary.to_owned(),
    ))
    .expect("source assumption");
    a["source_scope_id"] = selection["sheet_grid_candidate_id"].clone();
    a["logical_level_instance"] = selection["logical_level_instance"].clone();
    a["datum_key"] = selection["vertical_level_binding"]["upper_level_key"].clone();
    a["native_geometry_written"] = json!(false);
    a["assumption_stage"] = json!("source_plan_pending_native_execution");
    a
}
/// The ordinary source table already supplies actual named datum rows and
/// adjacent interval-height witnesses, even when it does not emit interval
/// requests. Keep the actual named keys rather than synthesizing floor indexes.
fn named_adjacent_height(tab: &Value, key: &str) -> Option<(String, Value)> {
    let upper = actual_scope_key_z(tab, key)?;
    let mut actual = Vec::new();
    for table in tab["actual_tables"].as_array()? {
        if table["table_role"] != "structural_elevation" {
            continue;
        }
        for edge in table["adjacent_height_evidence"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if edge["to"] != key {
                continue;
            }
            let from = edge["from"].as_str()?;
            let lower = actual_scope_key_z(tab, from)?;
            let height = edge["nominal_storey_height_m"].as_f64()?;
            let residual = edge["actual_difference_residual_m"].as_f64()?;
            if upper <= lower || (upper - lower - height).abs() > 1e-6 || residual > 1e-6 {
                return None;
            }
            actual.push((from.to_owned(), edge.clone()));
        }
    }
    let (lower, evidence) = actual.first()?.clone();
    if actual.iter().any(|(k, _)| k != &lower) {
        return None;
    }
    Some((lower, evidence))
}
fn local_role_notes(inv: &Value, scopes: &[&Value], scope: &Value, pattern: &Regex) -> Vec<Value> {
    let Ok(b) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()) else {
        return Vec::new();
    };
    // Drawing notes frequently sit beside a plan, not inside its title strip.
    // Keep the unique closest source scope and a scale-relative local extent.
    let radius = (b[2] - b[0]).hypot(b[3] - b[1]);
    notes(inv, scopes, scope, pattern)
        .into_iter()
        .filter(|r| {
            r["distance_to_candidate_grid_m"]
                .as_f64()
                .is_some_and(|d| d <= radius)
        })
        .collect()
}
fn auto_named_table_horizontal(
    inv: &Value,
    scopes: &[&Value],
    tab: &Value,
    beams: &mut Vec<Value>,
    slabs: &mut Vec<Value>,
    candidates: &mut Vec<Value>,
) -> Vec<Value> {
    let plan_ref=Regex::new(r"(?i)(?:\u{677f}\u{9762}\u{6807}\u{9ad8}[^\r\n]{0,100}Hs[^\r\n]{0,40}\u{8be6}(?:\u{89c1})?\s*\u{5c42}\u{9ad8}\u{8868}|slab\s+(?:top|surface)\s+elevation[^\r\n]{0,80}Hs[^\r\n]{0,50}(?:level|storey)\s+table)").unwrap();
    let beam_ref=Regex::new(r"(?i)(?:\u{6881}\u{9876}\u{6807}\u{9ad8}\s*Hs[^\r\n]{0,50}\u{8be6}(?:\u{89c1})?\s*(?:\u{672c}\u{5c42})?\u{7ed3}\u{6784}\u{5e73}\u{9762}(?:\u{5e03}\u{7f6e})?\u{56fe}|beam\s+top\s+elevation\s+Hs[^\r\n]{0,50}(?:see|refer to)[^\r\n]{0,30}structural\s+plan)").unwrap();
    let slab_ref=Regex::new(r"(?i)(?:\u{677f}\u{539a}[^\r\n]{0,30}\u{6807}\u{9ad8}[^\r\n]{0,30}\u{8be6}(?:\u{89c1})?\s*(?:\u{5bf9}\u{5e94}\u{697c}\u{5c42})?\u{7ed3}\u{6784}\u{5e73}\u{9762}(?:\u{5e03}\u{7f6e})?\u{56fe}|slab\s+thickness[^\r\n]{0,40}elevation[^\r\n]{0,40}(?:see|refer to)[^\r\n]{0,30}structural\s+plan)").unwrap();
    let mut assumptions = Vec::new();
    for row in tab["consensus_level_rows"].as_array().into_iter().flatten() {
        let Some(key) = row["level_key"].as_str() else {
            continue;
        };
        if row["table_role"] != "structural_elevation"
            || row["state"] != "consistent_source_table_elevation"
        {
            continue;
        }
        // A named ridge/roof datum alone does not establish a planar roof.
        // This fallback only selects ordinary named floor/attic plans.
        if !(key.starts_with("floor_") || key == "attic") {
            continue;
        }
        let Some(z) = actual_scope_key_z(tab, key) else {
            continue;
        };
        let Some((lower, edge)) = named_adjacent_height(tab, key) else {
            continue;
        };
        let Some((plan, pt)) = auto_choose(scopes, key, "plan") else {
            continue;
        };
        let pnotes = local_role_notes(inv, scopes, plan, &plan_ref);
        if pnotes.is_empty() {
            continue;
        }
        for (class, pattern) in [("beam", &beam_ref), ("slab", &slab_ref)] {
            let Some((dim, dt)) = auto_choose(scopes, key, class) else {
                continue;
            };
            let dnotes = local_role_notes(inv, scopes, dim, pattern);
            if dnotes.is_empty() {
                continue;
            }
            let target = if class == "beam" {
                &mut *beams
            } else {
                &mut *slabs
            };
            if already_selected(target, &plan["sheet_grid_candidate_id"], z, tab) {
                continue;
            }
            let mut selection = json!({"source_id":"structural","sheet_grid_candidate_id":plan["sheet_grid_candidate_id"],"owner_nominal_level_m":z,
                "nominal_level_basis":"source_structural_interval_upper","logical_level_instance":key,"allowed_classes":[class],
                "dimension_evidence_scope_ids":if plan["sheet_grid_candidate_id"]==dim["sheet_grid_candidate_id"]{vec![]}else{vec![dim["sheet_grid_candidate_id"].clone()]},
                "derive_source_slab_panels":class=="slab","vertical_level_binding":{"mode":"top_structure_level","lower_level_key":lower,"upper_level_key":key}});
            let mut refs = pnotes
                .iter()
                .cloned()
                .chain(dnotes.iter().cloned())
                .chain([pt.clone(), dt.clone(), edge.clone()])
                .collect::<Vec<_>>();
            if class == "slab" {
                // The same named structural layout supplies the slab domain.
                // Use actual registered beam dimensions only if that same
                // named beam reinforcement sheet refers to this source layout.
                if let Some((beam, bt)) = auto_choose(scopes, key, "beam") {
                    let bnotes = local_role_notes(inv, scopes, beam, &beam_ref);
                    if !bnotes.is_empty() {
                        let beam_id = &beam["sheet_grid_candidate_id"];
                        let ids = selection["dimension_evidence_scope_ids"]
                            .as_array_mut()
                            .unwrap();
                        if beam_id != &plan["sheet_grid_candidate_id"] && !ids.contains(beam_id) {
                            ids.push(beam_id.clone());
                        }
                        refs.extend(bnotes);
                        refs.push(bt.clone());
                    }
                }
            }
            let a=auto_source_assumption(refs,&selection,
                "Registered structural layout explicitly binds baseline Hs to the actual named level table; the corresponding member reinforcement plan refers to this layout. Nominal top is the authored named datum; local relative heights and exclusions remain source-dependent.");
            candidates.push(json!({"state":"autonomous_named_structural_table_top_inferred","selection":selection,"actual_height_evidence":edge,"source_assumption":a}));
            target.push(selection);
            assumptions.push(a);
        }
    }
    assumptions
}
/// A drawing-wide baseline "unless noted otherwise" is not an arbitrary
/// local condition. In autonomous draft mode only, keep its local exceptions
/// explicit and require one exact structural table side.
fn authored_default_top_note(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    let rest = [
        "\u{9664}\u{7279}\u{6b8a}\u{6ce8}\u{660e}\u{5916}",
        "\u{9664}\u{6ce8}\u{660e}\u{5916}",
        "\u{9664}\u{6807}\u{6ce8}\u{5916}",
        "unless noted otherwise",
        "except as noted",
    ]
    .iter()
    .find_map(|prefix| lower.strip_prefix(*prefix));
    rest.is_some_and(|r| {
        let r = r
            .trim_start_matches(['\u{ff0c}', ',', ':', ' '])
            .trim_start();
        unconditional_top_note(r)
    })
}
fn default_source_table_side(explicit: &[Value], iv: &Value) -> Option<&'static str> {
    // Multiple recorded top defaults are a real conflict, even when each is
    // individually close to a table endpoint (e.g. two roof planes).
    if explicit.iter().any(|r| {
        let text = r["native_label"]["native_row"]["display_text"]
            .as_str()
            .unwrap_or("");
        r["unconditional_top_note"] != true && !authored_default_top_note(text)
    }) {
        return None;
    }
    let values = explicit
        .iter()
        .filter_map(|r| r["capture"].as_str()?.parse::<f64>().ok())
        .filter(|z| z.is_finite())
        .map(|z| if z == 0. { 0f64.to_bits() } else { z.to_bits() })
        .collect::<BTreeSet<_>>();
    if values.len() != 1 {
        return None;
    }
    let z = f64::from_bits(*values.iter().next()?);
    let mut matching = ["lower", "upper"].into_iter().filter(|side| {
        iv[format!("{side}_elevation_m")]
            .as_f64()
            .is_some_and(|v| (v - z).abs() < 1e-9)
    });
    let s = matching.next()?;
    matching.next().is_none().then_some(s)
}
fn auto_default_table_horizontal(
    candidates: &mut Vec<Value>,
    scopes: &[&Value],
    tab: &Value,
    owner: &Value,
    beams: &mut Vec<Value>,
    slabs: &mut Vec<Value>,
) -> Vec<Value> {
    // Only an explicitly authored same-source baseline with an actual table
    // equality may establish the side for repeated H-based scope titles.
    let snapshots = candidates
        .iter()
        .filter(|r| r["combined_role_scope"] == false && r["interval"].is_object())
        .cloned()
        .collect::<Vec<_>>();
    let direct = snapshots
        .iter()
        .filter_map(|c| {
            Some((
                default_source_table_side(c["explicit_top_notes"].as_array()?, &c["interval"])?,
                c,
            ))
        })
        .collect::<Vec<_>>();
    let sides = direct.iter().map(|(s, _)| *s).collect::<BTreeSet<_>>();
    let anchor = if sides.len() == 1 {
        sides.iter().next().copied()
    } else {
        None
    };
    let mut assumptions = Vec::new();
    for c in &snapshots {
        let Some(key) = c["interval_key"].as_str() else {
            continue;
        };
        let iv = &c["interval"];
        let Some(explicit) = c["explicit_top_notes"].as_array() else {
            continue;
        };
        let Some(pnotes) = c["plan_H_table_notes"].as_array() else {
            continue;
        };
        let Some(bnotes) = c["beam_H_table_notes"].as_array() else {
            continue;
        };
        let ownside = default_source_table_side(explicit, iv);
        let side = ownside.or_else(|| {
            if explicit.is_empty() && !pnotes.is_empty() && !bnotes.is_empty() {
                anchor
            } else {
                None
            }
        });
        let Some(side) = side else {
            continue;
        };
        let Some(top) = iv[format!("{side}_level_key")].as_str() else {
            continue;
        };
        let Some(z) = actual_scope_key_z(tab, top) else {
            continue;
        };
        let groups = owner["owner_hints"]["finished_level_elevations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| {
                crate::dxf_case_input::plan_level_key(x["label"].as_str().unwrap_or("")).as_deref()
                    == Some(key)
            })
            .filter_map(|x| x["elevation_m"].as_f64().map(f64::to_bits))
            .collect::<BTreeSet<_>>();
        let own = groups.len() == 1;
        let Some(group) = (if own {
            groups.iter().next().copied().map(f64::from_bits)
        } else {
            iv["lower_elevation_m"].as_f64()
        }) else {
            continue;
        };
        for class in ["beam", "slab"] {
            if class == "slab"
                && (pnotes.is_empty()
                    || c["explicit_slab_top_notes"]
                        .as_array()
                        .is_none_or(|v| !v.is_empty()))
            {
                continue;
            }
            let target = if class == "beam" {
                &mut *beams
            } else {
                &mut *slabs
            };
            if already_selected(target, &c["plan"]["sheet_grid_candidate_id"], z, tab) {
                continue;
            }
            let mut selection =
                make_selection(&c["plan"], &c["beam"], iv, group, own, top, key, class);
            if class == "slab" {
                if let Some((s, _)) = auto_choose(scopes, key, "slab") {
                    let ids = selection["dimension_evidence_scope_ids"]
                        .as_array_mut()
                        .unwrap();
                    if !ids.contains(&s["sheet_grid_candidate_id"]) {
                        ids.push(s["sheet_grid_candidate_id"].clone());
                    }
                }
            }
            let refs = explicit
                .iter()
                .cloned()
                .chain(pnotes.iter().cloned())
                .chain(bnotes.iter().cloned())
                .chain(direct.iter().flat_map(|(_, c)| {
                    c["explicit_top_notes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .cloned()
                }))
                .chain([c["plan_title"].clone(), c["beam_title"].clone()])
                .collect();
            let a=auto_source_assumption(refs,&selection,"Authored source baseline H applies except explicitly marked local exceptions. The registered plan and reinforcement scope use the same source table convention, anchored by a directly stated exact datum. Nominal baseline is editable; local height exceptions require independent geometry binding and are not certified by this baseline.");
            candidates.push(json!({"state":"autonomous_source_default_H_table_top_inferred","interval_key":key,"selection":selection,"source_assumption":a,"actual_local_exceptions_resolved_by_baseline":false}));
            target.push(selection);
            assumptions.push(a);
        }
    }
    assumptions
}
/// A self-contained, registered member plan does not need a separate layout
/// and reinforcement pair. Bind its actual role-specific top note to the
/// named structural level. The normal native extraction still determines
/// which closed members or slab profiles can actually be authored.
fn auto_role_local_horizontal(
    inv: &Value,
    scopes: &[&Value],
    tab: &Value,
    beams: &mut Vec<Value>,
    slabs: &mut Vec<Value>,
    candidates: &mut Vec<Value>,
) -> Vec<Value> {
    let mut assumptions = Vec::new();
    let ordinary = |key: &str| key.starts_with("floor_") || key == "attic" || key == "roof";
    let mut targets = Vec::new();
    for row in tab["consensus_level_rows"].as_array().into_iter().flatten() {
        if row["state"] != "consistent_source_table_elevation"
            || row["table_role"] != "structural_elevation"
        {
            continue;
        }
        let Some(key) = row["level_key"].as_str().filter(|k| ordinary(k)) else {
            continue;
        };
        targets.push((key, key, row, None));
    }
    for iv in tab["consensus_interval_rows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if iv["state"] != "consistent_source_structural_interval" {
            continue;
        }
        let Some(named) = iv["interval_key"].as_str().filter(|k| ordinary(k)) else {
            continue;
        };
        for side in ["lower_level_key", "upper_level_key"] {
            let Some(key) = iv[side].as_str() else {
                continue;
            };
            targets.push((named, key, iv, iv["lower_level_key"].as_str()));
        }
    }
    for (named, key, row, lower_key) in targets {
        let Some(z) = actual_scope_key_z(tab, key) else {
            continue;
        };
        for role in ["beam", "slab"] {
            let target = if role == "beam" {
                &mut *beams
            } else {
                &mut *slabs
            };
            if target.iter().any(|s| {
                s["vertical_level_binding"]["upper_level_key"]
                    .as_str()
                    .and_then(|k| actual_scope_key_z(tab, k))
                    .is_some_and(|v| (v - z).abs() < 1e-9)
            }) {
                continue;
            }
            let mut options = Vec::new();
            for scope in scopes {
                let titles = scope["title_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|t| {
                        let text = t["raw_text"].as_str().unwrap_or("");
                        // Do not infer a roof slab from a generic roof layout; a role-specific slab/combined sheet must exist.
                        if named == "roof"
                            && role == "slab"
                            && auto_role_title(text, role).is_none()
                            && title_role(text, "combined").is_none()
                        {
                            return false;
                        }
                        let direct = auto_role_title(text, role)
                            .or_else(|| title_role(text, "combined"))
                            .or_else(|| auto_role_title(text, "plan"));
                        direct.is_some_and(|normalized| {
                            crate::dxf_case_input::actual_plan_title_matches(&normalized, named)
                        })
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                if titles.is_empty() {
                    continue;
                }
                let role_pattern = if role == "beam" {
                    r"(?:\u{6881}\u{9876}|beam\s+top)"
                } else {
                    r"(?:\u{677f}\u{9762}|slab\s+(?:top|surface))"
                };
                let numeric=Regex::new(&format!(r"(?i){role_pattern}\s*(?:\u{{57fa}}\u{{51c6}})?\s*(?:\u{{6807}}\u{{9ad8}}|datum|elevation)?\s*(?:\u{{5747}}\u{{4e3a}}|\u{{4e3a}}|is|[:：])?\s*(?:H\s*[=＝]\s*)?([+-]?\d+(?:\.\d+)?)\s*(mm|m|\u{{6beb}}\u{{7c73}}|\u{{7c73}})?")).unwrap();
                let explicit = local_role_notes(inv, scopes, scope, &numeric);
                let units = tab["actual_tables"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|r| r["table_role"] == "structural_elevation")
                    .filter_map(|r| r["source_unit_to_metres"].as_f64().map(f64::to_bits))
                    .collect::<BTreeSet<_>>();
                let unit =
                    (units.len() == 1).then(|| f64::from_bits(*units.iter().next().unwrap()));
                let baseline = explicit
                    .into_iter()
                    .filter(|r| {
                        r["native_label"]["native_row"]["display_text"]
                            .as_str()
                            .is_some_and(|text| {
                                (unconditional_top_note(text) || authored_default_top_note(text))
                                    && numeric.captures_iter(text).count() == 1
                            })
                    })
                    .collect::<Vec<_>>();
                let values = baseline
                    .iter()
                    .map(|r| {
                        let text = r["native_label"]["native_row"]["display_text"].as_str()?;
                        let c = numeric.captures(text)?;
                        // Follow authored numeric units; otherwise use an actual
                        // unique structural table unit, not a guessed drawing scale.
                        let scale = c
                            .get(2)
                            .map(|m| {
                                if m.as_str().eq_ignore_ascii_case("mm")
                                    || m.as_str() == "\u{6beb}\u{7c73}"
                                {
                                    0.001
                                } else {
                                    1.
                                }
                            })
                            .or(unit)?;
                        let n = c[1].parse::<f64>().ok()? * scale;
                        n.is_finite()
                            .then_some(if n == 0. { 0f64.to_bits() } else { n.to_bits() })
                    })
                    .collect::<Option<BTreeSet<_>>>();
                let Some(values) = values else {
                    continue;
                };
                if values.len() != 1
                    || !values.iter().all(|v| (f64::from_bits(*v) - z).abs() < 1e-9)
                {
                    continue;
                }
                options.push((*scope, titles, baseline));
            }
            if options.len() != 1 {
                if !options.is_empty() {
                    candidates.push(json!({"state":"role_local_named_datum_competing_scopes","datum_key":key,"role":role,"actual_candidate_scope_ids":options.iter().map(|(s,_,_)|&s["sheet_grid_candidate_id"]).collect::<Vec<_>>() }));
                }
                continue;
            }
            let (scope, titles, baseline) = options.pop().unwrap();
            let mut binding = json!({"mode":"top_structure_level","upper_level_key":key});
            if let Some(lower) = lower_key {
                binding["lower_level_key"] = json!(lower);
            } else if let Some((lower, _)) = named_adjacent_height(tab, key) {
                binding["lower_level_key"] = json!(lower);
            }
            let selection = json!({"source_id":"structural","sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"owner_nominal_level_m":z,"nominal_level_basis":"source_structural_interval_upper","logical_level_instance":named,"allowed_classes":[role],"derive_source_slab_panels":role=="slab","vertical_level_binding":binding});
            let refs = titles
                .into_iter()
                .chain(baseline)
                .chain([row.clone()])
                .collect();
            let a=auto_source_assumption(refs,&selection,"Independent registered member plan with its own actual role and unique upper-elevation baseline matching the named structural datum. Only source-supported native member geometry is eligible; roof shape and local exceptions remain independent.");
            candidates.push(json!({"state":"autonomous_role_local_named_datum","selection":selection,"source_assumption":a}));
            target.push(selection);
            assumptions.push(a);
        }
    }
    assumptions
}
fn auto_source_horizontal(
    inv: &Value,
    scopes: &[&Value],
    tab: &Value,
    owner: &Value,
    beams: &mut Vec<Value>,
    slabs: &mut Vec<Value>,
    candidates: &mut Vec<Value>,
) -> Vec<Value> {
    let mut assumptions = Vec::new();
    let link=Regex::new(r"(?i)(?:\u{6881}\s*\u{5b9a}\u{4f4d}\s*\u{8be6}\s*\u{7ed3}\u{6784}\u{5e73}\u{9762}|beam\s+(?:layout|positioning)\s+(?:see|refer to)\s+(?:the\s+)?structural\s+plan)").unwrap();
    for iv in tab["consensus_interval_rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["state"] == "consistent_source_structural_interval")
    {
        let Some(key) = iv["interval_key"].as_str() else {
            continue;
        };
        let Some((plan, pt)) = auto_choose(scopes, key, "plan") else {
            continue;
        };
        let Some((side, h)) = auto_scope_plan_notes(inv, scopes, plan, tab, pt) else {
            continue;
        };
        let Some(top_key) = iv[format!("{side}_level_key")].as_str() else {
            continue;
        };
        let Some(z) = actual_scope_key_z(tab, top_key) else {
            continue;
        };
        let groups = owner["owner_hints"]["finished_level_elevations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| {
                crate::dxf_case_input::plan_level_key(x["label"].as_str().unwrap_or("")).as_deref()
                    == Some(key)
            })
            .filter_map(|x| x["elevation_m"].as_f64().map(f64::to_bits))
            .collect::<BTreeSet<_>>();
        let own = groups.len() == 1;
        let Some(group) = (if own {
            groups.iter().next().copied().map(f64::from_bits)
        } else {
            iv["lower_elevation_m"].as_f64()
        }) else {
            continue;
        };
        let mut linked_beam = None;
        let mut linked_beam_evidence = Vec::new();
        if let Some((beam, bt)) = auto_choose(scopes, key, "beam") {
            let notes = notes(inv, scopes, beam, &link);
            if !notes.is_empty() {
                linked_beam = Some(beam);
                linked_beam_evidence.extend(notes.iter().cloned());
                linked_beam_evidence.push(bt.clone());
            }
            if !notes.is_empty()
                && !already_selected(beams, &plan["sheet_grid_candidate_id"], z, tab)
            {
                let selection = make_selection(plan, beam, iv, group, own, top_key, key, "beam");
                let a=auto_source_assumption(h.iter().cloned().chain(notes.iter().cloned()).chain([pt.clone(),bt.clone()]).collect(),&selection,
                    "The registered structural plan declares a source H matching its named table interval; the corresponding beam sheet explicitly refers to that plan for positioning. Nominal beam top follows this source plan datum; separately authored local height exceptions remain unresolved, not applied to all members.");
                candidates.push(json!({"state":"autonomous_source_plan_top_inferred","interval_key":key,"beam_selection":selection,"source_assumption":a}));
                assumptions.push(a);
                beams.push(selection);
            }
        }
        if !already_selected(slabs, &plan["sheet_grid_candidate_id"], z, tab)
            && pt["raw_text"]
                .as_str()
                .is_some_and(|t| t.contains("\u{677f}") || t.to_ascii_lowercase().contains("slab"))
        {
            // Slab panel boundaries use the actual observed widths of the
            // corresponding beam source, not proximity-only parallel curves.
            let selection = make_selection(
                plan,
                linked_beam.unwrap_or(plan),
                iv,
                group,
                own,
                top_key,
                key,
                "slab",
            );
            let a=auto_source_assumption(h.iter().cloned().chain([pt.clone()]).chain(linked_beam_evidence).collect(),&selection,
                "The registered slab structural plan declares H matching the exact named structural table interval; nominal slab top follows the source plan datum; separately authored local height exceptions remain unresolved, not applied to all panels.");
            candidates.push(json!({"state":"autonomous_source_plan_top_inferred","interval_key":key,"slab_selection":selection,"source_assumption":a}));
            assumptions.push(a);
            slabs.push(selection);
        }
    }
    assumptions.extend(auto_default_table_horizontal(
        candidates, scopes, tab, owner, beams, slabs,
    ));
    assumptions.extend(auto_named_table_horizontal(
        inv, scopes, tab, beams, slabs, candidates,
    ));

    // Existing independently source-bound explicit adjacent-title / shared
    // elevation rows already preserve source role, unit and scope identity.
    for (field, kind) in [
        ("explicit_beam_plan_elevation_candidates", "beam"),
        ("explicit_slab_plan_elevation_candidates", "slab"),
        (
            "explicit_shared_structural_plan_elevation_candidates",
            "shared",
        ),
    ] {
        for v in tab[field].as_array().into_iter().flatten() {
            let role = if kind == "shared" {
                if v["state"] != "nominal_shared_structural_plan_elevation_candidate" {
                    continue;
                }
                match v["datum_role"].as_str() {
                    Some("nominal_structural_beam_top") => "beam",
                    Some("nominal_structural_floor_plan_elevation") => "slab",
                    _ => continue,
                }
            } else {
                if v["state"] != format!("nominal_structural_{kind}_plan_elevation_candidate") {
                    continue;
                }
                kind
            };
            let Some(key) = v["level_key"].as_str() else {
                continue;
            };
            let Some(z) = actual_scope_key_z(tab, key) else {
                continue;
            };
            if !v["elevation_m"]
                .as_f64()
                .is_some_and(|e| (e - z).abs() < 1e-9)
            {
                continue;
            }
            let Some(scope) = scopes
                .iter()
                .find(|s| s["sheet_grid_candidate_id"] == v["source_scope_id"])
            else {
                continue;
            };
            let selected = if role == "beam" {
                &mut *beams
            } else {
                &mut *slabs
            };
            if already_selected(selected, &scope["sheet_grid_candidate_id"], z, tab) {
                continue;
            }
            let selection = json!({"source_id":"structural","sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"owner_nominal_level_m":z,
                "nominal_level_basis":"source_structural_interval_upper","logical_level_instance":key,"allowed_classes":[role],
                "derive_source_slab_panels":role=="slab","vertical_level_binding":{"mode":"top_structure_level","upper_level_key":key}});
            let a=auto_source_assumption(vec![v.clone()],&selection,"Use the actual registered role-specific source plan elevation as nominal member top; physical finished-floor correspondence remains separate.");
            candidates.push(json!({"state":"autonomous_scope_bound_plan_datum","actual_source_plan_datum":v,"selection":selection,"source_assumption":a}));
            assumptions.push(a);
            selected.push(selection);
        }
    }
    assumptions.extend(auto_role_local_horizontal(
        inv, scopes, tab, beams, slabs, candidates,
    ));
    assumptions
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
    let source_assumptions = if req.source_resolution_mode.permits_autonomous_draft() {
        auto_source_horizontal(
            &inv,
            &scopes,
            &tab,
            &owner,
            &mut beams,
            &mut slabs,
            &mut candidates,
        )
    } else {
        vec![]
    };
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
        let mut slab_request = draft("slab-draft", &slabs);
        if req.source_resolution_mode.permits_autonomous_draft() {
            slab_request["source_resolution_mode"] = json!(req.source_resolution_mode);
        }
        save(&req.out.join("slab-request.json"), &slab_request)?;
    }
    let mut result = json!({"schema":"tomoai.dxf-case-horizontal-plan/1","state":if beams.is_empty() && slabs.is_empty(){"unresolved"}else{"nominal_source_selections_ready"},"beam_selections":beams.len(),"slab_selections":slabs.len(),
        "actual_source_registration_sha256":req.registration_sha256,"source_level_table_sha256":req.level_table_sha256,"source_plane_candidates":candidates,"same_source_direct_table_side":anchor,
        "native_geometry_written":false,"physical_registration_verified":false,"measurement_verified":false,"provider_calls":0});
    if !source_assumptions.is_empty() {
        result["source_resolution_mode"] = json!(req.source_resolution_mode);
        result["source_assumptions"] = json!(source_assumptions);
    }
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
    #[test]
    fn autonomous_default_top_is_not_a_local_condition_or_conflicting_planes() {
        let note = |raw: &str, z: &str| json!({"capture":z,"unconditional_top_note":false,"native_label":{"native_row":{"display_text":raw}}});
        let iv = json!({"lower_elevation_m":2.75,"upper_elevation_m":5.9});
        let a = note("Unless noted otherwise, beam top H=2.75", "2.75");
        let b = note("Unless noted otherwise, beam top H=5.9", "5.9");
        let local = note("If at local stair, beam top H=2.75", "2.75");
        assert_eq!(default_source_table_side(&[a.clone()], &iv), Some("lower"));
        assert!(default_source_table_side(&[a, b], &iv).is_none());
        assert!(default_source_table_side(&[local], &iv).is_none());
    }
    #[test]
    fn authored_corner_baseline_keeps_local_raised_height_exception() {
        let title = json!({"source":{"handle":"title"},"occurrence_path":[],"raw_text":"\u{5c4b}\u{9762}\u{5c42}\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{53ca}\u{677f}\u{914d}\u{7b4b}\u{56fe}","anchor_xy_m":[6.,-2.]});
        let scope = json!({"sheet_grid_candidate_id":"main","grid_bounds_xy_m":[0.,0.,20.,16.],"title_candidates":[title.clone()]});
        let other = json!({"sheet_grid_candidate_id":"other","grid_bounds_xy_m":[40.,0.,60.,16.],"title_candidates":[{"raw_text":"third floor structural plan","source":{"handle":"otherTitle"},"anchor_xy_m":[46.,-2.]}]});
        let row = |t: &str, x: f64, y: f64| json!({"native_row":{"display_text":t,"nominal_world_anchor_metres":[x,y,0.]}});
        let inv = json!({"native_label_evidence":{"labels":[row("2.\u{9664}\u{6ce8}\u{660e}\u{5916}\u{ff0c}\u{677f}\u{9762}\u{6807}\u{9ad8}\u{5747}\u{4e3a}\u{7ed3}\u{6784}\u{57fa}\u{51c6}\u{697c}\u{9762}\u{6807}\u{9ad8}H=9.2\u{3002}",22.,-1.),row("H=9.2",10.,-1.),row("H=11.8",22.,8.)]}});
        let tab = json!({"actual_tables":[{"table_role":"structural_elevation","source_unit_to_metres":1.}],
            "consensus_interval_rows":[{"interval_key":"roof","state":"consistent_source_structural_interval","lower_elevation_m":9.2,"upper_elevation_m":11.8}]});
        let (side, refs) =
            auto_scope_plan_notes(&inv, &[&scope, &other], &scope, &tab, &title).unwrap();
        assert_eq!(side, "lower");
        assert!(refs
            .iter()
            .any(|r| r["actual_source_global_default_top"] == true));
        assert!(refs
            .iter()
            .any(|r| r["actual_local_height_exception_not_applied"] == true));
    }
    #[test]
    fn actual_named_height_needs_real_adjacent_source_witness() {
        let mut tab = json!({"consensus_level_rows":[
            {"level_key":"floor_2","nominal_elevation_m":4.1,"table_role":"structural_elevation","state":"consistent_source_table_elevation"},
            {"level_key":"floor_3","nominal_elevation_m":7.6,"table_role":"structural_elevation","state":"consistent_source_table_elevation"}],
            "actual_tables":[{"table_role":"structural_elevation","adjacent_height_evidence":[{"from":"floor_2","to":"floor_3","nominal_storey_height_m":3.5,"actual_difference_residual_m":0}]}]});
        assert_eq!(named_adjacent_height(&tab, "floor_3").unwrap().0, "floor_2");
        tab["actual_tables"][0]["adjacent_height_evidence"][0]["nominal_storey_height_m"] =
            json!(3.2);
        assert!(named_adjacent_height(&tab, "floor_3").is_none());
    }
    #[test]
    fn title_strip_datum_uses_actual_grid_edge_and_source_title_depth() {
        let bounds = [0., 0., 20., 16.];
        assert!(actual_title_band(bounds, [6., -2.], [14., -1.]));
        assert!(actual_title_band(bounds, [6., -2.], [14., 3.]));
        assert!(!actual_title_band(bounds, [6., -2.], [14., -3.]));
        assert!(!actual_title_band(bounds, [6., -2.], [21., -1.]));
        assert!(!actual_title_band(bounds, [6., -2.], [14., 18.]));
    }
    #[test]
    fn authored_shared_plan_h_requires_the_complete_named_source_set() {
        let rows = vec![
            json!({"state":"consistent_source_structural_interval","interval_key":"floor_2","lower_elevation_m":3.2,"upper_elevation_m":6.4}),
            json!({"state":"consistent_source_structural_interval","interval_key":"floor_3","lower_elevation_m":6.4,"upper_elevation_m":9.6}),
            json!({"state":"consistent_source_structural_interval","interval_key":"floor_4","lower_elevation_m":9.6,"upper_elevation_m":12.8}),
        ];
        let t=auto_role_title("\u{4e8c}\u{5c42}~\u{56db}\u{5c42}\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{53ca}\u{677f}\u{914d}\u{7b4b}\u{56fe}","plan").unwrap();
        assert_eq!(authored_h_side(&t, &rows, &[3.2, 6.4, 9.6]), Some("lower"));
        assert_eq!(authored_h_side(&t, &rows, &[6.4, 9.6, 12.8]), Some("upper"));
        assert_eq!(authored_h_side(&t, &rows, &[6.4, 9.6]), None);
        assert_eq!(authored_h_side(&t, &rows, &[3.2, 6.4, 9.6, 12.8]), None);
    }
    #[test]
    fn horizontal_layout_excludes_vertical_member_titles() {
        let member = "基础顶~三层板面墙柱结构平面图";
        let layout = "三层结构平面布置图";
        assert!(title_role(member, "plan").is_none());
        assert!(auto_role_title(member, "plan").is_none());
        assert!(title_role("third floor wall and column structural plan", "plan").is_none());
        let wrong =
            json!({"title_candidates":[{"raw_text":member,"distance_to_grid_bounds_m":1.0}]});
        let right =
            json!({"title_candidates":[{"raw_text":layout,"distance_to_grid_bounds_m":2.0}]});
        let scopes = [&wrong, &right];
        assert!(choose(&scopes, "floor_3", "plan").is_none());
        assert_eq!(auto_choose(&scopes, "floor_3", "plan").unwrap().0, &right);
        assert!(title_role("三层梁板结构平面图", "combined").is_some());
    }
    #[test]
    #[ignore = "retained actual named structural source floor role evidence; no native write"]
    fn actual_retained_named_slab_beam_dimensions() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_SLAB_FIELD_CASE").unwrap());
        let request = root.join("horizontal-plan/slab-request.json");
        let req = read(&request, &digest_file(&request, u64::MAX).unwrap()).unwrap();
        let scoped = &req["scoped_registration"];
        let inv = scoped["inventories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["source_id"] == "structural")
            .unwrap();
        let inventory = read(
            &PathBuf::from(inv["inventory"].as_str().unwrap()),
            inv["inventory_sha256"].as_str().unwrap(),
        )
        .unwrap();
        let registration = read(
            &PathBuf::from(scoped["registration"].as_str().unwrap()),
            scoped["registration_sha256"].as_str().unwrap(),
        )
        .unwrap();
        let table = &scoped["level_table_receipt"];
        let levels = read(
            &PathBuf::from(table["path"].as_str().unwrap()),
            table["sha256"].as_str().unwrap(),
        )
        .unwrap();
        let scopes = registration["source_sheet_comparisons"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| {
                s["source_id"] == "structural" && s["comparison"]["nominal_mapping"].is_object()
            })
            .collect::<Vec<_>>();
        if let Some(key) = std::env::var_os("TOMOAI_ACTUAL_ROOF_BASELINE_SCOPE") {
            let key = key.to_string_lossy();
            let scope = *scopes
                .iter()
                .find(|s| s["sheet_grid_candidate_id"].as_str() == Some(key.as_ref()))
                .unwrap();
            let title = scope["title_candidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| {
                    t["raw_text"]
                        .as_str()
                        .is_some_and(|t| auto_role_title(t, "plan").is_some())
                })
                .unwrap();
            let (side, refs) =
                auto_scope_plan_notes(&inventory, &scopes, scope, &levels, title).unwrap();
            assert_eq!(side, "lower");
            assert!(refs
                .iter()
                .any(|r| r["actual_source_global_default_top"] == true));
            assert!(refs
                .iter()
                .any(|r| r["actual_local_height_exception_not_applied"] == true));
            eprintln!(
                "actual roof baseline side={side}, source witness count={}",
                refs.len()
            );
            return;
        }
        let (mut beam, mut slab, mut candidates) = (Vec::new(), Vec::new(), Vec::new());
        let _ = auto_named_table_horizontal(
            &inventory,
            &scopes,
            &levels,
            &mut beam,
            &mut slab,
            &mut candidates,
        );
        assert!(!slab.is_empty());
        for s in &slab {
            let b = beam
                .iter()
                .find(|b| {
                    b["logical_level_instance"] == s["logical_level_instance"]
                        && b["sheet_grid_candidate_id"] == s["sheet_grid_candidate_id"]
                })
                .unwrap();
            assert!(b["dimension_evidence_scope_ids"]
                .as_array()
                .unwrap()
                .iter()
                .all(|id| s["dimension_evidence_scope_ids"]
                    .as_array()
                    .unwrap()
                    .contains(id)));
            eprintln!(
                "actual named floor {} beam dimensions {} slab dimensions {}",
                s["logical_level_instance"],
                b["dimension_evidence_scope_ids"],
                s["dimension_evidence_scope_ids"]
            );
        }
    }
    #[test]
    #[ignore = "retained actual registration title scope; no native write or source scan"]
    fn actual_retained_horizontal_member_role() {
        let p =
            PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_HORIZONTAL_ROLE_REGISTRATION").unwrap());
        let key = std::env::var("TOMOAI_ACTUAL_HORIZONTAL_ROLE_KEY").unwrap();
        let expected = std::env::var("TOMOAI_ACTUAL_HORIZONTAL_ROLE_SCOPE").unwrap();
        let pin = digest_file(&p, u64::MAX).unwrap();
        let doc = read(&p, &pin).unwrap();
        let scopes = doc["source_sheet_comparisons"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| {
                s["source_id"] == "structural" && s["comparison"]["nominal_mapping"].is_object()
            })
            .collect::<Vec<_>>();
        let (selected, _) = auto_choose(&scopes, &key, "plan").unwrap();
        assert_eq!(selected["sheet_grid_candidate_id"], expected);
        assert_eq!(digest_file(&p, u64::MAX).unwrap(), pin);
    }
    #[test]
    #[ignore = "retained actual registered structural source plan request; no native writes or new source scan"]
    fn actual_retained_autonomous_horizontal_scope_datums() {
        let p = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_HORIZONTAL_AUTO_REQUEST").unwrap());
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_HORIZONTAL_AUTO_OUT").unwrap());
        let pin = digest_file(&p, u64::MAX).unwrap();
        let old = read(&p, &pin).unwrap();
        let scoped = &old["scoped_registration"];
        let mode_request = json!({"schema":"tomoai.dxf-case-horizontal-plan-request/1","native":old["native"],"native_sha256":old["native_sha256"],
            "registration":scoped["registration"],"registration_sha256":scoped["registration_sha256"],"level_table":scoped["level_table_receipt"]["path"],
            "level_table_sha256":scoped["level_table_receipt"]["sha256"],"inventories":scoped["inventories"]});
        fs::create_dir(&out).unwrap();
        let mut req = mode_request.clone();
        req["out"] = json!(out.join("strict"));
        let strict = run_horizontal_plan_request(&serde_json::to_vec(&req).unwrap()).unwrap();
        req["out"] = json!(out.join("autonomous"));
        req["source_resolution_mode"] = json!("autonomous_complete");
        let auto = run_horizontal_plan_request(&serde_json::to_vec(&req).unwrap()).unwrap();
        assert_eq!(auto["native_geometry_written"], false);
        assert!(
            auto["beam_selections"].as_u64().unwrap() > strict["beam_selections"].as_u64().unwrap()
        );
        assert!(auto["source_assumptions"]
            .as_array()
            .is_some_and(|v| !v.is_empty()
                && v.iter().all(|a| a["measurement_verified"] == false
                    && a["disposition"] == "autonomous_isolated_draft"
                    && a["source_scope_id"].is_string())));
        assert_eq!(digest_file(&p, u64::MAX).unwrap(), pin);
    }
}

#[cfg(test)]
mod role_local_horizontal_tests {
    use super::*;
    #[test]
    fn independent_named_beam_and_slab_scopes_do_not_need_pair() {
        let scope = |id: &str, x: f64, title: &str| json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":[x,0.,x+8.,8.],"title_candidates":[{"raw_text":title,"distance_to_grid_bounds_m":0.}]});
        let beam = scope("b", 0., "second floor beam reinforcement plan");
        let slab = scope("s", 30., "third floor slab reinforcement plan");
        let label = |x, text| json!({"native_row":{"display_text":text,"nominal_world_anchor_metres":[x,4.,0.]}});
        let inv = json!({"native_label_evidence":{"labels":[label(2.,"beam top elevation: 2800 mm"),label(32.,"slab top elevation: 6.1 m")]}});
        let tab = json!({"consensus_level_rows":[{"level_key":"floor_2","state":"consistent_source_table_elevation","table_role":"structural_elevation","nominal_elevation_m":2.8},{"level_key":"floor_3","state":"consistent_source_table_elevation","table_role":"structural_elevation","nominal_elevation_m":6.1}]});
        let (mut b, mut s, mut c) = (vec![], vec![], vec![]);
        let got = auto_role_local_horizontal(&inv, &[&beam, &slab], &tab, &mut b, &mut s, &mut c);
        assert_eq!(got.len(), 2);
        assert_eq!(b[0]["sheet_grid_candidate_id"], "b");
        assert_eq!(s[0]["sheet_grid_candidate_id"], "s");
        assert!(
            s[0]["derive_source_slab_panels"] == true
                && got.iter().all(|x| x["measurement_verified"] == false)
        );
    }
    #[test]
    #[ignore = "retained actual source scope and level receipt; no native source scan or construction"]
    fn actual_retained_role_local_horizontal() {
        let request = PathBuf::from(std::env::var("TOMOAI_ACTUAL_ROLE_LOCAL_REQUEST").unwrap());
        let req = read(
            &request,
            &std::env::var("TOMOAI_ACTUAL_ROLE_LOCAL_REQUEST_SHA").unwrap(),
        )
        .unwrap();
        let scoped = &req["scoped_registration"];
        let source = scoped["inventories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["source_id"] == "structural")
            .unwrap();
        let inv = read(
            &PathBuf::from(source["inventory"].as_str().unwrap()),
            source["inventory_sha256"].as_str().unwrap(),
        )
        .unwrap();
        let registration = read(
            &PathBuf::from(scoped["registration"].as_str().unwrap()),
            scoped["registration_sha256"].as_str().unwrap(),
        )
        .unwrap();
        let table = &scoped["level_table_receipt"];
        let levels = read(
            &PathBuf::from(table["path"].as_str().unwrap()),
            table["sha256"].as_str().unwrap(),
        )
        .unwrap();
        let scopes = registration["source_sheet_comparisons"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| {
                s["source_id"] == "structural" && s["comparison"]["nominal_mapping"].is_object()
            })
            .collect::<Vec<_>>();
        let (mut b, mut s, mut c) = (vec![], vec![], vec![]);
        let got = auto_role_local_horizontal(&inv, &scopes, &levels, &mut b, &mut s, &mut c);
        let min = std::env::var("TOMOAI_ACTUAL_ROLE_LOCAL_MIN")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(
            got.len() >= min,
            "actual role-local selections {} (beams {}, slabs {})",
            got.len(),
            b.len(),
            s.len()
        );
        assert!(got.iter().all(|x| x["measurement_verified"] == false));
    }
}
