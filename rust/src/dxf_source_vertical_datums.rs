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
    #[serde(default)]
    source_resolution_mode: crate::source_resolution_policy::SourceResolutionMode,
    #[serde(default)]
    registration: Option<PathBuf>,
    #[serde(default)]
    registration_sha256: Option<String>,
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
// A first-floor finish-to-structure difference is local evidence, not a
// building-wide translation. Independently repeated, owner-anchored marker
// columns can corroborate an explicitly named contiguous structural sequence
// when every subsequent ordinary floor matches at its ordinal position.
fn infer_named_coincident_upper_datums(datum: &Value, table: &Value, owner: &Value) -> Vec<Value> {
    use crate::source_resolution_policy::{
        SourceAssumption, SourceAssumptionBasis, SourceResolutionMode,
    };
    let owner_rows = owner["owner_hints"]["finished_level_elevations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["label"].as_str().and_then(named_key).as_deref() == Some("floor_1"))
        .collect::<Vec<_>>();
    let [anchor] = owner_rows.as_slice() else {
        return vec![];
    };
    let Some(first) = anchor["elevation_m"].as_f64().and_then(mm) else {
        return vec![];
    };
    // Ordered source tables preserve each interval endpoint's own identity
    // (including the shared upper/lower datum in adjacent intervals). Read
    // the actual raw floor label instead of interpreting the opaque endpoint
    // key as an ordinary floor name. Keep both independently pinned rows.
    let mut named_rows = BTreeMap::<String, (i64, Vec<&Value>)>::new();
    for row in table["consensus_level_rows"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if row["table_role"] != "structural_elevation" {
            continue;
        }
        if row["actual_source_rows"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| !x["datum_qualifier"].is_null())
        {
            continue;
        }
        let Some(key) = row["level_key"].as_str() else {
            continue;
        };
        let semantic = if key.starts_with("interval_") {
            let labels = row["actual_source_rows"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|r| {
                    r["raw_level_label"].as_str().and_then(|label| {
                        crate::dxf_level_tables::ordered_level_key(label)
                            .or_else(|| named_key(label))
                    })
                })
                .collect::<Option<BTreeSet<_>>>();
            let Some(labels) = labels else {
                continue;
            };
            if labels.len() != 1 {
                continue;
            }
            labels.into_iter().next().unwrap()
        } else {
            key.to_owned()
        };
        if !(semantic.starts_with("floor_") || semantic == "roof") {
            continue;
        }
        if row["state"] != "consistent_source_table_elevation" {
            return vec![];
        }
        let Some(z) = row["nominal_elevation_m"].as_f64().and_then(mm) else {
            continue;
        };
        let entry = named_rows.entry(semantic).or_insert_with(|| (z, vec![]));
        if entry.0 != z {
            return vec![];
        }
        entry.1.push(row);
    }
    let roof = named_rows.remove("roof");
    let floors = named_rows
        .into_iter()
        .filter_map(|(key, rows)| Some((key.strip_prefix("floor_")?.parse::<u32>().ok()?, rows)))
        .collect::<BTreeMap<_, _>>();
    if floors.len() < 3 || floors.keys().copied().ne(1..=floors.len() as u32) {
        return vec![];
    }
    let ordered = floors.values().collect::<Vec<_>>();
    if ordered.windows(2).any(|w| w[0].0 >= w[1].0) {
        return vec![];
    }
    // Require the owner anchor itself to have independent source corroboration,
    // not merely a numerical match to an unrelated floating series.
    let expected = std::iter::once(first)
        .chain(ordered.iter().skip(1).map(|x| x.0))
        .collect::<Vec<_>>();
    if expected.windows(2).any(|w| w[0] >= w[1]) {
        return vec![];
    }
    let cols = datum["actual_coherent_architectural_marker_columns"]
        .as_array()
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let sequences = cols
        .iter()
        .filter_map(|col| {
            let marks = col["marks"].as_array()?;
            let zs = marks
                .iter()
                .filter_map(|m| m["architectural_elevation_mm"].as_i64())
                .filter(|z| *z >= first)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            Some((*col, zs))
        })
        .collect::<Vec<_>>();
    // An alternate equally coherent complete anchored sequence contradicts
    // this ordinal correspondence; do not infer from an exact-value subset.
    let mut cohorts = BTreeMap::<Vec<i64>, Vec<&Value>>::new();
    for (col, zs) in &sequences {
        if zs.first() == Some(&first) && zs.len() >= expected.len() {
            cohorts
                .entry(zs[..expected.len()].to_vec())
                .or_default()
                .push(*col);
        }
    }
    let Some(confirmed) = cohorts.get(&expected) else {
        return vec![];
    };
    if confirmed.len() < 2
        || cohorts
            .iter()
            .any(|(z, cs)| z != &expected && cs.len() >= 2)
    {
        return vec![];
    }
    let mut proposed = ordered
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, (z, rows))| {
            (
                format!("floor_{}", i + 1),
                *z,
                rows.clone(),
                confirmed.clone(),
            )
        })
        .collect::<Vec<_>>();
    if let Some((z, rows)) = roof {
        let matching = sequences
            .iter()
            .filter(|(_, zs)| zs.starts_with(&expected) && zs.get(expected.len()) == Some(&z))
            .map(|(c, _)| *c)
            .collect::<Vec<_>>();
        let competing = sequences
            .iter()
            .filter(|(_, zs)| {
                zs.starts_with(&expected) && zs.get(expected.len()).is_some_and(|v| *v != z)
            })
            .count();
        if matching.len() >= 2 && competing == 0 {
            proposed.push(("roof".into(), z, rows, matching));
        }
    }
    proposed.into_iter().filter_map(|(key,z,rows,source_cols)| {
        let lower_key = format!("interval_{key}_lower");
        let row = rows.iter().find(|r|r["level_key"]==key || r["level_key"]==lower_key).copied().or_else(||rows.first().copied())?;
        let previous = datum["paired_architectural_structural_datums"].as_array()?.iter().find(|r| r["level_key"] == key)?;
        if previous["state"] != "architectural_finished_level_unresolved" { return None; }
        // Never replace independently named but conflicting architectural evidence.
        if cols.iter().any(|c| c["marks"].as_array().into_iter().flatten().any(|m| m["level_key"] == key && m["architectural_elevation_mm"].as_i64() != Some(z))) { return None; }
        let marker_rows = source_cols.iter().flat_map(|c| c["marks"].as_array().into_iter().flatten().filter(|m| m["architectural_elevation_mm"].as_i64() == Some(z))).cloned().collect::<Vec<_>>();
        let assumption = SourceAssumption::new(SourceResolutionMode::AutonomousComplete, SourceAssumptionBasis::SourceSupportedInference,
            vec![json!(anchor),json!(marker_rows),json!(rows)], "Named structural floor sequence corroborated at the same ordinal by repeated owner-anchored architectural elevations; first-floor offset is local, not a global shift; nominal and not surveyed.".into());
        Some(json!({"level_key":key,"state":"nominal_source_datum_pair","architectural_elevation_mm":z,"structural_datum_mm":z,"architectural_minus_structure_mm":0,"basis":"named_structural_sequence_and_repeated_owner_anchored_coincident_upper_elevations","actual_structural_level_key":row["level_key"],"actual_architectural_marker_rows":marker_rows,"actual_structural_datum_evidence":rows,"independent_marker_columns":source_cols.len(),"measurement_verified":false,"source_assumption":assumption}))
    }).collect()
}
// In unattended nominal design only, a repeated actual ordered elevation
// sequence can be paired with explicitly authored registered structural plan
// elevations without misusing a multi-storey column's span as a storey.
fn infer_ordered_plan_datums(
    datum: &Value,
    table: &Value,
    owner: &Value,
    registration: &Value,
) -> Vec<Value> {
    use crate::source_resolution_policy::{
        SourceAssumption, SourceAssumptionBasis, SourceResolutionMode,
    };
    let owner_rows = owner["owner_hints"]["finished_level_elevations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["label"].as_str().and_then(named_key).as_deref() == Some("floor_1"))
        .collect::<Vec<_>>();
    let [anchor] = owner_rows.as_slice() else {
        return vec![];
    };
    let Some(first) = anchor["elevation_m"].as_f64().and_then(mm) else {
        return vec![];
    };
    let mut cohorts = BTreeMap::<Vec<i64>, Vec<&Value>>::new();
    for col in datum["actual_coherent_architectural_marker_columns"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let marks = col["marks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["architectural_elevation_mm"].as_i64())
            .filter(|z| *z >= first)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if marks.len() >= 3 && marks.first() == Some(&first) {
            cohorts.entry(marks).or_default().push(col);
        }
    }
    let mut structural = BTreeMap::<i64, Vec<&Value>>::new();
    for role in [
        "explicit_beam_plan_elevation_candidates",
        "explicit_slab_plan_elevation_candidates",
    ] {
        for row in table[role].as_array().into_iter().flatten() {
            if !registration["source_sheet_comparisons"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|scope| {
                    scope["source_id"] == table["source_id"]
                        && scope["source_sha256"] == table["source_sha256"]
                        && scope["inventory_sha256"] == table["inventory_sha256"]
                        && scope["sheet_grid_candidate_id"] == row["source_scope_id"]
                        && scope["comparison"]["nominal_mapping"].is_object()
                })
            {
                continue;
            }
            let Some(z) = row["elevation_m"].as_f64().and_then(mm) else {
                continue;
            };
            if !table["consensus_level_rows"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| {
                    r["level_key"] == row["level_key"]
                        && r["table_role"] == "structural_elevation"
                        && r["state"] == "consistent_source_table_elevation"
                        && r["nominal_elevation_m"].as_f64().and_then(mm) == Some(z)
                })
            {
                continue;
            }
            structural.entry(z).or_default().push(row);
        }
    }
    let levels = structural.keys().copied().collect::<Vec<_>>();
    let mut proposals = vec![];
    for (seq, columns) in &cohorts {
        if columns.len() < 2 {
            continue;
        }
        for start in 0..levels.len() {
            let Some(delta) = first.checked_sub(levels[start]) else {
                continue;
            };
            let count = seq
                .iter()
                .zip(&levels[start..])
                .take_while(|(a, b)| b.checked_add(delta) == Some(**a))
                .count();
            if count >= 3 {
                proposals.push((count, seq, columns, start, delta));
            }
        }
    }
    proposals.sort_by_key(|p| std::cmp::Reverse(p.0));
    let Some((count, seq, cols, start, delta)) = proposals.first().copied() else {
        return vec![];
    };
    if proposals
        .iter()
        .skip(1)
        .any(|p| p.0 == count && (p.4 != delta || p.1[..count] != seq[..count]))
    {
        return vec![];
    }
    let mut pairs = vec![];
    for i in 0..count {
        let ffl = seq[i];
        let st = levels[start + i];
        let key = format!("floor_{}", i + 1);
        // Never override named/source pairs (including actual conflicts).
        if datum["paired_architectural_structural_datums"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| p["level_key"] == key)
        {
            return vec![];
        }
        let rows = &structural[&st];
        let level = rows[0]["level_key"].clone();
        let marker_rows = cols
            .iter()
            .flat_map(|c| c["marks"].as_array().into_iter().flatten())
            .filter(|m| m["architectural_elevation_mm"].as_i64() == Some(ffl))
            .map(|m| m["actual_source_label"].clone())
            .collect::<Vec<_>>();
        let assumption=SourceAssumption::new(SourceResolutionMode::AutonomousComplete,SourceAssumptionBasis::SourceSupportedInference,
            vec![json!(anchor),json!(marker_rows),json!(rows)],format!("Nominal ordered plan datum pair, architecture minus structural plan mark {delta} mm; plan-top role not measured."));
        pairs.push(json!({"level_key":key,"state":"nominal_source_datum_pair","architectural_elevation_mm":ffl,"structural_datum_mm":st,
            "architectural_minus_structure_mm":delta,"basis":"repeated_ordered_owner_anchored_plan_datum_inference",
            "actual_architectural_marker_rows":marker_rows,"actual_structural_datum_evidence":rows,
            "actual_structural_level_key":level,"measurement_verified":false,"source_assumption":assumption}));
    }
    pairs
}
/// Explicit owner FFL is direct architectural evidence. Alternatively a
/// unique located elevation marker inside its own registered ordinary plan
/// is a nominal plan-level inference, never a survey or an inferred XY map.
/// Real local roof domains are closed by authored wall/boundary lines.
/// They are not slab material proofs: use only to bound the nominal upper
/// envelope of the last ordinary floor. No nearest-height substitution.
fn actual_roof_local_domains(inv: &Value, reg: &Value, ffl: i64) -> Vec<Value> {
    let scopes = reg["source_sheet_comparisons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| {
            s["source_id"] == "architectural"
                && s["source_sha256"] == inv["source_sha256"]
                && s["comparison"]["nominal_mapping"].is_object()
                && crate::dxf_case_envelope::primary_main_plan_title(s, "roof").is_some()
        })
        .collect::<Vec<_>>();
    let Some(scope) = crate::dxf_case_envelope::autonomous_envelope_scope(&scopes, reg, "roof")
    else {
        return vec![];
    };
    let mapping = &scope["comparison"]["nominal_mapping"];
    let Ok(matrix) = serde_json::from_value::<[[f64; 2]; 2]>(mapping["linear_matrix"].clone())
    else {
        return vec![];
    };
    let Ok(shift) = serde_json::from_value::<[f64; 2]>(mapping["translation_m"].clone()) else {
        return vec![];
    };
    let Ok(bounds) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()) else {
        return vec![];
    };
    let map = |p: [f64; 2]| -> Option<[i64; 2]> {
        if !(bounds[0] <= p[0] && p[0] <= bounds[2] && bounds[1] <= p[1] && p[1] <= bounds[3]) {
            return None;
        }
        let nominal = |v: f64| {
            let q = v * 1000.;
            (q.is_finite() && q.abs() < i64::MAX as f64 / 4.).then_some(q.round() as i64)
        };
        Some([
            nominal(matrix[0][0] * p[0] + matrix[0][1] * p[1] + shift[0])?,
            nominal(matrix[1][0] * p[0] + matrix[1][1] * p[1] + shift[1])?,
        ])
    };
    let mut marks = Vec::new();
    let mut notes = Vec::new();
    let number = Regex::new(r"^[+-]?\d+\.\d{2,3}$").unwrap();
    for e in inv["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let row = &e["native_row"];
        let Some(text) = row["display_text"].as_str() else {
            continue;
        };
        let Ok(p) = serde_json::from_value::<[f64; 3]>(row["nominal_world_anchor_metres"].clone())
        else {
            continue;
        };
        let Some(xy) = map([p[0], p[1]]) else {
            continue;
        };
        let t = text.trim();
        let lower = t.to_ascii_lowercase();
        if number.is_match(t) {
            if let Some(z) = t.parse::<f64>().ok().and_then(mm).filter(|z| *z > ffl) {
                marks.push((xy, z, e));
            }
        } else if t.contains("\u{4e0a}\u{4eba}\u{5c4b}\u{9762}")
            || lower.contains("accessible roof")
            || lower.contains("non-accessible roof")
        {
            notes.push((xy, e));
        }
    }
    let dist = |a: [i64; 2], b: [i64; 2]| -> i128 {
        (a[0] - b[0]) as i128 * (a[0] - b[0]) as i128
            + (a[1] - b[1]) as i128 * (a[1] - b[1]) as i128
    };
    let mut located = Vec::new();
    for (p, note) in notes {
        let layer = &note["native_row"]["effective_layer"];
        let mut candidates = marks
            .iter()
            .filter(|(_, _, e)| e["native_row"]["effective_layer"] == *layer)
            .map(|m| (dist(p, m.0), m))
            .collect::<Vec<_>>();
        candidates.sort_by_key(|x| x.0);
        let Some((d, m)) = candidates.first() else {
            continue;
        };
        if candidates.get(1).is_some_and(|x| x.0 == *d) {
            continue;
        }
        located.push((m.0, m.1, m.2, p, note));
    }
    if located.len() < 2 || located.iter().map(|m| m.1).collect::<BTreeSet<_>>().len() < 2 {
        return vec![];
    }
    type EdgeMap = BTreeMap<i64, Vec<([i64; 2], Value)>>;
    let mut v = EdgeMap::new();
    let mut h = EdgeMap::new();
    for r in inv["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["semantic_candidates"] == json!(["wall"]))
    {
        for seg in r["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["curve"]["kind"] == "line")
        {
            let p = |k: &str| -> Option<[i64; 2]> {
                map([
                    seg["curve"][k]["x"].as_f64()?,
                    seg["curve"][k]["y"].as_f64()?,
                ])
            };
            let (Some(a), Some(b)) = (p("start"), p("end")) else {
                continue;
            };
            let refs = json!({"source_record_reference":r["source_record_reference"],"native_curve_receipt_sha256":seg["native_curve_receipt_sha256"],"segment":seg["segment"]});
            if a[0] == b[0] && a[1] != b[1] {
                v.entry(a[0])
                    .or_default()
                    .push(([a[1].min(b[1]), a[1].max(b[1])], refs));
            } else if a[1] == b[1] && a[0] != b[0] {
                h.entry(a[1])
                    .or_default()
                    .push(([a[0].min(b[0]), a[0].max(b[0])], refs));
            }
        }
    }
    let coverage = |rows: &Vec<([i64; 2], Value)>, lo: i64, hi: i64| -> Option<Vec<Value>> {
        let mut rows = rows
            .iter()
            .filter(|(s, _)| s[0] < hi && lo < s[1])
            .collect::<Vec<_>>();
        rows.sort_by_key(|x| x.0[0]);
        let mut end = lo;
        let mut refs = vec![];
        for (span, r) in rows {
            if span[0] > end {
                return None;
            }
            if span[1] > end {
                end = span[1];
                refs.push(r.clone());
            }
            if end >= hi {
                return Some(refs);
            }
        }
        None
    };
    let inside = |r: [[i64; 2]; 2], p: [i64; 2]| {
        p[0] > r[0][0] && p[0] < r[1][0] && p[1] > r[0][1] && p[1] < r[1][1]
    };
    let mut out = Vec::<([[i64; 2]; 2], Value)>::new();
    for (i, (p, z, label, np, note)) in located.iter().enumerate() {
        let xs = v
            .iter()
            .filter(|(_, edges)| edges.iter().any(|(s, _)| s[0] <= p[1] && p[1] <= s[1]))
            .map(|(x, _)| *x)
            .collect::<Vec<_>>();
        let ys = h
            .iter()
            .filter(|(_, edges)| edges.iter().any(|(s, _)| s[0] <= p[0] && p[0] <= s[1]))
            .map(|(y, _)| *y)
            .collect::<Vec<_>>();
        let mut candidates = Vec::new();
        for &x0 in xs.iter().filter(|x| **x < p[0]) {
            for &x1 in xs.iter().filter(|x| **x > p[0]) {
                for &y0 in ys.iter().filter(|y| **y < p[1]) {
                    for &y1 in ys.iter().filter(|y| **y > p[1]) {
                        let boxxy = [[x0, y0], [x1, y1]];
                        if !inside(boxxy, *np)
                            || located
                                .iter()
                                .enumerate()
                                .any(|(j, m)| j != i && inside(boxxy, m.0))
                        {
                            continue;
                        }
                        let (Some(a), Some(b), Some(c), Some(d)) = (
                            coverage(&v[&x0], y0, y1),
                            coverage(&v[&x1], y0, y1),
                            coverage(&h[&y0], x0, x1),
                            coverage(&h[&y1], x0, x1),
                        ) else {
                            continue;
                        };
                        candidates.push((
                            (x1 - x0) as i128 * (y1 - y0) as i128,
                            boxxy,
                            [a, b, c, d],
                        ));
                    }
                }
            }
        }
        candidates.sort_by(|a, b| b.0.cmp(&a.0));
        let Some((area, rect, refs)) = candidates.first() else {
            continue;
        };
        if candidates
            .get(1)
            .is_some_and(|x| x.0 == *area && x.1 != *rect)
        {
            continue;
        }
        out.push((*rect,json!({"nominal_region_xy_mm":rect,"actual_boundary_edge_refs":refs,"actual_roof_scope_id":scope["sheet_grid_candidate_id"],"actual_roof_title":crate::dxf_case_envelope::primary_main_plan_title(scope,"roof"),"actual_roof_elevation_label":label,"actual_roof_access_note":note,"architectural_upper_elevation_mm":z,"source_level_domain_inferred":true,"nominal_quantization_max_residual_mm":0.5,"measurement_verified":false,"structural_top_verified":false})));
    }
    // If two independently closed maximum domains overlap, preserve the
    // ambiguity rather than inventing an interior partition.
    if out.len() != located.len()
        || out.iter().enumerate().any(|(i, (a, _))| {
            out[i + 1..]
                .iter()
                .any(|(b, _)| (0..2).all(|k| a[0][k] < b[1][k] && b[0][k] < a[1][k]))
        })
    {
        return vec![];
    }
    out.into_iter().map(|(_, v)| v).collect()
}
fn direct_finished_plan_datums(
    inv: &Value,
    datum: &Value,
    table: &Value,
    owner: &Value,
    reg: &Value,
) -> Vec<Value> {
    use crate::source_resolution_policy::{
        SourceAssumption, SourceAssumptionBasis, SourceResolutionMode,
    };
    let mut keys = BTreeSet::new();
    let title_keys=Regex::new(r"([一二三四五六七八九十百0-9]+层|首层|(?i:ground floor|first floor|second floor|third floor|fourth floor|fifth floor|[0-9]+(?:st|nd|rd|th) floor))").unwrap();
    let maps = reg["source_sheet_comparisons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| {
            s["source_id"] == "architectural"
                && s["source_sha256"] == inv["source_sha256"]
                && s["comparison"]["nominal_mapping"].is_object()
        })
        .collect::<Vec<_>>();
    for s in &maps {
        for t in s["title_candidates"].as_array().into_iter().flatten() {
            for m in title_keys.find_iter(t["raw_text"].as_str().unwrap_or("")) {
                let text = m.as_str().trim_end_matches(" floor");
                if let Some(k) = named_key(text) {
                    if k.starts_with("floor_") {
                        keys.insert(k);
                    }
                }
            }
        }
    }
    let mut owner_levels = BTreeMap::<String, Vec<(i64, Value)>>::new();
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
            if k.starts_with("floor_") {
                keys.insert(k.clone());
                owner_levels.entry(k).or_default().push((z, r.clone()));
            }
        }
    }
    let mut levels = BTreeMap::<u32, (i64, Value, bool, &Value)>::new();
    for key in keys {
        let Some(n) = key
            .strip_prefix("floor_")
            .and_then(|k| k.parse::<u32>().ok())
        else {
            continue;
        };
        let scopes = maps
            .iter()
            .filter(|s| crate::dxf_case_envelope::primary_main_plan_title(s, &key).is_some())
            .copied()
            .collect::<Vec<_>>();
        let Some(scope) = crate::dxf_case_envelope::autonomous_envelope_scope(&scopes, reg, &key)
        else {
            continue;
        };
        if let Some(rows) = owner_levels.get(&key) {
            let z = rows.iter().map(|r| r.0).collect::<BTreeSet<_>>();
            if z.len() == 1 {
                levels.insert(n, (*z.first().unwrap(), json!(rows), true, scope));
            }
            continue;
        }
        let Ok(b) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()) else {
            continue;
        };
        let mut markers = BTreeMap::<i64, Vec<Value>>::new();
        for e in inv["native_label_evidence"]["labels"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let r = &e["native_row"];
            if !r["effective_layer"]
                .as_str()
                .is_some_and(|l| l.to_ascii_uppercase().contains("ELEV") || l.contains("标高"))
            {
                continue;
            }
            let Some(text) = r["display_text"].as_str() else {
                continue;
            };
            let text = text.trim();
            let Some(z) = text
                .trim_start_matches('±')
                .parse::<f64>()
                .ok()
                .and_then(mm)
            else {
                continue;
            };
            if text.starts_with('±') && z != 0 {
                continue;
            }
            let Ok(a) =
                serde_json::from_value::<[f64; 3]>(r["nominal_world_anchor_metres"].clone())
            else {
                continue;
            };
            if a[0] >= b[0] && a[0] <= b[2] && a[1] >= b[1] && a[1] <= b[3] {
                markers.entry(z).or_default().push(e.clone());
            }
        }
        if markers.len() == 1 {
            let (z, rows) = markers.into_iter().next().unwrap();
            levels.insert(n, (z, json!(rows), false, scope));
        }
    }
    let named_structural = |key: &str| -> Option<(i64, Value)> {
        let rows = table["consensus_level_rows"]
            .as_array()?
            .iter()
            .filter(|r| {
                r["level_key"] == key
                    && r["state"] == "consistent_source_table_elevation"
                    && r["table_role"] == "structural_elevation"
            })
            .collect::<Vec<_>>();
        let [r] = rows.as_slice() else { return None };
        let role_scope = reg["source_sheet_comparisons"]
            .as_array()?
            .iter()
            .filter(|s| {
                s["source_id"] == table["source_id"]
                    && s["source_sha256"] == table["source_sha256"]
                    && s["comparison"]["nominal_mapping"].is_object()
            })
            .find(|s| {
                s["title_candidates"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|t| {
                        let title = t["raw_text"].as_str().unwrap_or("");
                        let lower = title.to_ascii_lowercase();
                        crate::dxf_case_input::actual_plan_title_matches(title, key)
                            && !title.contains("墙柱")
                            && !title.contains("基础")
                            && !lower.contains("column")
                            && !lower.contains("foundation")
                            && (title.contains("结构")
                                || title.contains("梁")
                                || title.contains("板")
                                || lower.contains("structural")
                                || lower.contains("beam")
                                || lower.contains("slab"))
                    })
            })?;
        Some((
            r["nominal_elevation_m"].as_f64().and_then(mm)?,
            json!({"actual_source_level":r,"actual_registered_role_scope":role_scope}),
        ))
    };
    // Explicit floor/beam/slab plan elevation text remains valid as Z evidence
    // even when the chart's independent XY alignment is not settled.
    let numeric_structural = |z: i64| -> Option<(String, Value)> {
        let mut rows = vec![];
        for role in [
            "explicit_shared_structural_plan_elevation_candidates",
            "explicit_beam_plan_elevation_candidates",
            "explicit_slab_plan_elevation_candidates",
        ] {
            rows.extend(table[role].as_array().into_iter().flatten().filter(|r| {
                r["elevation_m"].as_f64().and_then(mm) == Some(z)
                    && table["consensus_level_rows"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|l| {
                            l["level_key"] == r["level_key"]
                                && l["table_role"] == "structural_elevation"
                                && l["state"] == "consistent_source_table_elevation"
                        })
            }));
        }
        let row = *rows.first()?;
        Some((row["level_key"].as_str()?.to_owned(), json!(rows)))
    };
    let mut out = vec![];
    for (n, (ffl, ffl_refs, owner_direct, scope)) in &levels {
        let key = format!("floor_{n}");
        if datum["paired_architectural_structural_datums"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| {
                p["level_key"] == key && p["state"] != "architectural_finished_level_unresolved"
            })
        {
            continue;
        }
        let lower = named_structural(&key)
            .map(|(z, e)| (key.clone(), z, e))
            .or_else(|| numeric_structural(*ffl).map(|(k, e)| (k, *ffl, e)));
        let next = format!("floor_{}", n + 1);
        // An actual named interval's upper endpoint is the source top of
        // this storey even when its lower endpoint is a foundation-top row,
        // or the next FFL differs from its structural elevation.
        let intervals = table["consensus_interval_rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                r["interval_key"] == key && r["state"] == "consistent_source_structural_interval"
            })
            .collect::<Vec<_>>();
        let interval_upper = if let [interval] = intervals.as_slice() {
            interval["upper_level_key"]
                .as_str()
                .zip(interval["upper_elevation_m"].as_f64().and_then(mm))
                .and_then(|(upper_key, top)| {
                    let rows = table["consensus_level_rows"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|r| {
                            r["level_key"] == upper_key
                                && r["table_role"] == "structural_elevation"
                                && r["state"] == "consistent_source_table_elevation"
                        })
                        .collect::<Vec<_>>();
                    let [row] = rows.as_slice() else { return None };
                    (row["nominal_elevation_m"].as_f64().and_then(mm) == Some(top)).then(|| {
                        (
                            upper_key.to_owned(),
                            top,
                            json!({"actual_source_interval":interval,"actual_source_level":row}),
                        )
                    })
                })
        } else {
            None
        };
        let has_later_source_floor = levels.keys().any(|i| i > n)
            || datum["paired_architectural_structural_datums"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| {
                    r["level_key"]
                        .as_str()
                        .and_then(|k| k.strip_prefix("floor_"))
                        .and_then(|i| i.parse::<u32>().ok())
                        .is_some_and(|i| i > *n)
                });
        let upper = interval_upper
            .or_else(|| named_structural(&next).map(|(z, e)| (next.clone(), z, e)))
            .or_else(|| {
                levels
                    .get(&(n + 1))
                    .and_then(|(z, _, _, _)| numeric_structural(*z).map(|(k, e)| (k, *z, e)))
            })
            .or_else(|| {
                // Do not skip an existing ordinary source floor or invent a roof.
                if has_later_source_floor {
                    return None;
                }
                ["attic", "roof"]
                    .into_iter()
                    .filter_map(|k| named_structural(k).map(|(z, e)| (k.to_owned(), z, e)))
                    .filter(|(_, z, _)| z > ffl)
                    .min_by_key(|(_, z, _)| *z)
            });
        if !has_later_source_floor {
            let domains = actual_roof_local_domains(inv, reg, *ffl);
            if !domains.is_empty() {
                let assumption=SourceAssumption::new(SourceResolutionMode::AutonomousComplete,SourceAssumptionBasis::SourceSupportedInference,vec![ffl_refs.clone(),json!(scope),json!(domains)],"Actual registered last ordinary floor and separate closed roof domains with local authored elevation/roof-role markers; use distinct nominal architectural upper endpoints, not a uniform structural height.".into());
                out.push(json!({"level_key":key,"state":if lower.is_some(){"nominal_source_datum_pair"}else{"nominal_source_owner_finished_datum"},"architectural_elevation_mm":ffl,"actual_architectural_scope_id":scope["sheet_grid_candidate_id"],"actual_architectural_marker_rows":ffl_refs,"basis":"actual_registered_floor_and_local_roof_domain_elevations","actual_structural_level_key":lower.as_ref().map(|(k,_,_)|k),"structural_datum_mm":lower.as_ref().map(|(_,z,_)|z),"actual_structural_datum_evidence":lower.as_ref().map(|(_,_,e)|e),"actual_source_roof_local_domains":domains,"source_assumption":assumption,"measurement_verified":false}));
                continue;
            }
        }
        let Some((upper_key, top, upper_refs)) = upper else {
            continue;
        };
        if top <= *ffl {
            continue;
        }
        let assumption=SourceAssumption::new(SourceResolutionMode::AutonomousComplete,SourceAssumptionBasis::SourceSupportedInference,
            vec![ffl_refs.clone(),json!(scope),upper_refs.clone()],"Nominal envelope interval from explicit finished datum and actual next structural plan role; not surveyed or construction-certified.".into());
        out.push(json!({"level_key":key,"state":if lower.is_some(){"nominal_source_datum_pair"}else{"nominal_source_owner_finished_datum"},"architectural_elevation_mm":ffl,
            "actual_architectural_scope_id":scope["sheet_grid_candidate_id"],"actual_architectural_marker_rows":ffl_refs,
            "basis":if *owner_direct{"explicit_owner_finished_floor_with_actual_next_structural_datum"}else{"unique_registered_plan_local_finished_marker_with_actual_next_structural_datum"},
            "actual_structural_level_key":lower.as_ref().map(|(k,_,_)|k),"structural_datum_mm":lower.as_ref().map(|(_,z,_)|z),
            "actual_structural_datum_evidence":lower.as_ref().map(|(_,_,e)|e),"upper_structural_level_key":upper_key,"upper_structural_datum_mm":top,"actual_upper_structural_datum_evidence":upper_refs,
            "source_assumption":assumption,"measurement_verified":false}));
    }
    out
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
    if req.source_resolution_mode.permits_autonomous_draft() {
        if let (Some(path), Some(pin)) = (&req.registration, &req.registration_sha256) {
            let registration = read(path, pin)?;
            if registration["schema"] != "tomoai.dxf-sheet-registration/1"
                || registration["reference_source_sha256"] != a["source_sha256"]
                || registration["reference_inventory_sha256"] != req.architectural.inventory_sha256
            {
                return Err(bad("ordered plan datum registration identity differs"));
            }
            let inferred = infer_ordered_plan_datums(&result, &t, &owner, &registration);
            result["source_assumptions"] = json!(inferred
                .iter()
                .map(|r| r["source_assumption"].clone())
                .collect::<Vec<_>>());
            result["paired_architectural_structural_datums"]
                .as_array_mut()
                .unwrap()
                .extend(inferred);
            let coincident = infer_named_coincident_upper_datums(&result, &t, &owner);
            for row in coincident {
                result["source_assumptions"]
                    .as_array_mut()
                    .unwrap()
                    .push(row["source_assumption"].clone());
                let rows = result["paired_architectural_structural_datums"]
                    .as_array_mut()
                    .unwrap();
                rows.retain(|r| r["level_key"] != row["level_key"]);
                rows.push(row);
            }
            let direct = direct_finished_plan_datums(&a, &result, &t, &owner, &registration);
            for row in direct {
                result["source_assumptions"]
                    .as_array_mut()
                    .unwrap()
                    .push(row["source_assumption"].clone());
                let rows = result["paired_architectural_structural_datums"]
                    .as_array_mut()
                    .unwrap();
                rows.retain(|r| r["level_key"] != row["level_key"]);
                rows.push(row);
            }
        }
    }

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

