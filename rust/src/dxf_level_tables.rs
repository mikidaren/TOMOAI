//! Read native located source text as a local table, retaining row/column
//! association and repeated-table conflicts. Finished elevations stay separate.
use crate::{
    dxf_sheet_registration::{load_inventory, InventoryPin},
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    native: PathBuf,
    native_sha256: String,
    out: PathBuf,
    source: InventoryPin,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
#[derive(Clone)]
struct Label {
    text: String,
    point: [f64; 2],
    source: Value,
}
fn level_key(text: &str) -> Option<String> {
    let t = text.trim();
    let lower = t.to_lowercase();
    if ["基顶", "基础顶", "基础顶面", "foundation top"].contains(&t) || lower == "foundation top"
    {
        return Some("foundation_top".into());
    }
    if t.contains("闷顶") || t.contains("阁楼") || lower.contains("attic") {
        return Some("attic".into());
    }
    if t.contains("屋面") || t.contains("屋顶") || lower.contains("roof") {
        return Some("roof".into());
    }
    if ["首层", "底层", "ground floor", "first floor"].contains(&t)
        || lower == "ground floor"
        || lower == "first floor"
    {
        return Some("floor_1".into());
    }
    if let Ok(n) = t.parse::<u32>() {
        return (n > 0 && n <= 300).then(|| format!("floor_{n}"));
    }
    let body = t
        .trim_start_matches('第')
        .trim_end_matches("层")
        .trim_end_matches('楼');
    if body != t {
        if let Ok(n) = body.parse::<u32>() {
            return (n > 0 && n <= 300).then(|| format!("floor_{n}"));
        }
        let n = match body {
            "一" => 1,
            "二" => 2,
            "三" => 3,
            "四" => 4,
            "五" => 5,
            "六" => 6,
            "七" => 7,
            "八" => 8,
            "九" => 9,
            "十" => 10,
            _ => 0,
        };
        if n > 0 {
            return Some(format!("floor_{n}"));
        }
    }
    if lower.starts_with('b') || lower.starts_with("地下") {
        let n = lower
            .trim_start_matches('b')
            .trim_start_matches("地下")
            .trim_end_matches('层')
            .parse::<u32>()
            .ok()?;
        return Some(format!("basement_{n}"));
    }
    None
}
fn number(t: &str) -> Option<f64> {
    let s = t.trim().replace('−', "-").replace('±', "+");
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '+' | '-'))
    {
        return None;
    }
    let v = s.parse::<f64>().ok()?;
    v.is_finite().then_some(v)
}
fn header_unit(t: &str) -> Option<f64> {
    let s = t
        .to_lowercase()
        .replace('（', "(")
        .replace('）', ")")
        .replace(' ', "");
    if s.contains("(mm)") || s.contains("毫米") {
        Some(0.001)
    } else if s.contains("(m)") || s.contains("（m）") || s.contains("米") {
        Some(1.)
    } else {
        None
    }
}
fn floor_header(t: &str) -> bool {
    let t = t.trim().to_lowercase();
    ["楼层", "层号", "层数", "level", "storey", "floor"].contains(&t.as_str())
}
fn elev_header(t: &str) -> bool {
    let x = t.to_lowercase();
    (x.contains("标高") || x.contains("elevation") || x.contains("datum") || x.contains("hs"))
        && !x.contains("表")
        && !x.contains("详")
        && x.chars().count() < 35
}
fn height_header(t: &str) -> bool {
    let x = t.to_lowercase();
    (x.contains("层高") || x.contains("storey height") || x.contains("floor height"))
        && !x.contains("表")
        && x.chars().count() < 30
}
fn table_role(rows: &[Label]) -> &'static str {
    if rows.iter().any(|r| {
        r.text.contains("结构")
            && r.text.contains("标高")
            && (r.text.contains("表") || r.text.contains("层"))
            || r.text.to_lowercase().contains("structural level")
    }) {
        "structural_elevation"
    } else if rows.iter().any(|r| {
        r.text.contains("建筑") && r.text.contains("标高")
            || r.text.to_lowercase().contains("finished floor")
    }) {
        "finished_elevation"
    } else {
        "unresolved_elevation_role"
    }
}
fn project(p: [f64; 2], origin: [f64; 2], u: [f64; 2]) -> [f64; 2] {
    let dx = p[0] - origin[0];
    let dy = p[1] - origin[1];
    [dx * u[0] + dy * u[1], -dx * u[1] + dy * u[0]]
}

