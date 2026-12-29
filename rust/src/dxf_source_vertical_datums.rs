//! Cross-datum evidence from independent actual architectural elevation label
//! columns and authored structural rows. Never transforms existing geometry.
use crate::{
    dxf_sheet_registration::{load_inventory, InventoryPin},
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    architectural: InventoryPin,
    structural: InventoryPin,
    structural_level_table: PathBuf,
    structural_level_table_sha256: String,
    case_inputs: PathBuf,
    case_inputs_sha256: String,
    out: PathBuf,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn read(p: &Path, pin: &str) -> Result<Value> {
    if !p.is_absolute() || digest_file(p, u64::MAX)? != pin {
        return Err(bad("vertical source receipt pin differs"));
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| bad("vertical source receipt read"))?)
        .map_err(|_| bad("vertical source receipt JSON"))
}
#[derive(Clone)]
struct Mark {
    x: f64,
    base: f64,
    z: i64,
    key: Option<String>,
    evidence: Value,
}
fn named_key(raw: &str) -> Option<String> {
    let l = raw.trim().to_ascii_lowercase();
    if let Some(word) = l
        .strip_suffix(" floor")
        .or_else(|| l.strip_suffix(" storey"))
    {
        if let Some(n) = [
            "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
            "tenth",
        ]
        .iter()
        .position(|v| *v == word.trim())
        {
            return Some(format!("floor_{}", n + 1));
        }
    }
    if l.starts_with("interval_") {
        return None;
    }
    if l.contains("楼梯") && (l.contains("屋面") || l.contains("屋顶")) {
        return Some("stair_roof".into());
    }
    if l.contains("机房") && (l.contains("屋面") || l.contains("屋顶")) {
        return Some("machine_room_roof".into());
    }
    let simple = Regex::new(r"(?i)^(?:floor[\s_]*|f)?([1-9][0-9]*)(?:f|层)?$").unwrap();
    if let Some(c) = simple.captures(&l) {
        return Some(format!("floor_{}", &c[1]));
    }
    if matches!(l.as_str(), "roof" | "屋面" | "屋顶" | "屋面层" | "屋顶层") {
        return Some("roof".into());
    }
    crate::dxf_case_input::plan_level_key(raw)
}
fn mm(v: f64) -> Option<i64> {
    let x = v * 1000.;
    (x.is_finite() && x.abs() < i64::MAX as f64 && (x - x.round()).abs() < 1e-5)
        .then_some(x.round() as i64)
}
fn columns(inv: &Value) -> Vec<Vec<Mark>> {
    let re = Regex::new(r"^([+\-−±]?\d+(?:[.．]\d+)?)(?:\s*[\(（]([^\)）]+)[\)）])?$").unwrap();
    let mut groups = Vec::<Vec<Mark>>::new();
    for e in inv["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let a = &e["native_row"];
        let Some(l) = a["effective_layer"].as_str() else {
            continue;
        };
        if !(l.to_ascii_uppercase().contains("ELEV") || l.contains("标高")) {
            continue;
        }
        let Some(t) = a["display_text"].as_str() else {
            continue;
        };
        let Some(m) = re.captures(t.trim()) else {
            continue;
        };
        let sx = m[1].replace('−', "-").replace('．', ".");
        let Some(z) = sx.trim_start_matches('±').parse::<f64>().ok().and_then(mm) else {
            continue;
        };
        if sx.starts_with('±') && z != 0 {
            continue;
        }
        let Ok(p) = serde_json::from_value::<[f64; 3]>(a["nominal_world_anchor_metres"].clone())
        else {
            continue;
        };
        let key = m.get(2).and_then(|m| named_key(m.as_str()));
        let entry = Mark {
            x: p[0],
            base: p[1] - z as f64 * 0.001,
            z,
            key,
            evidence: e.clone(),
        };
        if let Some(g) = groups
            .iter_mut()
            .find(|g| (g[0].x - entry.x).abs() <= 0.01 && (g[0].base - entry.base).abs() <= 0.01)
        {
            g.push(entry);
        } else {
            groups.push(vec![entry]);
        }
    }
    groups.retain(|g| {
        let distinct = g.iter().map(|m| m.z).collect::<BTreeSet<_>>();
        let mut named = BTreeMap::<&str, BTreeSet<i64>>::new();
        for m in g {
            if let Some(k) = m.key.as_deref() {
                named.entry(k).or_default().insert(m.z);
            }
        }
        distinct.len() >= 3 && named.values().all(|v| v.len() == 1)
    });
    groups
}
fn reconcile(inv: &Value, table: &Value, owner: &Value) -> Value {
    let cols = columns(inv);
    let mut named = BTreeMap::<String, BTreeMap<i64, Vec<(usize, Value)>>>::new();
    let mut numeric = BTreeMap::<i64, Vec<(usize, Value)>>::new();
    for (i, g) in cols.iter().enumerate() {
        for m in g {
            numeric
                .entry(m.z)
                .or_default()
                .push((i, m.evidence.clone()));
            if let Some(k) = m.key.as_ref() {
                named
                    .entry(k.clone())
                    .or_default()
                    .entry(m.z)
                    .or_default()
                    .push((i, m.evidence.clone()));
            }
        }
    }
    let repeat = |v: &Vec<(usize, Value)>| v.iter().map(|(i, _)| *i).collect::<BTreeSet<_>>().len();
    let foundation_rows = table["consensus_level_rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            r["actual_source_rows"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|x| !x["datum_qualifier"].is_null())
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut structural = BTreeMap::<String, Vec<(i64, Value)>>::new();
    for iv in table["consensus_interval_rows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if iv["state"] != "consistent_source_structural_interval" {
            continue;
        }
        if foundation_rows
            .iter()
            .any(|r| r["level_key"] == iv["lower_level_key"])
        {
            continue;
        }
        let Some(k) = iv["interval_key"].as_str() else {
            continue;
        };
        let Some(z) = iv["lower_elevation_m"].as_f64().and_then(mm) else {
            continue;
        };
        structural.entry(k.to_owned()).or_default().push((
            z,
            json!({"basis":"actual_structural_interval_lower_datum","actual_source_interval":iv}),
        ));
    }
    // Named structural tables need not use the interval-between-labels profile.
    for r in table["consensus_level_rows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if r["state"] != "consistent_source_table_elevation"
            || r["table_role"] != "structural_elevation"
        {
            continue;
        }
        if r["actual_source_rows"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| !x["datum_qualifier"].is_null())
        {
            continue;
        }
        let Some(k) = r["level_key"].as_str().and_then(named_key) else {
            continue;
        };
        let Some(z) = r["nominal_elevation_m"].as_f64().and_then(mm) else {
            continue;
        };
        structural.entry(k).or_default().push((
            z,
            json!({"basis":"actual_named_structural_datum","actual_source_level":r}),
        ));
    }
    let mut owner_rows = BTreeMap::<String, Vec<(i64, Value)>>::new();
    for r in owner["owner_hints"]["finished_level_elevations"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some((k, z)) = r["label"]
            .as_str()
            .and_then(named_key)
            .zip(r["elevation_m"].as_f64().and_then(mm))
        {
            owner_rows.entry(k).or_default().push((z, r.clone()));
        }
    }
    let uniq = |v: &Vec<(i64, Value)>| {
        let values = v.iter().map(|(n, _)| *n).collect::<BTreeSet<_>>();
        if values.len() == 1 {
            values.iter().next().copied()
        } else {
            None
        }
    };
    let mut owner_anchors = vec![];
    for (k, v) in &owner_rows {
        if let Some((ff, st)) = uniq(v).zip(structural.get(k).and_then(uniq)) {
            if numeric.get(&ff).is_some_and(|n| repeat(n) >= 2) {
                owner_anchors.push(json!({"level_key":k,"owner_actual_finished_level_mm":ff,"source_structural_datum_mm":st,"architectural_minus_structure_mm":ff-st,"owner_evidence":v,"actual_independent_marker_rows":numeric[&ff]}));
            }
        }
    }
    let offsets = owner_anchors
        .iter()
        .filter_map(|r| r["architectural_minus_structure_mm"].as_i64())
        .collect::<BTreeSet<_>>();
    let offset = if offsets.len() == 1 {
        offsets.iter().next().copied()
    } else {
        None
    };
    let mut paired = vec![];
    for (k, v) in &structural {
        let Some(st) = uniq(v) else {
            paired.push(json!({"level_key":k,"state":"conflicting_structural_source_datum"}));
            continue;
        };
        let direct = named.get(k).and_then(|n| {
            if n.len() == 1 {
                n.iter().next().filter(|(_, r)| repeat(r) >= 2)
            } else {
                None
            }
        });
        let pair = if let Some((z, rows)) = direct {
            Some((*z, rows, "independent_named_architectural_marker_columns"))
        } else if named.contains_key(k) {
            None // conflicting or weak explicit names must not be replaced by inference
        } else {
            offset.and_then(|o|st.checked_add(o)).and_then(|z|numeric.get(&z).filter(|r|repeat(r)>=2).map(|rows|(z,rows,"repeated_unnamed_architectural_markers_with_explicit_owner_source_datum_anchor")))
        };
        if let Some((ff, rows, basis)) = pair {
            if owner_rows.get(k).and_then(uniq).is_some_and(|v| v != ff) {
                paired.push(json!({"level_key":k,"state":"conflicting_owner_architectural_datum"}));
                continue;
            }
            paired.push(json!({"level_key":k,"state":"nominal_source_datum_pair","architectural_elevation_mm":ff,"structural_datum_mm":st,"architectural_minus_structure_mm":ff-st,"basis":basis,"independent_marker_columns":repeat(rows),"actual_architectural_marker_rows":rows,"actual_structural_datum_evidence":v,"measurement_verified":false}));
        } else {
            paired.push(json!({"level_key":k,"state":"architectural_finished_level_unresolved","structural_datum_mm":st,"actual_structural_datum_evidence":v,"measurement_verified":false}));
        }
    }
    json!({"schema":"tomoai.local-source-vertical-datum-reconciliation/1","actual_coherent_architectural_marker_columns":cols.iter().map(|g|json!({"source_anchor_x_m":g[0].x,"source_view_vertical_intercept_m":g[0].base,"maximum_source_anchor_residual_m":g.iter().map(|m|(m.base-g[0].base).abs()).fold(0.,f64::max),"marks":g.iter().map(|m|json!({"level_key":m.key,"architectural_elevation_mm":m.z,"actual_source_label":m.evidence})).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "foundation_top_distinct_source_rows":foundation_rows,"actual_owner_structural_datum_anchors":owner_anchors,"nominal_owner_structural_offset_mm":offset,"paired_architectural_structural_datums":paired,
        "automatic_global_z_shift":false,"measurement_verified":false,"source_only":true,"native_geometry_written":false,"provider_calls":0})
}
pub fn run_vertical_datum_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("source datum request JSON"))?,
    )
    .map_err(|_| bad("source datum request fields"))?;
    if req.schema != "tomoai.dxf-source-vertical-datums-request/1"
        || !req.out.is_absolute()
        || req.out.exists()
    {
        return Err(bad("fresh source datum output required"));
    }
    let a = load_inventory(&req.architectural, &req.native, &req.native_sha256)?;
    let s = load_inventory(&req.structural, &req.native, &req.native_sha256)?;
    let t = read(
        &req.structural_level_table,
        &req.structural_level_table_sha256,
    )?;
    let owner = read(&req.case_inputs, &req.case_inputs_sha256)?;
    if t["schema"] != "tomoai.dxf-source-level-tables/1"
        || t["source_sha256"] != s["source_sha256"]
        || t["inventory_sha256"] != req.structural.inventory_sha256
        || t["native_sha256"] != s["native_sha256"]
    {
        return Err(bad("structural source table identity differs"));
    }
    let mut result = reconcile(&a, &t, &owner);
    result["architectural_inventory_sha256"] = json!(req.architectural.inventory_sha256);
    result["structural_inventory_sha256"] = json!(req.structural.inventory_sha256);
    result["architectural_source_sha256"] = a["source_sha256"].clone();
    result["structural_source_sha256"] = s["source_sha256"].clone();
    result["actual_structural_table_sha256"] = json!(req.structural_level_table_sha256);
    result["case_inputs_sha256"] = json!(req.case_inputs_sha256);
    fs::create_dir(&req.out).map_err(|_| bad("fresh datum receipt output"))?;
    fs::write(
        req.out.join("source-vertical-datums.json"),
        serde_json::to_vec(&result).map_err(|_| bad("datum encoding"))?,
    )
    .map_err(|_| bad("datum receipt write"))?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_unnamed_markers_need_actual_owner_anchor_and_do_not_pair_site_or_missing_roof() {
        let label = |x: f64, y: f64, t: &str| json!({"native_row":{"effective_layer":"ELEV","display_text":t,"nominal_world_anchor_metres":[x,y,0.]}});
        let a = json!({"native_label_evidence":{"labels":[label(0.,20.,"±0.000"),label(0.,23.,"3.000"),label(0.,26.,"6.000"),label(0.,18.,"-0.500"),label(10.,20.,"±0.000"),label(10.,23.,"3.000"),label(10.,26.,"6.000"),label(10.,18.,"-0.500")]}});
        let table = json!({"consensus_interval_rows":[{"interval_key":"floor_1","state":"consistent_source_structural_interval","lower_level_key":"a","lower_elevation_m":-0.1},{"interval_key":"floor_2","state":"consistent_source_structural_interval","lower_level_key":"b","lower_elevation_m":2.9},{"interval_key":"floor_3","state":"consistent_source_structural_interval","lower_level_key":"c","lower_elevation_m":5.9},{"interval_key":"roof","state":"consistent_source_structural_interval","lower_level_key":"d","lower_elevation_m":8.9}]});
        let owner = json!({"owner_hints":{"finished_level_elevations":[{"label":"first floor","elevation_m":0.}]}});
        let got = reconcile(&a, &table, &owner);
        assert_eq!(got["nominal_owner_structural_offset_mm"], 100);
        let pairs = got["paired_architectural_structural_datums"]
            .as_array()
            .unwrap();
        assert_eq!(
            pairs
                .iter()
                .filter(|r| r["state"] == "nominal_source_datum_pair")
                .count(),
            3
        );
        assert_eq!(
            pairs.iter().find(|r| r["level_key"] == "roof").unwrap()["state"],
            "architectural_finished_level_unresolved"
        );
        assert_eq!(
            reconcile(&a, &table, &Value::Null)["nominal_owner_structural_offset_mm"],
            Value::Null
        );
    }
}