#[cfg(test)]
mod ordered_plan_datum_tests {
    use super::*;
    #[test]
    #[ignore = "retained actual source-only plan evidence"]
    fn actual_retained_ordered_plan_datums() {
        let get = |key: &str| {
            let path =
                PathBuf::from(std::env::var(format!("TOMOAI_ACTUAL_ORDERED_{key}")).unwrap());
            let pin = std::env::var(format!("TOMOAI_ACTUAL_ORDERED_{key}_SHA")).unwrap();
            read(&path, &pin).unwrap()
        };
        let datum = get("DATUM");
        let table = get("TABLE");
        let owner = get("OWNER");
        let registration = get("REGISTRATION");
        let got = infer_ordered_plan_datums(&datum, &table, &owner, &registration);
        assert!(got.len() >= 3);
        assert!(got.iter().all(|r| r["source_assumption"]["assumed"] == true
            && r["measurement_verified"] == false
            && r["actual_structural_level_key"].is_string()));
        assert!(got
            .windows(2)
            .all(|r| r[0]["architectural_minus_structure_mm"]
                == r[1]["architectural_minus_structure_mm"]));
    }
    #[test]
    fn ordered_plan_datums_need_independent_repeated_source_columns_and_anchor() {
        let marks = |x| json!({"source_anchor_x_m":x,"marks":[{"architectural_elevation_mm":0,"actual_source_label":{"x":x}},{"architectural_elevation_mm":3000,"actual_source_label":{"x":x}},{"architectural_elevation_mm":6500,"actual_source_label":{"x":x}}]});
        let datum = json!({"actual_coherent_architectural_marker_columns":[marks(1),marks(2)],"paired_architectural_structural_datums":[]});
        let levels = [-0.1, 2.9, 6.4];
        let rows=levels.iter().enumerate().map(|(i,z)|json!({"source_scope_id":format!("s{i}"),"level_key":format!("z{i}"),"elevation_m":z})).collect::<Vec<_>>();
        let table = json!({"source_id":"structural","source_sha256":"source","inventory_sha256":"inventory","explicit_beam_plan_elevation_candidates":rows,
            "consensus_level_rows":levels.iter().enumerate().map(|(i,z)|json!({"level_key":format!("z{i}"),"table_role":"structural_elevation","state":"consistent_source_table_elevation","nominal_elevation_m":z})).collect::<Vec<_>>()});
        let reg = json!({"source_sheet_comparisons":levels.iter().enumerate().map(|(i,_)|json!({"source_id":"structural","source_sha256":"source","inventory_sha256":"inventory","sheet_grid_candidate_id":format!("s{i}"),"comparison":{"nominal_mapping":{}}})).collect::<Vec<_>>()});
        let owner = json!({"owner_hints":{"finished_level_elevations":[{"label":"first floor","elevation_m":0.}]}});
        assert_eq!(
            infer_ordered_plan_datums(&datum, &table, &owner, &reg).len(),
            3
        );
        assert!(infer_ordered_plan_datums(&datum, &table, &Value::Null, &reg).is_empty());
        let mut incomplete = datum;
        incomplete["actual_coherent_architectural_marker_columns"] = json!([marks(1)]);
        assert!(infer_ordered_plan_datums(&incomplete, &table, &owner, &reg).is_empty());
    }
}