/// A table with explicitly separate architectural elevations, structural
/// elevations and structural heights is not a one-elevation legacy table.
fn aligned_multi_role_tables(rows: &[Label]) -> (Vec<Value>, BTreeSet<String>) {
    let norm = |t: &str| {
        t.to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
    };
    let role = |t: &str| -> Option<&'static str> {
        header_unit(t)?;
        let t = norm(t);
        if t.contains("建筑标高")
            || t.contains("architecturalelevation")
            || t.contains("finishedfloorelevation")
        {
            Some("architectural_elevation")
        } else if t.contains("结构标高")
            || t.contains("结构板面标高")
            || t.contains("structuralelevation")
            || t.contains("structuralslabelevation")
        {
            Some("structural_elevation")
        } else if t.contains("结构层高")
            || t.contains("structuralstoreyheight")
            || t.contains("structuralfloorheight")
        {
            Some("structural_storey_height")
        } else {
            None
        }
    };
    let key = |t: &str| {
        if matches!(
            norm(t).as_str(),
            "筏板顶" | "筏板顶面" | "rafttop" | "raftslabtop"
        ) {
            Some("raft_top".into())
        } else {
            level_key(t)
        }
    };
    let datum = |t: &str| {
        if let Some(s) = t.trim().strip_prefix('±') {
            number(s).filter(|v| *v == 0.)
        } else {
            number(t)
        }
    };
    let blank = |t: &str| matches!(t.trim(), "—" | "–" | "-" | "--" | "N/A" | "n/a" | "/");
    let mut tables = Vec::new();
    let mut consumed = BTreeSet::new();
    for floor in rows.iter().filter(|r| {
        floor_header(&r.text)
            || matches!(
                norm(&r.text).as_str(),
                "层号" | "storeynumber" | "floornumber" | "levelnumber"
            )
    }) {
        if consumed.contains(&floor.source.to_string()) {
            continue;
        }
        let mut headers = rows
            .iter()
            .filter(|r| role(&r.text) == Some("structural_elevation"))
            .map(|r| {
                (
                    (r.point[0] - floor.point[0]).hypot(r.point[1] - floor.point[1]),
                    r,
                )
            })
            .filter(|(d, _)| *d > 1e-6)
            .collect::<Vec<_>>();
        headers.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (d, structural) in headers {
            let u = [
                (structural.point[0] - floor.point[0]) / d,
                (structural.point[1] - floor.point[1]) / d,
            ];
            let p = |r: &Label| project(r.point, floor.point, u);
            let header = |wanted: &str| -> Option<(f64, &Label)> {
                let mut candidates = rows
                    .iter()
                    .filter(|r| role(&r.text) == Some(wanted))
                    .filter_map(|r| {
                        let [x, y] = p(r);
                        (x > 1e-6 && y.abs() <= d * 0.08).then_some((x, r))
                    })
                    .collect::<Vec<_>>();
                candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
                let first = candidates.first().copied()?;
                (!candidates
                    .get(1)
                    .is_some_and(|r| (r.0 - first.0).abs() <= d * 0.03))
                .then_some(first)
            };
            let (Some(arch), Some(height)) = (
                header("architectural_elevation"),
                header("structural_storey_height"),
            ) else {
                continue;
            };
            let mut offsets = [0., arch.0, d, height.0];
            offsets.sort_by(f64::total_cmp);
            let gap = offsets
                .windows(2)
                .map(|v| v[1] - v[0])
                .fold(f64::INFINITY, f64::min);
            if gap <= 1e-6 {
                continue;
            }
            let col_tol = gap * 0.16;
            let mut sides = Vec::new();
            for direction in [-1., 1.] {
                let mut floor_rows = rows
                    .iter()
                    .filter_map(|r| {
                        let k = key(&r.text)?;
                        let [x, y] = p(r);
                        (x.abs() <= col_tol && direction * y > 1e-6).then_some((
                            direction * y,
                            k,
                            r,
                        ))
                    })
                    .collect::<Vec<_>>();
                floor_rows.sort_by(|a, b| a.0.total_cmp(&b.0));
                let Some(first) = floor_rows.get(..2) else {
                    continue;
                };
                let pitch = first[1].0 - first[0].0;
                if pitch <= 1e-6 || first[0].0 > pitch * 2.5 {
                    continue;
                }
                let mut n = 2;
                while n < floor_rows.len()
                    && ((floor_rows[n].0 - floor_rows[n - 1].0) - pitch).abs() <= pitch * 0.25
                {
                    n += 1;
                }
                let chosen = &floor_rows[..n];
                if chosen
                    .iter()
                    .map(|(_, k, _)| k)
                    .collect::<BTreeSet<_>>()
                    .len()
                    != n
                {
                    continue;
                }
                let row_tol = (pitch * 0.3).min(col_tol);
                let values=chosen.iter().map(|(distance,k,label)| {
                    let y=direction*distance;
                    let cell=|offset:f64,head:&Label| {
                        let matches=rows.iter().filter(|r|{let [x,py]=p(r); (x-offset).abs()<=col_tol&&(py-y).abs()<=row_tol&&(datum(&r.text).is_some()||blank(&r.text))}).collect::<Vec<_>>();
                        let [c]=matches.as_slice() else {return json!({"state":"missing_or_ambiguous","header_reference":head.source,"measurement_verified":false});};
                        let unit=header_unit(&head.text).unwrap();
                        let value=datum(&c.text).map(|v|v*unit);
                        json!({"state":if value.is_some(){"actual_numeric_cell"}else{"explicit_missing_cell"},"raw_text":c.text,"nominal_value_m":value,"label_reference":c.source,"header_reference":head.source,"declared_unit_to_metres":unit,"measurement_verified":false})
                    };
                    json!({"level_key":k,"raw_level_label":label.text,"level_label_reference":label.source,"architectural":cell(arch.0,arch.1),"structural":cell(d,structural),"height":cell(height.0,height.1)})
                }).collect::<Vec<_>>();
                if ["architectural", "structural"].iter().all(|c| {
                    values
                        .iter()
                        .filter(|v| v[*c]["nominal_value_m"].is_number())
                        .count()
                        >= 2
                }) {
                    sides.push(values);
                }
            }
            let [values] = sides.as_slice() else {
                continue;
            };
            let elevation_rows = |column: &str| {
                values.iter().filter_map(|v| {
                let c=&v[column]; let z=c["nominal_value_m"].as_f64()?;
                Some(json!({"level_key":v["level_key"],"raw_level_label":v["raw_level_label"],"elevation_m":z,"raw_elevation_text":c["raw_text"],"level_label_reference":v["level_label_reference"],"elevation_label_reference":c["label_reference"],"datum_qualifier":(v["level_key"]=="raft_top").then_some("raft_top"),"measurement_verified":false}))
            }).collect::<Vec<_>>()
            };
            let storey = |v: &Value| {
                v["level_key"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("floor_") || s.starts_with("basement_"))
            };
            let mut intervals = Vec::new();
            let mut checks = Vec::new();
            for pair in values.windows(2) {
                let (Some(a), Some(b)) = (
                    pair[0]["structural"]["nominal_value_m"].as_f64(),
                    pair[1]["structural"]["nominal_value_m"].as_f64(),
                ) else {
                    continue;
                };
                let (lower, upper, lo, hi) = if a < b {
                    (&pair[0], &pair[1], a, b)
                } else {
                    (&pair[1], &pair[0], b, a)
                };
                if !storey(lower) || !(storey(upper) || upper["level_key"] == "roof") || hi <= lo {
                    continue;
                }
                let h = &lower["height"];
                let Some(span) = h["nominal_value_m"].as_f64() else {
                    continue;
                };
                let matches = span > 0. && ((hi - lo) - span).abs() <= 1e-6;
                let evidence = json!({"state":if matches{"agrees_with_adjacent_datums"}else{"conflicting_structural_height_and_adjacent_datums"},"height_header_reference":h["header_reference"],"height_label_reference":h["label_reference"],"raw_height_text":h["raw_text"],"declared_height_header_unit_to_metres":h["declared_unit_to_metres"],"declared_raw_height_m":span,"adjacent_structural_datum_difference_m":hi-lo,"automatic_unit_reinterpretation":false});
                checks.push(json!({"lower_level_key":lower["level_key"],"upper_level_key":upper["level_key"],"height_column_evidence":evidence}));
                if matches {
                    intervals.push(json!({"interval_key":lower["level_key"],"raw_level_label":lower["raw_level_label"],"ordinal_reference":lower["level_label_reference"],"lower_level_key":lower["level_key"],"upper_level_key":upper["level_key"],"lower_elevation_m":lo,"upper_elevation_m":hi,"nominal_span_m":span,"lower_datum_reference":lower["structural"]["label_reference"],"upper_datum_reference":upper["structural"]["label_reference"],"height_column_evidence":evidence,"measurement_verified":false}));
                }
            }
            let common = json!({"table_layout":"aligned_explicit_architectural_structural_and_height_columns","floor_header_reference":floor.source,"actual_aligned_source_cells":values,"nominal_column_direction_xy":u,"physical_measurement_verified":false,"finished_floor_mapping_verified":false});
            let mut architectural = common.clone();
            architectural["table_role"] = json!("architectural_elevation");
            architectural["elevation_header_reference"] = arch.1.source.clone();
            architectural["source_unit_to_metres"] = json!(header_unit(&arch.1.text));
            architectural["rows"] = json!(elevation_rows("architectural"));
            architectural["interval_rows"] = json!([]);
            let mut structure = common;
            structure["table_role"] = json!("structural_elevation");
            structure["elevation_header_reference"] = structural.source.clone();
            structure["source_unit_to_metres"] = json!(header_unit(&structural.text));
            structure["height_header_reference"] = height.1.source.clone();
            structure["rows"] = json!(elevation_rows("structural"));
            structure["interval_rows"] = json!(intervals);
            structure["adjacent_height_evidence"] = json!(checks);
            tables.extend([architectural, structure]);
            for r in [floor, arch.1, structural, height.1] {
                consumed.insert(r.source.to_string());
            }
            for v in values {
                consumed.insert(v["level_label_reference"].to_string());
                for column in ["architectural", "structural", "height"] {
                    if v[column]["label_reference"].is_object() {
                        consumed.insert(v[column]["label_reference"].to_string());
                    }
                }
            }
            break;
        }
    }
    (tables, consumed)
}
fn parse_group(rows: &[Label]) -> Vec<Value> {
    let mut tables = Vec::new();
    for floor in rows.iter().filter(|l| floor_header(&l.text)) {
        let mut headers = rows
            .iter()
            .filter(|l| elev_header(&l.text) && header_unit(&l.text).is_some())
            .map(|l| {
                (
                    (l.point[0] - floor.point[0]).hypot(l.point[1] - floor.point[1]),
                    l,
                )
            })
            .filter(|(d, _)| *d > 1e-6)
            .collect::<Vec<_>>();
        headers.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some((distance, elev)) = headers.first().copied() else {
            continue;
        };
        let u = [
            (elev.point[0] - floor.point[0]) / distance,
            (elev.point[1] - floor.point[1]) / distance,
        ];
        let unit = header_unit(&elev.text).unwrap();
        let col_tol = distance * 0.16;
        let floors = rows
            .iter()
            .filter_map(|r| {
                let k = level_key(&r.text)?;
                let p = project(r.point, floor.point, u);
                (p[0].abs() <= col_tol && p[1].abs() > distance * 0.04).then_some((k, p[1], r))
            })
            .collect::<Vec<_>>();
        if floors.len() < 2 {
            continue;
        }
        let mut sorted = floors.iter().map(|(_, y, _)| *y).collect::<Vec<_>>();
        sorted.sort_by(f64::total_cmp);
        let spacing = sorted
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| *d > 1e-7)
            .min_by(f64::total_cmp)
            .unwrap_or(distance * 0.2);
        let row_tol = (spacing * 0.35).min(distance * 0.1);
        let mut actual_rows = Vec::<(f64, Value)>::new();
        for (key, y, row) in floors {
            let mut nums = rows
                .iter()
                .filter_map(|r| {
                    let n = number(&r.text)?;
                    let p = project(r.point, floor.point, u);
                    let dy = (p[1] - y).abs();
                    (dy <= row_tol && (p[0] - distance).abs() <= col_tol).then_some((dy, n, r))
                })
                .collect::<Vec<_>>();
            nums.sort_by(|a, b| a.0.total_cmp(&b.0));
            let Some((residual, n, value_row)) = nums.first().copied() else {
                continue;
            };
            if nums
                .iter()
                .skip(1)
                .any(|(_, other, _)| (*other - n).abs() > 1e-8)
            {
                continue;
            }
            actual_rows.push((y,json!({"level_key":key,"raw_level_label":row.text,"elevation_m":n*unit,"raw_elevation_text":value_row.text,
                "nominal_row_anchor_difference_m":residual,"level_label_reference":row.source,"elevation_label_reference":value_row.source,"measurement_verified":false})));
        }
        if actual_rows.len() < 2 {
            continue;
        }
        actual_rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let role = table_role(rows);
        let height = headers
            .iter()
            .filter(|(_, l)| height_header(&l.text))
            .next(); // optional, actual separate header search below
        let _ = height;
        let height_col = rows
            .iter()
            .filter(|r| height_header(&r.text) && header_unit(&r.text) == Some(unit))
            .filter_map(|r| {
                let q = project(r.point, floor.point, u);
                (q[1].abs() <= row_tol && q[0] > 0. && q[0] < distance).then_some((q[0], r))
            })
            .next();
        let mut consistency = Vec::new();
        if let Some((height_x, height_header)) = height_col {
            for pair in actual_rows.windows(2) {
                let mid = (pair[0].0 + pair[1].0) * 0.5;
                let delta = (pair[0].1["elevation_m"].as_f64().unwrap()
                    - pair[1].1["elevation_m"].as_f64().unwrap())
                .abs();
                let vals = rows
                    .iter()
                    .filter_map(|r| {
                        let n = number(&r.text)? * unit;
                        let p = project(r.point, floor.point, u);
                        ((p[0] - height_x).abs() <= col_tol && (p[1] - mid).abs() <= row_tol)
                            .then_some((n, r))
                    })
                    .collect::<Vec<_>>();
                if vals.len() == 1 {
                    let (n, r) = vals[0];
                    consistency.push(json!({"from":pair[0].1["level_key"],"to":pair[1].1["level_key"],"elevation_difference_m":delta,"raw_storey_height_text":r.text,"nominal_storey_height_m":n,"actual_difference_residual_m":(delta-n).abs(),"height_label_reference":r.source,"height_header_reference":height_header.source}));
                }
            }
        }
        let title_refs = rows
            .iter()
            .filter(|r| r.text.contains("标高") && r.text.contains("表"))
            .map(|r| &r.source)
            .collect::<Vec<_>>();
        tables.push(json!({"table_role":role,"source_unit_to_metres":unit,"floor_header_reference":floor.source,"elevation_header_reference":elev.source,
            "source_title_references":title_refs,"nominal_column_direction_xy":u,"rows":actual_rows.iter().map(|(_,r)|r).collect::<Vec<_>>(),
            "adjacent_height_evidence":consistency,"physical_measurement_verified":false}));
    }
    tables
}
/// Some authored schedules place the storey ordinal and height between
/// two structural plane datum rows. Keep those intervals separate from
/// ordinary aligned floor-elevation rows.
fn interval_floor_header(t: &str) -> bool {
    let s = t.trim().to_lowercase();
    s.ends_with("层号")
        || s == "main storey number"
        || s == "storey number"
        || s == "main floor number"
}
fn interval_group(rows: &[Label]) -> Vec<Value> {
    if table_role(rows) != "structural_elevation" {
        return Vec::new();
    }
    let mut tables = Vec::new();
    for floor in rows.iter().filter(|r| interval_floor_header(&r.text)) {
        for elev in rows
            .iter()
            .filter(|r| elev_header(&r.text) && header_unit(&r.text).is_some())
        {
            let d = [
                elev.point[0] - floor.point[0],
                elev.point[1] - floor.point[1],
            ];
            let cross = if d[0].abs() >= d[1].abs() { 0 } else { 1 };
            let along = 1 - cross;
            let separation = d[cross].abs();
            if separation <= 1e-6 || d[along].abs() > separation * 0.3 {
                continue;
            }
            // Interval row interpretation needs the authored structural
            // datum header (possibly split over multiple adjacent text rows).
            let structural_header = rows.iter().find(|r| {
                let t = r.text.to_lowercase();
                (t.contains("结构板面")
                    || t.contains("结构楼面")
                    || t.contains("structural datum")
                    || t.contains("structural level"))
                    && (r.point[cross] - elev.point[cross]).abs() <= separation * 0.3
                    && (r.point[along] - elev.point[along]).abs() <= separation * 0.4
            });
            if structural_header.is_none() {
                continue;
            }
            let unit = header_unit(&elev.text).unwrap();
            let ordinal = rows
                .iter()
                .filter_map(|r| {
                    let k = level_key(&r.text)?;
                    ((r.point[cross] - floor.point[cross]).abs() <= separation * 0.35
                        && (r.point[along] - floor.point[along]).abs() > separation * 0.12
                        && (k.starts_with("floor_") || k == "roof" || k == "attic"))
                        .then_some((k, r))
                })
                .collect::<Vec<_>>();
            if ordinal.len() < 2 {
                continue;
            }
            // Text anchors can be left-justified under a centered header.
            // Group numerical entries by actual column coordinate rather
            // than requiring their X to equal the header anchor exactly.
            let mut candidates = rows
                .iter()
                .filter_map(|r| {
                    let n = number(&r.text)?;
                    ((r.point[cross] - elev.point[cross]).abs() <= separation * 0.48
                        && (r.point[along] - elev.point[along]).abs() > separation * 0.12)
                        .then_some((r, n * unit))
                })
                .collect::<Vec<_>>();
            candidates.sort_by(|a, b| a.0.point[cross].total_cmp(&b.0.point[cross]));
            let mut lanes = Vec::<Vec<(&Label, f64)>>::new();
            for c in candidates {
                if let Some(l) = lanes
                    .last_mut()
                    .filter(|l| (c.0.point[cross] - l[0].0.point[cross]).abs() <= separation * 0.10)
                {
                    l.push(c);
                } else {
                    lanes.push(vec![c]);
                }
            }
            let mut valid = Vec::new();
            for mut lane in lanes.into_iter().filter(|l| l.len() >= 3) {
                lane.sort_by(|a, b| a.0.point[along].total_cmp(&b.0.point[along]));
                if lane
                    .windows(2)
                    .any(|w| (w[0].0.point[along] - w[1].0.point[along]).abs() < separation * 0.01)
                {
                    continue;
                }
                let mut intervals = Vec::<Value>::new();
                for (key, ord) in &ordinal {
                    let y = ord.point[along];
                    let pair = lane
                        .windows(2)
                        .find(|w| w[0].0.point[along] < y && y < w[1].0.point[along]);
                    let Some(w) = pair else {
                        continue;
                    };
                    let gap = w[1].0.point[along] - w[0].0.point[along];
                    let fraction = (y - w[0].0.point[along]) / gap;
                    if !(0.12..=0.88).contains(&fraction) || w[0].1 == w[1].1 {
                        continue;
                    }
                    let (lower, upper) = if w[0].1 < w[1].1 {
                        (w[0], w[1])
                    } else {
                        (w[1], w[0])
                    };
                    let difference = upper.1 - lower.1;
                    let mut height = json!({"state":"height_column_not_bound"});
                    for header in rows
                        .iter()
                        .filter(|r| height_header(&r.text) && header_unit(&r.text).is_some())
                    {
                        let h_sep = (header.point[cross] - elev.point[cross]).abs();
                        if h_sep < separation * 0.35
                            || (header.point[along] - elev.point[along]).abs() > separation * 0.3
                        {
                            continue;
                        }
                        let raw_candidates = rows
                            .iter()
                            .filter_map(|r| {
                                let n = number(&r.text)?;
                                ((r.point[cross] - header.point[cross]).abs() <= separation * 0.48
                                    && (r.point[along] - y).abs() <= gap * 0.2)
                                    .then_some((r, n))
                            })
                            .collect::<Vec<_>>();
                        if raw_candidates.len() == 1 {
                            let (raw, n) = raw_candidates[0];
                            let u = header_unit(&header.text).unwrap();
                            let declared = n * u;
                            height = json!({"state":if (declared-difference).abs()<=1e-8{"agrees_with_adjacent_datums"}else{"declared_height_conflicts_with_adjacent_datums"},
                                "height_header_reference":header.source,"height_label_reference":raw.source,"raw_height_text":raw.text,
                                "declared_height_header_unit_to_metres":u,"declared_raw_height_m":declared,
                                "adjacent_structural_datum_difference_m":difference,"automatic_unit_reinterpretation":false});
                        }
                    }
                    intervals.push(json!({"interval_key":key,"raw_level_label":ord.text,"ordinal_reference":ord.source,
                        "lower_level_key":format!("interval_{key}_lower"),"upper_level_key":format!("interval_{key}_upper"),
                        "lower_elevation_m":lower.1,"upper_elevation_m":upper.1,"nominal_span_m":difference,
                        "lower_datum_reference":lower.0.source,"upper_datum_reference":upper.0.source,
                        "ordinal_fraction_between_source_rows":fraction,"height_column_evidence":height,"measurement_verified":false}));
                }
                let keys = intervals
                    .iter()
                    .map(|r| r["interval_key"].as_str().unwrap())
                    .collect::<BTreeSet<_>>();
                if intervals.len() < 2 || keys.len() != intervals.len() {
                    continue;
                }
                let mut floor_rows = intervals
                    .iter()
                    .filter_map(|r| {
                        let n = r["interval_key"]
                            .as_str()?
                            .strip_prefix("floor_")?
                            .parse::<u32>()
                            .ok()?;
                        Some((n, r))
                    })
                    .collect::<Vec<_>>();
                floor_rows.sort_by_key(|r| r.0);
                // Require actual consecutive floors to share the intermediate
                // datum; disconnected numeric rows aren't a level schedule.
                if floor_rows.len() < 2
                    || !floor_rows.windows(2).any(|w| {
                        w[0].0 + 1 == w[1].0
                            && w[0].1["upper_elevation_m"] == w[1].1["lower_elevation_m"]
                    })
                {
                    continue;
                }
                if floor_rows.windows(2).any(|w| {
                    w[0].0 + 1 == w[1].0
                        && w[0].1["upper_elevation_m"] != w[1].1["lower_elevation_m"]
                }) {
                    continue;
                }
                valid.push(intervals);
            }
            if valid.len() != 1 {
                continue;
            }
            let intervals = valid.pop().unwrap();
            let endpoint_rows=intervals.iter().flat_map(|r|[
                json!({"level_key":r["lower_level_key"],"raw_level_label":r["raw_level_label"],"elevation_m":r["lower_elevation_m"],"datum_role":"interval_lower",
                    "level_label_reference":r["ordinal_reference"],"elevation_label_reference":r["lower_datum_reference"],"measurement_verified":false}),
                json!({"level_key":r["upper_level_key"],"raw_level_label":r["raw_level_label"],"elevation_m":r["upper_elevation_m"],"datum_role":"interval_upper",
                    "level_label_reference":r["ordinal_reference"],"elevation_label_reference":r["upper_datum_reference"],"measurement_verified":false})
            ]).collect::<Vec<_>>();
            tables.push(json!({"table_role":"structural_elevation","table_layout":"ordinal_between_adjacent_datums","source_unit_to_metres":unit,
                "floor_header_reference":floor.source,"elevation_header_reference":elev.source,
                "structural_split_header_reference":structural_header.unwrap().source,"rows":endpoint_rows,"interval_rows":intervals,
                "physical_measurement_verified":false}));
        }
    }
    tables
}
// Explicit structural schedule with independent text-anchor shifts. A complete
// ordered table and its declared heights must agree, rather than joining nearby
// arbitrary numbers. Datum qualifiers are preserved separately from finished levels.
fn ordered_number(t: &str) -> Option<(f64, Option<&str>)> {
    let t = t.trim();
    if let Some(n) = number(t) {
        return Some((n, None));
    }
    let (a, b) = t.split_once('\u{ff08}').or_else(|| t.split_once('('))?;
    let q = b
        .strip_suffix('\u{ff09}')
        .or_else(|| b.strip_suffix(')'))?
        .trim();
    if ![
        "\u{57fa}\u{9876}",
        "\u{57fa}\u{7840}\u{9876}",
        "foundation top",
    ]
    .contains(&q.to_lowercase().as_str())
    {
        return None;
    }
    Some((number(a)?, Some(q)))
}
pub(crate) fn ordered_level_key(t: &str) -> Option<String> {
    let roof = t.contains("\u{5c4b}\u{9762}") || t.contains("\u{5c4b}\u{9876}");
    if t.contains("\u{673a}\u{623f}") && roof {
        return Some("machine_room_roof".into());
    }
    if t.contains("\u{697c}\u{68af}") && roof
        || t.to_ascii_lowercase().contains("stair") && t.to_ascii_lowercase().contains("roof")
    {
        return Some("stair_roof".into());
    }
    level_key(t)
}
fn ordered_structural_title(t: &str) -> bool {
    let lower = t.to_lowercase();
    // The independent aligned height header already proves the height-column
    // role. A structural floor-elevation title need not repeat "height".
    (t.contains("\u{7ed3}\u{6784}")
        && t.contains("\u{6807}\u{9ad8}")
        && (t.contains("\u{5c42}\u{9ad8}") || t.contains("\u{697c}\u{9762}")))
        || (lower.contains("structural")
            && lower.contains("elevation")
            && (lower.contains("height") || lower.contains("floor") || lower.contains("storey")))
}
fn ordered_median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[v.len() / 2])
}
fn ordered_group(rows: &[Label]) -> Vec<Value> {
    let mut tables = Vec::new();
    for floor in rows.iter().filter(|l| floor_header(&l.text)) {
        for elev in rows
            .iter()
            .filter(|l| elev_header(&l.text) && header_unit(&l.text).is_some())
        {
            let dx = elev.point[0] - floor.point[0];
            let dy = elev.point[1] - floor.point[1];
            let span = dx.hypot(dy);
            if span <= 1e-7 {
                continue;
            }
            let u = [dx / span, dy / span];
            let p = |l: &Label| project(l.point, floor.point, u);
            let unit = header_unit(&elev.text).unwrap();
            for height in rows
                .iter()
                .filter(|l| height_header(&l.text) && header_unit(&l.text) == Some(unit))
            {
                let [hx, hy] = p(height);
                if hy.abs() > span * 0.05 || hx <= span || hx > span * 4. {
                    continue;
                }
                let titles = rows
                    .iter()
                    .filter(|r| {
                        let [x, y] = p(r);
                        ordered_structural_title(&r.text)
                            && x >= -span * 2.
                            && x <= hx + span
                            && y.abs() <= span * 2.
                    })
                    .collect::<Vec<_>>();
                let [title] = titles.as_slice() else {
                    continue;
                };
                let next = rows
                    .iter()
                    .map(p)
                    .filter(|q| q[1].abs() <= span * 0.05 && q[0] > hx + span * 0.05)
                    .map(|q| q[0])
                    .min_by(f64::total_cmp);
                let right = next.map_or(hx + (hx - span) / 2., |x| (x + hx) / 2.);
                for sign in [-1., 1.] {
                    let mut a = Vec::new();
                    let mut b = Vec::new();
                    let mut c = Vec::new();
                    for row in rows {
                        let [x, y] = p(row);
                        let y = y * sign;
                        if y <= span * 0.1 || y > span * 20. {
                            continue;
                        }
                        if x > -span * 0.45 && x < span / 2. {
                            if let Some(k) = ordered_level_key(&row.text) {
                                a.push((y, k, row));
                            }
                        } else if x >= span / 2. && x < (hx + span) / 2. {
                            if let Some((n, q)) = ordered_number(&row.text) {
                                b.push((y, n * unit, q, row));
                            }
                        } else if x >= (hx + span) / 2. && x < right {
                            if let Some(n) = number(&row.text) {
                                c.push((y, n * unit, row));
                            }
                        }
                    }
                    a.sort_by(|x, y| x.0.total_cmp(&y.0));
                    b.sort_by(|x, y| x.0.total_cmp(&y.0));
                    c.sort_by(|x, y| x.0.total_cmp(&y.0));
                    let n = a.len();
                    if n < 3 || b.len() != n || c.len() != n - 1 {
                        continue;
                    }
                    if a.iter().map(|x| &x.1).collect::<BTreeSet<_>>().len() != n {
                        continue;
                    }
                    let spacings = a
                        .windows(2)
                        .map(|v| v[1].0 - v[0].0)
                        .chain(b.windows(2).map(|v| v[1].0 - v[0].0))
                        .chain(c.windows(2).map(|v| v[1].0 - v[0].0))
                        .collect::<Vec<_>>();
                    let Some(pitch) = ordered_median(spacings.clone()) else {
                        continue;
                    };
                    if pitch <= 0. || spacings.iter().any(|v| (v - pitch).abs() > pitch * 0.12) {
                        continue;
                    }
                    let shifts = a.iter().zip(&b).map(|(x, y)| y.0 - x.0).collect::<Vec<_>>();
                    let Some(shift) = ordered_median(shifts.clone()) else {
                        continue;
                    };
                    if shift.abs() > pitch * 0.48
                        || shifts.iter().any(|v| (v - shift).abs() > pitch * 0.12)
                        || b.iter()
                            .zip(&c)
                            .any(|(x, y)| (x.0 - y.0).abs() > pitch * 0.12)
                    {
                        continue;
                    }
                    if b.windows(2)
                        .zip(&c)
                        .any(|(v, h)| v[1].1 <= v[0].1 || ((v[1].1 - v[0].1) - h.1).abs() > 1e-6)
                    {
                        continue;
                    }
                    let mut intervals = Vec::new();
                    let mut endpoint_rows = Vec::new();
                    for i in 0..n - 1 {
                        let key = &a[i].1;
                        let lower = &b[i];
                        let upper = &b[i + 1];
                        let h = &c[i];
                        let lower_key = format!("interval_{key}_lower");
                        let upper_key = format!("interval_{key}_upper");
                        intervals.push(json!({"interval_key":key,"raw_level_label":a[i].2.text,"ordinal_reference":a[i].2.source,"lower_level_key":lower_key,"upper_level_key":upper_key,"lower_elevation_m":lower.1,"upper_elevation_m":upper.1,"nominal_span_m":upper.1-lower.1,"lower_datum_reference":lower.3.source,"upper_datum_reference":upper.3.source,"lower_datum_qualifier":lower.2,"upper_datum_qualifier":upper.2,"height_column_evidence":{"state":"agrees_with_adjacent_datums","height_header_reference":height.source,"height_label_reference":h.2.source,"raw_height_text":h.2.text,"declared_height_header_unit_to_metres":unit,"declared_raw_height_m":h.1,"adjacent_structural_datum_difference_m":upper.1-lower.1,"automatic_unit_reinterpretation":false},"measurement_verified":false}));
                        for (key, datum, role, ordinal) in [
                            (&lower_key, lower, "interval_lower", &a[i]),
                            (&upper_key, upper, "interval_upper", &a[i + 1]),
                        ] {
                            endpoint_rows.push(json!({"level_key":key,"raw_level_label":ordinal.2.text,"elevation_m":datum.1,"datum_qualifier":datum.2,"datum_role":role,"level_label_reference":ordinal.2.source,"elevation_label_reference":datum.3.source,"measurement_verified":false}));
                        }
                    }
                    tables.push(json!({"table_role":"structural_elevation","table_layout":"ordered_columns_with_independent_text_anchors","source_unit_to_metres":unit,"floor_header_reference":floor.source,"elevation_header_reference":elev.source,"height_header_reference":height.source,"structural_title_reference":title.source,"row_pitch_m":pitch,"column_anchor_shift_m":shift,"rows":endpoint_rows,"interval_rows":intervals,"physical_measurement_verified":false,"finished_floor_mapping_verified":false}));
                }
            }
        }
    }
    tables
}
// Some source sets express column continuity by exact elevations in the
// primary registered plan title, not a traditional storey table. The signed
// numeric bounds are usable only with an actual explicit elevation unit note.
// Foundation-to-known-height titles retain unknown lower bounds.
fn adjacent_title_fragments<'a>(
    inventory: &Value,
    labels: &'a [Value],
    actual: &Value,
    scope: &Value,
    span: &regex::Regex,
) -> Vec<(f64, &'a Value)> {
    let r = &actual["native_row"];
    let Some(p) = serde_json::from_value::<[f64; 3]>(r["nominal_world_anchor_metres"].clone()).ok()
    else {
        return vec![];
    };
    let Some(dir) = serde_json::from_value::<[f64; 3]>(
        r["direction_evidence"]["world_text_or_baseline_direction"].clone(),
    )
    .ok() else {
        return vec![];
    };
    let Some(b) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()).ok() else {
        return vec![];
    };
    let radius = (b[2] - b[0]).hypot(b[3] - b[1]) / 2.;
    let distance = |a: [f64; 3], q: [f64; 3]| {
        let d = [q[0] - a[0], q[1] - a[1], q[2] - a[2]];
        (
            ((d[0] * dir[0] + d[1] * dir[1]).abs()),
            (d[0] * dir[1] - d[1] * dir[0]).abs(),
        )
    };

    let mut out = Vec::new();
    for l in labels {
        let q = &l["native_row"];
        if q["effective_layer"] != r["effective_layer"]
            || q["occurrence_path"] != r["occurrence_path"]
            || q["direction_evidence"]["world_text_or_baseline_direction"]
                != r["direction_evidence"]["world_text_or_baseline_direction"]
        {
            continue;
        }
        let Some(text) = q["display_text"].as_str() else {
            continue;
        };
        if !span.is_match(text) {
            continue;
        }
        let Some(anchor) =
            serde_json::from_value::<[f64; 3]>(q["nominal_world_anchor_metres"].clone()).ok()
        else {
            continue;
        };
        let (d, off) = distance(p, anchor);
        if d <= 0. || d > radius || off > 1e-7 || p[2] != anchor[2] {
            continue;
        }
        // A fragment belongs to the unique closest primary title on its authored baseline.
        let competes = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["title_candidates"].get(0))
            .any(|t| {
                if t["source"] == r["source"] && t["occurrence_path"] == r["occurrence_path"] {
                    return false;
                }
                if t["layer"] != r["effective_layer"]
                    || t["occurrence_path"] != r["occurrence_path"]
                {
                    return false;
                }
                let Some(a) = serde_json::from_value::<[f64; 2]>(t["anchor_xy_m"].clone()).ok()
                else {
                    return false;
                };
                let (other, cross) = distance([a[0], a[1], p[2]], anchor);
                cross <= 1e-7 && other <= d + 1e-7
            });
        if !competes {
            out.push((d, l));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}
fn title_span_tables(inventory: &Value) -> (Vec<Value>, Vec<Value>) {
    let units=regex::Regex::new(r"(?i)(?:\u{6807}\u{9ad8}\s*(?:\u{5747})?\s*\u{4ee5}\s*(\u{6beb}\u{7c73}|\u{7c73})\s*\u{4e3a}\u{5355}\u{4f4d}|elevations?\s+(?:are\s+)?in\s+(millimetres|millimeters|metres|meters))").unwrap();
    let span=regex::Regex::new(r"(?i)(?:\u{6807}\u{9ad8}|elevation)\s*([+-]?\d+(?:\.\d+)?)\s*(?:~|\u{ff5e}|\u{81f3}|\u{2014}|to)\s*(?:(?:\u{6807}\u{9ad8}|elevation)\s*)?([+-]?\d+(?:\.\d+)?)").unwrap();
    let upper_only=regex::Regex::new(r"(?i)(?:\u{57fa}\u{7840}|foundation)\s*(?:~|\u{ff5e}|\u{81f3}|\u{2014}|to)\s*(?:\u{6807}\u{9ad8}|elevation)\s*([+-]?\d+(?:\.\d+)?)").unwrap();
    let labels = inventory["native_label_evidence"]["labels"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let source = |l: &Value| {
        let r = &l["native_row"];
        json!({"source_sha256":inventory["source_sha256"],"native_label_receipt_sha256":l["native_label_receipt_sha256"],"source":r["source"],"occurrence_path":r["occurrence_path"],"raw_text":r["display_text"],"source_anchor_metres":r["nominal_world_anchor_metres"],"effective_layer":r["effective_layer"]})
    };
    let mut unit_values = BTreeSet::new();
    let mut unit_refs = Vec::new();
    let mut zero_refs = Vec::new();
    for l in labels {
        let Some(t) = l["native_row"]["display_text"].as_str() else {
            continue;
        };
        for c in units.captures_iter(t) {
            let u = c
                .get(1)
                .or_else(|| c.get(2))
                .unwrap()
                .as_str()
                .to_lowercase();
            let factor: f64 = if u == "\u{6beb}\u{7c73}" || u.starts_with("milli") {
                0.001
            } else {
                1.0
            };
            unit_values.insert(factor.to_bits());
            unit_refs.push(source(l));
        }
        if (t.contains("\u{00b1}0.000") || t.contains("+/-0.000"))
            && (t.contains("\u{5730}\u{9762}\u{6807}\u{9ad8}")
                || t.to_lowercase().contains("floor elevation"))
        {
            zero_refs.push(source(l));
        }
    }
    let unit =
        (unit_values.len() == 1).then(|| f64::from_bits(*unit_values.iter().next().unwrap()));
    let mut tables = Vec::new();
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();
    for scope in inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(id) = scope["sheet_grid_candidate_id"].as_str() else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        let Some(titles) = scope["title_candidates"].as_array() else {
            continue;
        };
        let Some(title) = titles.first() else {
            continue;
        };
        let Some(text) = title["raw_text"].as_str() else {
            continue;
        };
        let lower = text.to_lowercase();
        let column_role = (text.contains("\u{67f1}") && text.contains("\u{5e73}\u{9762}\u{56fe}"))
            || (lower.contains("column") && lower.contains("plan"));
        if !column_role || text.chars().count() > 60 {
            continue;
        }
        let Some(dist) = title["distance_to_grid_bounds_m"].as_f64() else {
            continue;
        };
        if titles.iter().skip(1).any(|t| {
            t["distance_to_grid_bounds_m"]
                .as_f64()
                .is_some_and(|d| (d - dist).abs() < 1e-7)
                && t["raw_text"] != text
        }) {
            continue;
        }
        let Some(actual) = labels.iter().find(|l| {
            l["native_label_receipt_sha256"] == title["native_label_receipt_sha256"]
                && l["native_row"]["source"] == title["source"]
                && l["native_row"]["occurrence_path"] == title["occurrence_path"]
                && l["native_row"]["display_text"] == text
        }) else {
            continue;
        };
        let title_ref = source(actual);
        let raw_spans = span.captures_iter(text).collect::<Vec<_>>();
        let maybe_upper = upper_only.captures(text).and_then(|c| number(&c[1]));
        let mut evidence_ref = title_ref.clone();
        let mut used_unit = unit;
        let mut basis = "explicit_column_plan_title_continuous_span";
        let mut endpoints = raw_spans
            .first()
            .filter(|_| raw_spans.len() == 1)
            .and_then(|c| Some((number(&c[1])?, number(&c[2])?)));
        let mut upper = maybe_upper;
        if endpoints.is_none() && upper.is_none() {
            let fragment_pattern=regex::Regex::new(r"(?i)^\s*(?:[+-]?\d+(?:\.\d+)?\s*)?(?:~|\u{ff5e}|\u{81f3}|\u{2014}|to)\s*[+-]?\d+(?:\.\d+)?\s*(?:mm|m)\s*$").unwrap();
            let nearby =
                adjacent_title_fragments(inventory, labels, actual, scope, &fragment_pattern);
            // More than one adjacent authored numeric fragment is ambiguous even if one is closer.
            if nearby.len() != 1 {
                if !nearby.is_empty() {
                    candidates.push(json!({"source_scope_id":id,"actual_title_reference":title_ref,"state":"competing_adjacent_elevation_fragments","actual_elevation_fragment_candidates":nearby.iter().map(|(_,l)|source(l)).collect::<Vec<_>>(),"native_geometry_generated":false}));
                }
                continue;
            }
            let (_, fragment) = nearby[0];
            let t = fragment["native_row"]["display_text"]
                .as_str()
                .unwrap_or("");
            let re=regex::Regex::new(r"(?i)^\s*([+-]?\d+(?:\.\d+)?)?\s*(?:~|\u{ff5e}|\u{81f3}|\u{2014}|to)\s*([+-]?\d+(?:\.\d+)?)\s*(mm|m)\s*$").unwrap();
            let Some(c) = re.captures(t) else {
                continue;
            };
            used_unit = Some(if c[3].eq_ignore_ascii_case("mm") {
                0.001
            } else {
                1.
            });
            let Some(hi) = number(&c[2]) else {
                continue;
            };
            if let Some(lo) = c.get(1).and_then(|m| number(m.as_str())) {
                endpoints = Some((lo, hi));
            } else {
                upper = Some(hi);
            }
            evidence_ref = source(fragment);
            basis = "same_authored_baseline_unique_adjacent_column_plan_span";
        }
        let Some(unit) = used_unit else {
            candidates.push(json!({"source_scope_id":id,"actual_title_reference":title_ref,"state":"explicit_elevation_unit_unresolved","native_geometry_generated":false}));
            continue;
        };
        if let Some(upper) = upper.filter(|_| endpoints.is_none()) {
            candidates.push(json!({"source_scope_id":id,"actual_title_reference":title_ref,"actual_elevation_fragment_reference":evidence_ref,"nominal_source_basis":basis,"explicit_elevation_unit_to_metres":unit,"actual_elevation_unit_references":unit_refs,"state":"unknown_foundation_lower_datum","lower_elevation_m":null,"upper_elevation_m":upper*unit,"native_geometry_generated":false}));
            continue;
        }
        let Some((lo, hi)) = endpoints else {
            continue;
        };
        let (lo, hi) = (lo * unit, hi * unit);
        if hi <= lo {
            continue;
        }
        let key = format!("source_title_column_span_{id}");
        let lower_key = format!("{key}_lower");
        let upper_key = format!("{key}_upper");
        let interval = json!({"interval_key":key,"source_scope_id":id,"raw_level_label":text,"lower_level_key":lower_key,"upper_level_key":upper_key,"lower_elevation_m":lo,"upper_elevation_m":hi,"nominal_span_m":hi-lo,"actual_source_title_reference":title_ref,"actual_elevation_unit_references":unit_refs,"actual_local_zero_datum_notes":zero_refs,"lower_datum_reference":evidence_ref,"upper_datum_reference":evidence_ref,"nominal_source_basis":basis,"finished_floor_equivalence_assumed":false,"measurement_verified":false});
        let endpoint_rows=[(&lower_key,lo,"title_span_lower"),(&upper_key,hi,"title_span_upper")].iter().map(|(key,z,role)|json!({"level_key":key,"raw_level_label":text,"elevation_m":z,"datum_role":role,"level_label_reference":title_ref,"elevation_label_reference":evidence_ref,"actual_elevation_unit_references":unit_refs,"measurement_verified":false})).collect::<Vec<_>>();
        candidates.push(json!({"source_scope_id":id,"actual_title_reference":title_ref,"actual_elevation_fragment_reference":evidence_ref,"nominal_source_basis":basis,"state":"explicit_source_column_span_candidate","interval_key":key,"lower_level_key":lower_key,"upper_level_key":upper_key,"lower_elevation_m":lo,"upper_elevation_m":hi,"explicit_elevation_unit_to_metres":unit,"actual_elevation_unit_references":unit_refs,"native_geometry_generated":false}));
        tables.push(json!({"table_role":"structural_elevation","table_layout":"explicit_primary_source_column_title_span","source_unit_to_metres":unit,"actual_source_title_reference":title_ref,"actual_elevation_unit_references":unit_refs,"rows":endpoint_rows,"interval_rows":[interval],"physical_measurement_verified":false,"finished_floor_mapping_verified":false}));
    }
    (tables, candidates)
}
/// A standalone structural beam-plan elevation is a source datum candidate, not a proven beam top.
fn structural_plan_elevation_tables(inventory: &Value, slab: bool) -> (Vec<Value>, Vec<Value>) {
    let pattern = regex::Regex::new(r"(?i)^\s*([+-]?\d+(?:\.\d+)?)\s*(mm|m)\s*$").unwrap();
    let labels = inventory["native_label_evidence"]["labels"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut tables = Vec::new();
    let mut candidates = Vec::new();
    let source = |l: &Value| {
        let r = &l["native_row"];
        json!({"source_sha256":inventory["source_sha256"],"native_label_receipt_sha256":l["native_label_receipt_sha256"],"native_row":r})
    };
    for scope in inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(id) = scope["sheet_grid_candidate_id"].as_str() else {
            continue;
        };
        let Some(t) = scope["title_candidates"].get(0) else {
            continue;
        };
        let Some(text) = t["raw_text"].as_str() else {
            continue;
        };
        let low = text.to_ascii_lowercase();
        let role_ok = if slab {
            (text.contains("\u{677f}") && text.contains("\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{56fe}"))
                || low.contains("slab") && low.contains("plan")
        } else {
            (text.contains("\u{6881}") && text.contains("\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{56fe}"))
                || low.contains("beam") && low.contains("plan")
        };
        if text.chars().count() > 60 || !role_ok {
            continue;
        }
        let Some(actual) = labels.iter().find(|l| {
            l["native_label_receipt_sha256"] == t["native_label_receipt_sha256"]
                && l["native_row"]["source"] == t["source"]
                && l["native_row"]["occurrence_path"] == t["occurrence_path"]
                && l["native_row"]["display_text"] == text
        }) else {
            continue;
        };
        let nearby = adjacent_title_fragments(inventory, labels, actual, scope, &pattern);
        let [(distance, fragment)] = nearby.as_slice() else {
            if !nearby.is_empty() {
                candidates.push(json!({"source_scope_id":id,"state":"competing_adjacent_plan_elevations","actual_title_reference":source(actual),"actual_fragment_candidates":nearby.iter().map(|(_,r)|source(r)).collect::<Vec<_>>(),"beam_top_verified":false}));
            }
            continue;
        };
        let Some(cap) = pattern.captures(
            fragment["native_row"]["display_text"]
                .as_str()
                .unwrap_or(""),
        ) else {
            continue;
        };
        let Some(z) = number(&cap[1]) else {
            continue;
        };
        let unit = if cap[2].eq_ignore_ascii_case("mm") {
            0.001
        } else {
            1.
        };
        let z = z * unit;
        let key = format!(
            "source_{}_plan_elevation_{id}",
            if slab { "slab" } else { "beam" }
        );
        let evidence = json!({"source_scope_id":id,"state":if slab {"nominal_structural_slab_plan_elevation_candidate"}else{"nominal_structural_beam_plan_elevation_candidate"},"actual_title_reference":source(actual),"actual_elevation_fragment_reference":source(fragment),"same_authored_baseline_distance_m":distance,"explicit_unit_to_metres":unit,"elevation_m":z,"level_key":key,"beam_top_verified":false,"slab_top_verified":false,"nominal_plan_top_interpretation_requires_confirmation":true,"measurement_verified":false});
        tables.push(json!({"table_role":"structural_elevation","table_layout":if slab {"actual_adjacent_slab_plan_title_elevation"}else{"actual_adjacent_beam_plan_title_elevation"},"rows":[{"level_key":key,"elevation_m":z,"datum_role":if slab {"nominal_structural_slab_plan_elevation"}else{"nominal_structural_beam_plan_elevation"},"source_evidence":evidence,"measurement_verified":false}],"interval_rows":[],"physical_measurement_verified":false,"finished_floor_mapping_verified":false}));
        candidates.push(evidence);
    }
    (tables, candidates)
}