#[cfg(test)]
mod direct_finished_plan_tests {
    use super::*;
    #[test]
    #[ignore = "retained actual source-only plan evidence"]
    fn actual_retained_direct_finished_plan_datums() {
        let get = |key: &str| {
            let path = PathBuf::from(std::env::var(format!("TOMOAI_ACTUAL_DIRECT_{key}")).unwrap());
            let pin = std::env::var(format!("TOMOAI_ACTUAL_DIRECT_{key}_SHA")).unwrap();
            read(&path, &pin).unwrap()
        };
        let datum = get("DATUM");
        let table = get("TABLE");
        let owner = get("OWNER");
        let registration = get("REGISTRATION");
        let inv = if std::env::var("TOMOAI_ACTUAL_DIRECT_INVENTORY").is_ok() {
            get("INVENTORY")
        } else {
            json!({"source_sha256":registration["reference_source_sha256"]})
        };
        let expected = std::env::var("TOMOAI_ACTUAL_DIRECT_MIN_LEVELS")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let got = direct_finished_plan_datums(&inv, &datum, &table, &owner, &registration);
        assert!(
            got.len() >= expected,
            "direct source datum pairs: {}",
            got.len()
        );
        if let Ok(key) = std::env::var("TOMOAI_ACTUAL_DIRECT_EXPECT_OWNER_INTERVAL_KEY") {
            let row = got
                .iter()
                .find(|r| r["level_key"] == key)
                .expect("actual direct owner floor");
            let interval = table["consensus_interval_rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| {
                    r["interval_key"] == key
                        && r["state"] == "consistent_source_structural_interval"
                })
                .unwrap();
            let owner_row = owner["owner_hints"]["finished_level_elevations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["label"].as_str().and_then(named_key).as_deref() == Some(key.as_str()))
                .unwrap();
            assert_eq!(row["state"], "nominal_source_owner_finished_datum");
            assert_eq!(
                row["architectural_elevation_mm"].as_i64(),
                owner_row["elevation_m"].as_f64().and_then(mm)
            );
            assert!(
                row["structural_datum_mm"].is_null(),
                "do not equate foundation top with floor structure"
            );
            assert_eq!(
                row["upper_structural_level_key"],
                interval["upper_level_key"]
            );
            assert_eq!(
                row["upper_structural_datum_mm"].as_i64(),
                interval["upper_elevation_m"].as_f64().and_then(mm)
            );
            assert!(row["actual_architectural_scope_id"].is_string());
            eprintln!(
                "actual owner interval {} FFL {} top {} unknown lower retained",
                key, row["architectural_elevation_mm"], row["upper_structural_datum_mm"]
            );
        }
        if let Ok(expected) = std::env::var("TOMOAI_ACTUAL_DIRECT_REGIONAL_COUNT") {
            let expected: usize = expected.parse().unwrap();
            let regional = got
                .iter()
                .find(|r| r["actual_source_roof_local_domains"].is_array())
                .expect("actual distinct roof domains");
            let regions = regional["actual_source_roof_local_domains"]
                .as_array()
                .unwrap();
            assert_eq!(regions.len(), expected);
            assert!(
                regions
                    .iter()
                    .map(|r| r["architectural_upper_elevation_mm"].as_i64().unwrap())
                    .collect::<BTreeSet<_>>()
                    .len()
                    > 1
            );
            assert!(regions.iter().all(|r| r["actual_boundary_edge_refs"]
                .as_array()
                .is_some_and(|v| v.len() == 4)
                && r["structural_top_verified"] == false));
            eprintln!("actual local roof domains {}",regions.iter().map(|r|json!({"region":r["nominal_region_xy_mm"],"top":r["architectural_upper_elevation_mm"]})).collect::<Vec<_>>().len());
        }
        for r in &got {
            if r["actual_source_roof_local_domains"].is_array() {
                assert!(r["actual_architectural_scope_id"].is_string());
                continue;
            }
            assert!(
                r["upper_structural_level_key"].is_string()
                    && r["actual_architectural_scope_id"].is_string()
            );
            assert!(
                r["upper_structural_datum_mm"].as_i64().unwrap()
                    > r["architectural_elevation_mm"].as_i64().unwrap()
            );
            assert_eq!(r["measurement_verified"], false);
        }
    }
}