/// Structural plans may carry one or multiple explicitly authored elevations,
/// not a continuous interval. Pair the title and a local role-specific note
/// with a declared unit before admitting any individual nominal datum.
fn structural_plan_role_note_datums(inventory: &Value, single: bool) -> (Vec<Value>, Vec<Value>) {
    let title = regex::Regex::new(r"(?i)^\s*(?:\u{6807}\u{9ad8}|elevations?)\s*([+-]?\d+(?:\.\d+)?(?:\s*[,、，]\s*[+-]?\d+(?:\.\d+)?)*)\s*(?:\u{5904})?\s*(\u{6881}\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{56fe}|\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{56fe}|beam\s+(?:structural\s+)?plan|structural\s+(?:floor\s+)?plan)\s*$").unwrap();
    let note = regex::Regex::new(r"(?i)(\u{697c}\u{9762}\u{6807}\u{9ad8}|\u{7ed3}\u{6784}\u{677f}\u{9762}\u{6807}\u{9ad8}|\u{6881}\u{9876}(?:\u{57fa}\u{51c6})?\u{6807}\u{9ad8}|structural\s+floor\s+elevations?|beam\s+top\s+elevations?)\s*(?:\u{4e3a}|[:：=])?\s*([+-]?\d+(?:\.\d+)?(?:\s*[,、，]\s*[+-]?\d+(?:\.\d+)?)*)\s*(mm|m|\u{7c73}|\u{6beb}\u{7c73})").unwrap();
    let values = |text: &str| -> Option<Vec<f64>> {
        let mut rows = text
            .split([',', '、', '，'])
            .map(|t| number(t.trim()))
            .collect::<Option<Vec<_>>>()?;
        if rows.is_empty() || (single && rows.len() != 1) || rows.iter().any(|v| !v.is_finite()) {
            return None;
        }
        rows.sort_by(f64::total_cmp);
        rows.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        ((rows.len() == 1) == single).then_some(rows)
    };
    let beam_role = |s: &str| s.contains('梁') || s.to_ascii_lowercase().contains("beam");
    let labels = inventory["native_label_evidence"]["labels"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let locate = |l: &Value| {
        serde_json::from_value::<[f64; 3]>(l["native_row"]["nominal_world_anchor_metres"].clone())
            .ok()
    };
    let source = |l: &Value| json!({"source_sha256":inventory["source_sha256"],"native_label_receipt_sha256":l["native_label_receipt_sha256"],"native_row":l["native_row"]});
    let mut scopes: Vec<(&str, [f64; 4], bool, Vec<f64>, Vec<&Value>)> = Vec::new();
    for scope in inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(id) = scope["sheet_grid_candidate_id"].as_str() else {
            continue;
        };
        let Ok(bounds) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone())
        else {
            continue;
        };
        for t in scope["title_candidates"].as_array().into_iter().flatten() {
            let Some(text) = t["raw_text"].as_str() else {
                continue;
            };
            let Some(cap) = title.captures(text) else {
                continue;
            };
            let Some(v) = values(&cap[1]) else {
                continue;
            };
            let Some(actual) = labels.iter().find(|l| {
                l["native_label_receipt_sha256"] == t["native_label_receipt_sha256"]
                    && l["native_row"]["source"] == t["source"]
                    && l["native_row"]["occurrence_path"] == t["occurrence_path"]
                    && l["native_row"]["display_text"] == text
            }) else {
                continue;
            };
            let beam = beam_role(&cap[2]);
            if let Some((_, _, _, _, refs)) = scopes
                .iter_mut()
                .find(|(sid, _, r, n, _)| *sid == id && *r == beam && *n == v)
            {
                if !refs.contains(&actual) {
                    refs.push(actual);
                }
            } else {
                scopes.push((id, bounds, beam, v, vec![actual]));
            }
        }
    }
    let distance = |p: [f64; 3], b: [f64; 4]| -> f64 {
        (b[0] - p[0])
            .max(0.)
            .max(p[0] - b[2])
            .hypot((b[1] - p[1]).max(0.).max(p[1] - b[3]))
    };
    let mut tables = Vec::new();
    let mut candidates = Vec::new();
    for (id, b, beam, v, actual_refs) in &scopes {
        let actual = actual_refs[0];
        let title_refs = actual_refs.iter().map(|l| source(l)).collect::<Vec<_>>();
        let radius = (b[2] - b[0]).hypot(b[3] - b[1]) * 0.5;
        let mut notes = Vec::new();
        for l in labels {
            let Some(text) = l["native_row"]["display_text"].as_str() else {
                continue;
            };
            let Some(cap) = note.captures(text) else {
                continue;
            };
            if beam_role(&cap[1]) != *beam {
                continue;
            }
            let Some(n) = values(&cap[2]) else {
                continue;
            };
            if n != *v {
                continue;
            }
            let Some(p) = locate(l) else {
                continue;
            };
            let d = distance(p, *b);
            if d > radius
                || scopes.iter().any(|(other, bb, other_beam, vv, _)| {
                    other != id && other_beam == beam && vv == v && distance(p, *bb) <= d + 1e-7
                })
            {
                continue;
            }
            let multiplier = if cap[3].eq_ignore_ascii_case("mm") || &cap[3] == "毫米" {
                0.001
            } else {
                1.
            };
            notes.push((l, d, multiplier));
        }
        if notes.is_empty() || notes.iter().any(|(_, _, u)| *u != notes[0].2) {
            candidates.push(json!({"source_scope_id":id,"state":if single { "single_structural_plan_elevation_unit_or_local_note_unresolved" } else { "shared_structural_plan_elevation_unit_or_local_note_unresolved" },"actual_title_reference":source(actual),"actual_title_references":title_refs,"authored_elevation_values":v,"measurement_verified":false}));
            continue;
        }
        let unit = notes[0].2;
        let note_refs = notes
            .iter()
            .map(|(l, d, _)| json!({"actual_note":source(l),"distance_to_source_scope_m":d}))
            .collect::<Vec<_>>();
        for (ordinal, raw) in v.iter().enumerate() {
            let z = raw * unit;
            let role = if *beam {
                "nominal_structural_beam_top"
            } else {
                "nominal_structural_floor_plan_elevation"
            };
            let key = if single {
                format!(
                    "source_{}_plan_elevation_{id}",
                    if *beam { "beam" } else { "slab" }
                )
            } else {
                format!(
                    "source_shared_{}_plan_elevation_{}_{ordinal}",
                    if *beam { "beam" } else { "floor" },
                    id
                )
            };
            if single {
                let evidence = json!({"source_scope_id":id,"state":if *beam {"nominal_structural_beam_plan_elevation_candidate"} else {"nominal_structural_slab_plan_elevation_candidate"},
                    "datum_role":role,"actual_title_reference":source(actual),"actual_title_references":title_refs,"actual_local_elevation_unit_notes":note_refs,"explicit_unit_to_metres":unit,"elevation_m":z,"level_key":key,
                    "nominal_source_basis":"actual_single_plan_title_and_independent_role_note","beam_top_verified":false,"slab_top_verified":false,
                    "nominal_plan_top_interpretation_requires_confirmation":true,"physical_registration_verified":false,"measurement_verified":false});
                tables.push(json!({"table_role":"structural_elevation","table_layout":"actual_single_structural_plan_title_and_role_note","rows":[{"level_key":key,"elevation_m":z,"datum_role":role,"source_evidence":evidence,"measurement_verified":false}],"interval_rows":[],"physical_measurement_verified":false,"finished_floor_mapping_verified":false}));
                candidates.push(evidence);
                continue;
            }
            let evidence = json!({"source_scope_id":id,"state":"nominal_shared_structural_plan_elevation_candidate","datum_role":role,"actual_title_reference":source(actual),"actual_title_references":title_refs,"actual_local_elevation_unit_notes":note_refs,"authored_elevation_values":v,"explicit_unit_to_metres":unit,"elevation_m":z,"level_key":key,"shared_plan_geometry_reuse_is_candidate":true,"physical_registration_verified":false,"measurement_verified":false});
            tables.push(json!({"table_role":"structural_elevation","table_layout":"actual_shared_structural_plan_title_and_role_note","rows":[{"level_key":key,"elevation_m":z,"datum_role":role,"source_evidence":evidence,"measurement_verified":false}],"interval_rows":[],"physical_measurement_verified":false,"finished_floor_mapping_verified":false}));
            candidates.push(evidence);
        }
    }
    // Independent notes may corroborate competing titles in one physical
    // scope, but without region boundaries neither can be the full-plan top.
    // Keep every actual candidate for review, without generating duplicate
    // consensus keys. Uncorroborated alternatives do not block the valid role.
    let mut by_role = BTreeMap::<(String, String), BTreeSet<Vec<u64>>>::new();
    for c in &candidates {
        let Some(id) = c["source_scope_id"].as_str() else {
            continue;
        };
        let Some(role) = c["datum_role"].as_str() else {
            continue;
        };
        let Some(z) = c["elevation_m"].as_f64() else {
            continue;
        };
        let values = c["authored_elevation_values"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_f64)
                    .map(f64::to_bits)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| vec![z.to_bits()]);
        by_role
            .entry((id.to_owned(), role.to_owned()))
            .or_default()
            .insert(values);
    }
    let conflicts = by_role
        .into_iter()
        .filter_map(|(k, v)| (v.len() > 1).then_some(k))
        .collect::<BTreeSet<_>>();
    let conflicts_with = |c: &Value| {
        c["source_scope_id"]
            .as_str()
            .zip(c["datum_role"].as_str())
            .is_some_and(|(id, r)| conflicts.contains(&(id.to_owned(), r.to_owned())))
    };
    for c in &mut candidates {
        if conflicts_with(c) {
            c["state"] = json!("scope_local_competing_structural_role_elevations");
        }
    }
    tables.retain(|t| {
        !t["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|r| conflicts_with(&r["source_evidence"]))
    });
    (tables, candidates)
}
pub fn source_level_tables(inventory: &Value) -> Value {
    let mut grouped = BTreeMap::<String, Vec<Label>>::new();
    for l in inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let r = &l["native_row"];
        let Some(text) = r["display_text"].as_str() else {
            continue;
        };
        let Some(p) =
            serde_json::from_value::<[f64; 3]>(r["nominal_world_anchor_metres"].clone()).ok()
        else {
            continue;
        };
        if !p.iter().all(|x| x.is_finite()) {
            continue;
        }
        let layer = r["effective_layer"].as_str().unwrap_or("");
        let key = if r["occurrence_path"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            json!([r["occurrence_path"]]).to_string()
        } else {
            json!([layer, r["occurrence_path"]]).to_string()
        };
        grouped.entry(key).or_default().push(Label{text:text.trim().into(),point:[p[0],p[1]],
            source:json!({"source_sha256":inventory["source_sha256"],"native_label_receipt_sha256":l["native_label_receipt_sha256"],"source":r["source"],"occurrence_path":r["occurrence_path"],"raw_text":text,"source_anchor_metres":p,"effective_layer":layer})});
    }
    let mut tables = grouped
        .values()
        .flat_map(|rows| {
            let legacy = rows.first().is_some_and(|r| {
                let layer = r.source["effective_layer"].as_str().unwrap_or("");
                r.source["occurrence_path"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty())
                    || layer.contains("\u{5c42}\u{9ad8}")
                    || layer.contains("\u{6807}\u{9ad8}")
                    || layer.to_lowercase().contains("level")
                    || layer.to_lowercase().contains("elev")
            });
            let (mut paired, consumed) = aligned_multi_role_tables(rows);
            let remaining = if consumed.is_empty() {
                None
            } else {
                Some(
                    rows.iter()
                        .filter(|r| !consumed.contains(&r.source.to_string()))
                        .cloned()
                        .collect::<Vec<_>>(),
                )
            };
            let rows = remaining.as_deref().unwrap_or(rows);
            let mut t = if legacy {
                let mut t = parse_group(rows);
                t.extend(interval_group(rows));
                t
            } else {
                Vec::new()
            };
            if t.is_empty() {
                t.extend(ordered_group(rows));
            }
            paired.extend(t);
            paired
        })
        .collect::<Vec<_>>();
    let (title_tables, title_span_candidates) = title_span_tables(inventory);
    if tables.is_empty() {
        tables.extend(title_tables);
    }
    let (beam_tables, mut beam_plan_elevations) =
        structural_plan_elevation_tables(inventory, false);
    let (slab_tables, mut slab_plan_elevations) = structural_plan_elevation_tables(inventory, true);
    tables.extend(slab_tables);
    tables.extend(beam_tables);
    let (single_tables, single_plan_elevations) = structural_plan_role_note_datums(inventory, true);
    tables.extend(single_tables);
    for candidate in single_plan_elevations {
        match candidate["state"].as_str() {
            Some("nominal_structural_beam_plan_elevation_candidate") => {
                beam_plan_elevations.push(candidate)
            }
            Some("nominal_structural_slab_plan_elevation_candidate") => {
                slab_plan_elevations.push(candidate)
            }
            _ => {}
        }
    }
    let (shared_tables, shared_structural_plan_elevations) =
        structural_plan_role_note_datums(inventory, false);
    tables.extend(shared_tables);
    let mut consensus = BTreeMap::<(String, String), Vec<Value>>::new();
    for table in &tables {
        for row in table["rows"].as_array().into_iter().flatten() {
            let k = (
                table["table_role"].as_str().unwrap_or("").into(),
                row["level_key"].as_str().unwrap_or("").into(),
            );
            consensus.entry(k).or_default().push(row.clone())
        }
    }
    let consensus=consensus.into_iter().map(|((role,key),rows)|{
        let values=rows.iter().filter_map(|r|r["elevation_m"].as_f64()).map(f64::to_bits).collect::<BTreeSet<_>>();
        json!({"table_role":role,"level_key":key,"state":if values.len()==1{"consistent_source_table_elevation"}else{"conflicting_source_table_elevations"},
            "nominal_elevation_m":if values.len()==1{Some(f64::from_bits(*values.iter().next().unwrap()))}else{None},"independent_source_table_rows":rows.len(),"actual_source_rows":rows})
    }).collect::<Vec<_>>();
    let mut interval_groups = BTreeMap::<String, Vec<Value>>::new();
    for table in &tables {
        for r in table["interval_rows"].as_array().into_iter().flatten() {
            interval_groups
                .entry(r["interval_key"].as_str().unwrap().into())
                .or_default()
                .push(r.clone());
        }
    }
    let consensus_intervals=interval_groups.into_iter().map(|(key,rows)|{
        let values=rows.iter().filter_map(|r|Some((r["lower_elevation_m"].as_f64()?.to_bits(),r["upper_elevation_m"].as_f64()?.to_bits()))).collect::<BTreeSet<_>>();
        let consistent=values.len()==1;
        json!({"interval_key":key,"state":if consistent{"consistent_source_structural_interval"}else{"conflicting_source_structural_intervals"},
            "lower_level_key":rows[0]["lower_level_key"],"upper_level_key":rows[0]["upper_level_key"],
            "lower_elevation_m":if consistent{Some(f64::from_bits(values.iter().next().unwrap().0))}else{None},
            "upper_elevation_m":if consistent{Some(f64::from_bits(values.iter().next().unwrap().1))}else{None},
            "independent_source_table_rows":rows.len(),"actual_source_interval_rows":rows,"measurement_verified":false})
    }).collect::<Vec<_>>();
    json!({"schema":"tomoai.dxf-source-level-tables/1","source_id":inventory["source_id"],"source_sha256":inventory["source_sha256"],
        "native_sha256":inventory["native_sha256"],"actual_tables":tables,"explicit_column_title_span_candidates":title_span_candidates,"explicit_beam_plan_elevation_candidates":beam_plan_elevations,"explicit_slab_plan_elevation_candidates":slab_plan_elevations,"explicit_shared_structural_plan_elevation_candidates":shared_structural_plan_elevations,"consensus_level_rows":consensus,"consensus_interval_rows":consensus_intervals,"measurement_verified":false,
        "basis":"native located source table text, spatial row and column associations, repeated table consistency; not finished/structural equivalence"})
}
pub fn run_level_table_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json_bounded(raw, 1024 * 1024)
            .map_err(|_| bad("level table request JSON"))?,
    )
    .map_err(|_| bad("level table request fields"))?;
    if req.schema != "tomoai.dxf-source-level-table-request/1" || !req.out.is_absolute() {
        return Err(bad("source level table request"));
    }
    fs::create_dir(&req.out).map_err(|_| bad("fresh source level table output"))?;
    let inventory = load_inventory(&req.source, &req.native, &req.native_sha256)?;
    let mut result = source_level_tables(&inventory);
    result["inventory_sha256"] = json!(req.source.inventory_sha256);
    fs::write(
        req.out.join("level-tables.json"),
        serde_json::to_vec(&result).map_err(|_| bad("level table encoding"))?,
    )
    .map_err(|_| bad("level table output"))?;
    Ok(result)
}

#[cfg(test)]
mod multi_role_aligned_table_tests {
    use super::*;

    #[test]
    fn aligned_role_columns_keep_missing_datum_and_conflicting_height_separate() {
        let labels = [
            ["层号", "建筑标高(m)", "结构标高(m)", "结构层高(mm)"],
            ["1", "±0.000", "-0.120", "3100"],
            ["2", "3.100", "2.980", "3300"],
            ["roof", "6.400", "6.280", "—"],
            ["raft top", "—", "-0.600", "—"],
        ];
        let x = [0., 2.2, 5.5, 8.];
        // A ninety degree rotated generic table, unequal column widths,
        // distinct declared height units and a genuine blank cell.
        let mut rows = Vec::new();
        for (i, cells) in labels.iter().enumerate() {
            for (j, text) in cells.iter().enumerate() {
                rows.push(json!({"native_label_receipt_sha256":format!("generic-{i}-{j}"),"native_row":{"display_text":text,"source":{"handle":format!("row-{i}-{j}")},"occurrence_path":[],"effective_layer":"ANNOTATION","nominal_world_anchor_metres":[20.+i as f64*1.1,10.+x[j],0.]}}));
            }
        }
        let mut inventory = json!({"source_sha256":"generic","native_sha256":"generic","source_id":"structural","native_label_evidence":{"labels":rows}});
        let receipt = source_level_tables(&inventory);
        let actual = receipt["actual_tables"].as_array().unwrap();
        assert_eq!(actual.len(), 2);
        let arch = actual
            .iter()
            .find(|r| r["table_role"] == "architectural_elevation")
            .unwrap();
        let structure = actual
            .iter()
            .find(|r| r["table_role"] == "structural_elevation")
            .unwrap();
        assert_eq!(arch["rows"].as_array().unwrap().len(), 3);
        assert_eq!(arch["rows"][0]["elevation_m"], 0.);
        assert_eq!(structure["rows"].as_array().unwrap().len(), 4);
        assert_eq!(structure["rows"][0]["elevation_m"], -0.12);
        assert_eq!(structure["rows"][3]["datum_qualifier"], "raft_top");
        assert_eq!(
            structure["actual_aligned_source_cells"][3]["architectural"]["state"],
            "explicit_missing_cell"
        );
        assert_eq!(
            structure["actual_aligned_source_cells"][2]["height"]["nominal_value_m"],
            Value::Null
        );
        assert_eq!(structure["interval_rows"].as_array().unwrap().len(), 2);
        assert!(structure["interval_rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["interval_key"] != "raft_top" && r["lower_level_key"] != "foundation_top"));
        assert_eq!(arch["finished_floor_mapping_verified"], false);
        inventory["native_label_evidence"]["labels"][7]["native_row"]["display_text"] =
            json!("3101");
        let changed = source_level_tables(&inventory);
        assert_eq!(
            changed["consensus_interval_rows"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            changed["consensus_interval_rows"][0]["interval_key"],
            "floor_2"
        );
        let structure = changed["actual_tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["table_role"] == "structural_elevation")
            .unwrap();
        assert_eq!(
            structure["adjacent_height_evidence"][0]["height_column_evidence"]["state"],
            "conflicting_structural_height_and_adjacent_datums"
        );
    }

    #[test]
    #[ignore = "actual previously admitted generic source inventory; no provider or native source parse"]
    fn actual_retained_aligned_role_columns() {
        let path = PathBuf::from(std::env::var_os("TOMOAI_MULTI_ROLE_INVENTORY").unwrap());
        let expected = std::env::var("TOMOAI_MULTI_ROLE_INVENTORY_SHA").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_MULTI_ROLE_OUT").unwrap());
        assert_eq!(
            crate::reference_runner::digest_file(&path, 1024 * 1024 * 1024).unwrap(),
            expected
        );
        let inv: Value =
            serde_json::from_reader(std::io::BufReader::new(fs::File::open(&path).unwrap()))
                .unwrap();
        let receipt = source_level_tables(&inv);
        let actual = receipt["actual_tables"].as_array().unwrap();
        let paired = actual
            .iter()
            .filter(|r| {
                r["table_layout"] == "aligned_explicit_architectural_structural_and_height_columns"
            })
            .collect::<Vec<_>>();
        assert!(paired
            .iter()
            .any(|r| r["table_role"] == "architectural_elevation"));
        assert!(paired
            .iter()
            .any(|r| r["table_role"] == "structural_elevation"
                && r["interval_rows"].as_array().is_some_and(|a| !a.is_empty())));
        fs::create_dir(&out).unwrap();
        fs::write(
            out.join("level-tables.json"),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        assert_eq!(
            crate::reference_runner::digest_file(&path, 1024 * 1024 * 1024).unwrap(),
            expected
        );
    }
}

#[cfg(test)]
mod shared_datum_tests {
    use super::*;
    #[test]
    fn explicit_single_elevation_requires_exact_local_role_note_not_neighbour() {
        let locator = |id: &str, text: &str, x: f64| json!({"native_label_receipt_sha256":id,"native_row":{"source":{"handle":id},"occurrence_path":[],"display_text":text,"nominal_world_anchor_metres":[x,2.,0.]}});
        let title = locator("T", "Elevation 6.3 beam structural plan", 1.);
        let other = locator("O", "Elevation 4.5 beam structural plan", 21.);
        let scope = |id: &str, label: &Value, x: f64| json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":[x,0.,x+4.,4.],"title_candidates":[{"raw_text":label["native_row"]["display_text"],"native_label_receipt_sha256":label["native_label_receipt_sha256"],"source":label["native_row"]["source"],"occurrence_path":[]}]});
        let exact = locator("N", "beam top elevation: 6.3 m", 3.);
        let wrong_role = locator("S", "structural floor elevation: 4.5 m", 22.);
        let inventory = json!({"source_sha256":"source","sheet_grid_scopes":{"sheet_grid_candidates":[scope("a",&title,0.),scope("b",&other,20.)]},"native_label_evidence":{"labels":[title,other,exact,wrong_role]}});
        let mut inventory = inventory;
        let titles = inventory["sheet_grid_scopes"]["sheet_grid_candidates"][0]["title_candidates"]
            .as_array_mut()
            .unwrap();
        let duplicate = titles[0].clone();
        titles.insert(0, json!({"raw_text":"Paper note"}));
        titles.push(duplicate);
        let (tables, candidates) = structural_plan_role_note_datums(&inventory, true);
        assert_eq!(tables.len(), 1);
        assert!(candidates.iter().any(|c| c["source_scope_id"] == "a"
            && c["state"] == "nominal_structural_beam_plan_elevation_candidate"
            && c["elevation_m"] == 6.3));
        assert!(candidates.iter().any(|c| c["source_scope_id"] == "b"
            && c["state"] == "single_structural_plan_elevation_unit_or_local_note_unresolved"));
        assert!(structural_plan_role_note_datums(&inventory, false)
            .0
            .is_empty());
    }
    #[test]
    #[ignore = "actual retained native structural inventory; read-only source datum extraction"]
    fn actual_retained_single_plan_role_datums() {
        let path = std::path::PathBuf::from(
            std::env::var_os("TOMOAI_ACTUAL_SINGLE_PLAN_DATUM_INVENTORY").unwrap(),
        );
        let pin = crate::reference_runner::digest_file(&path, u64::MAX).unwrap();
        let inventory: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let result = source_level_tables(&inventory);
        let candidates = result["explicit_beam_plan_elevation_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .chain(
                result["explicit_slab_plan_elevation_candidates"]
                    .as_array()
                    .unwrap(),
            )
            .filter(|c| {
                c["nominal_source_basis"] == "actual_single_plan_title_and_independent_role_note"
            })
            .collect::<Vec<_>>();
        assert!(!candidates.is_empty());
        for c in candidates {
            assert_eq!(c["measurement_verified"], false);
            assert!(c["actual_local_elevation_unit_notes"]
                .as_array()
                .is_some_and(|n| !n.is_empty()));
            assert!(result["consensus_level_rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["level_key"] == c["level_key"]
                    && r["nominal_elevation_m"] == c["elevation_m"]));
        }
        assert_eq!(
            crate::reference_runner::digest_file(&path, u64::MAX).unwrap(),
            pin
        );
    }
    #[test]
    fn ordered_structural_floor_title_and_distinct_stair_roof() {
        let make = |text: &str, x: f64, y: f64| Label {
            text: text.into(),
            point: [x, y],
            source: json!({"raw_text":text,"anchor":[x,y]}),
        };
        let mut rows = vec![
            make("结构楼面标高", 1.4, -0.6),
            make("层号", 0., 0.),
            make("标高(m)", 1.4, 0.),
            make("层高(m)", 3., 0.),
            make("Concrete grade", 4.4, 0.),
        ];
        for (i, (name, z, span)) in [
            ("1", "-0.20", Some("3.4")),
            ("2", "3.20", Some("3.6")),
            ("大屋面", "6.80", Some("2.5")),
            ("楼梯屋面", "9.30", None),
        ]
        .into_iter()
        .enumerate()
        {
            let y = 0.6 * (i + 1) as f64;
            rows.push(make(name, 0.15, y));
            rows.push(make(z, 1.86, y));
            if let Some(h) = span {
                rows.push(make(h, 3.35, y));
            }
            rows.push(make("C30", 4.7, y));
        }
        let tables = ordered_group(&rows);
        assert_eq!(tables.len(), 1);
        let intervals = tables[0]["interval_rows"].as_array().unwrap();
        assert_eq!(intervals.len(), 3);
        assert_eq!(intervals[2]["interval_key"], "roof");
        assert_eq!(intervals[2]["upper_elevation_m"], 9.30);
        assert_eq!(
            intervals[2]["height_column_evidence"]["state"],
            "agrees_with_adjacent_datums"
        );
    }
    #[test]
    #[ignore = "actual retained structural inventory only; no native reparse"]
    fn actual_retained_structural_floor_elevation_tables() {
        let p =
            PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_STRUCTURAL_TABLE_INVENTORY").unwrap());
        let pin = std::env::var("TOMOAI_ACTUAL_STRUCTURAL_TABLE_INVENTORY_SHA").unwrap();
        assert_eq!(
            crate::reference_runner::digest_file(&p, u64::MAX).unwrap(),
            pin
        );
        let inventory: Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        let actual = source_level_tables(&inventory);
        let tables = actual["actual_tables"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["table_layout"] == "ordered_columns_with_independent_text_anchors")
            .collect::<Vec<_>>();
        let minimum = std::env::var("TOMOAI_ACTUAL_STRUCTURAL_TABLE_MIN")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(tables.len() >= minimum);
        let intervals = actual["consensus_interval_rows"].as_array().unwrap();
        assert!(intervals.len() >= 2);
        for row in intervals {
            assert_eq!(row["state"], "consistent_source_structural_interval");
        }
        assert_eq!(
            crate::reference_runner::digest_file(&p, u64::MAX).unwrap(),
            pin
        );
        eprintln!(
            "actual aligned structural table count {}, consensus intervals {}",
            tables.len(),
            intervals.len()
        );
    }
    #[test]
    fn explicit_shared_elevations_require_matching_local_role_and_unit() {
        let locator = |id: &str, text: &str, x: f64| json!({"native_label_receipt_sha256":id,"native_row":{"source":{"handle":id},"occurrence_path":[],"display_text":text,"nominal_world_anchor_metres":[x,2.,0.]}});
        let title = locator("T", "Elevations -0.2, 3.4, 7.1 beam structural plan", 1.);
        let scope = json!({"sheet_grid_candidate_id":"a","grid_bounds_xy_m":[0.,0.,4.,4.],"title_candidates":[{"raw_text":title["native_row"]["display_text"],"native_label_receipt_sha256":"T","source":title["native_row"]["source"],"occurrence_path":[]}]});
        let note = locator("N", "beam top elevations: -0.2, 3.4, 7.1 m", 3.);
        let wrong_role = locator("W", "structural floor elevations: -0.2, 3.4, 7.1 m", 2.);
        let distant = locator("D", "beam top elevations: -0.2, 3.4, 7.1 mm", 50.);
        let mut inventory = json!({"source_sha256":"source","sheet_grid_scopes":{"sheet_grid_candidates":[scope]},"native_label_evidence":{"labels":[title,note,wrong_role,distant]}});
        let (tables, candidates) = structural_plan_role_note_datums(&inventory, false);
        assert_eq!(tables.len(), 3);
        assert_eq!(
            candidates
                .iter()
                .map(|r| r["elevation_m"].as_f64().unwrap())
                .collect::<Vec<_>>(),
            vec![-0.2, 3.4, 7.1]
        );
        assert!(tables
            .iter()
            .all(|r| r["interval_rows"].as_array().unwrap().is_empty()));
        assert!(candidates
            .iter()
            .all(|r| r["actual_local_elevation_unit_notes"]
                .as_array()
                .unwrap()
                .len()
                == 1
                && r["actual_local_elevation_unit_notes"][0]["actual_note"]
                    ["native_label_receipt_sha256"]
                    == "N"
                && r["physical_registration_verified"] == false));
        inventory["native_label_evidence"]["labels"]
            .as_array_mut()
            .unwrap()
            .remove(1);
        let (tables, candidates) = structural_plan_role_note_datums(&inventory, false);
        assert!(tables.is_empty());
        assert_eq!(
            candidates[0]["state"],
            "shared_structural_plan_elevation_unit_or_local_note_unresolved"
        );
    }
}