#[cfg(test)]
mod coincident_named_upper_datum_tests {
    use super::*;
    #[test]
    fn local_first_floor_offset_is_not_a_building_wide_delta() {
        let marks = |x, zs: &[i64]| json!({"source_anchor_x_m":x,"marks":zs.iter().map(|z|json!({"architectural_elevation_mm":z,"actual_source_label":{"x":x,"z":z}})).collect::<Vec<_>>()});
        let levels = [
            ("floor_1", -0.2),
            ("floor_2", 2.8),
            ("floor_3", 6.1),
            ("roof", 9.4),
            ("stair_roof", 11.3),
        ];
        let table = json!({"consensus_level_rows":levels.iter().map(|(k,z)|json!({"level_key":k,"state":"consistent_source_table_elevation","table_role":"structural_elevation","nominal_elevation_m":z})).collect::<Vec<_>>()});
        let owner = json!({"owner_hints":{"finished_level_elevations":[{"label":"first floor","elevation_m":0.}]}});
        let full = [0, 2800, 6100, 9400, 11700];
        let mut datum = json!({"actual_coherent_architectural_marker_columns":[marks(1,&full),marks(2,&full),marks(3,&[0,2800])], "paired_architectural_structural_datums":levels.iter().map(|(k,_)|json!({"level_key":k,"state":if *k=="floor_1"{"nominal_source_datum_pair"}else{"architectural_finished_level_unresolved"}})).collect::<Vec<_>>()});
        let got = infer_named_coincident_upper_datums(&datum, &table, &owner);
        assert_eq!(
            got.iter()
                .map(|r| r["level_key"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["floor_2", "floor_3", "roof"]
        );
        assert!(got.iter().all(
            |r| r["source_assumption"]["assumed"] == true && r["measurement_verified"] == false
        ));
        // Actual ordered tables publish endpoint keys and the original
        // floor labels; adjacent upper/lower witnesses share a datum.
        let endpoint = |key: &str, raw: &str, z: f64| json!({"level_key":key,"state":"consistent_source_table_elevation","table_role":"structural_elevation","nominal_elevation_m":z,"actual_source_rows":[{"raw_level_label":raw,"elevation_m":z}]});
        let endpoint_table = json!({"consensus_level_rows":[endpoint("interval_floor_1_lower","1",-0.2),endpoint("interval_floor_1_upper","2",2.8),endpoint("interval_floor_2_lower","2",2.8),endpoint("interval_floor_2_upper","3",6.1),endpoint("interval_floor_3_lower","3",6.1),endpoint("interval_floor_3_upper","roof",9.4),endpoint("interval_roof_lower","roof",9.4),endpoint("interval_roof_upper","stair roof",11.3)]});
        let endpoint_pairs = infer_named_coincident_upper_datums(&datum, &endpoint_table, &owner);
        assert_eq!(endpoint_pairs.len(), 3);
        assert_eq!(
            endpoint_pairs[0]["actual_structural_level_key"],
            "interval_floor_2_lower"
        );
        assert_eq!(
            endpoint_pairs[0]["actual_structural_datum_evidence"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(infer_named_coincident_upper_datums(&datum, &table, &Value::Null).is_empty());
        datum["actual_coherent_architectural_marker_columns"]
            .as_array_mut()
            .unwrap()
            .extend([marks(4, &[0, 2900, 6200]), marks(5, &[0, 2900, 6200])]);
        assert!(infer_named_coincident_upper_datums(&datum, &table, &owner).is_empty());
    }
    #[test]
    #[ignore = "retained actual architectural and structural source inventories plus corrected owner input receipt"]
    fn actual_retained_named_coincident_upper_datums() {
        let get = |key: &str| {
            let path =
                PathBuf::from(std::env::var(format!("TOMOAI_ACTUAL_COINCIDENT_{key}")).unwrap());
            let pin = std::env::var(format!("TOMOAI_ACTUAL_COINCIDENT_{key}_SHA")).unwrap();
            read(&path, &pin).unwrap()
        };
        let arch = get("ARCH_INVENTORY");
        let structural = get("STRUCTURAL_INVENTORY");
        let owner = get("OWNER");
        let table = crate::dxf_level_tables::source_level_tables(&structural);
        let datum = reconcile(&arch, &table, &owner);
        let got = infer_named_coincident_upper_datums(&datum, &table, &owner);
        let minimum = std::env::var("TOMOAI_ACTUAL_COINCIDENT_MIN")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(
            got.len() >= minimum,
            "actual coincident upper pairs {}",
            got.len()
        );
        assert!(got.iter().all(
            |r| r["measurement_verified"] == false && r["source_assumption"]["assumed"] == true
        ));
        assert!(!got.iter().any(|r| r["level_key"] == "stair_roof"));
        eprintln!("actual coincident upper datum pairs {}", got.len());
    }
}
