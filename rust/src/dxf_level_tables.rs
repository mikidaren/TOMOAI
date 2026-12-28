//! Read native located source text as a local table, retaining row/column
//! association and repeated-table conflicts. Finished elevations stay separate.
use crate::{
    dxf_sheet_registration::{load_inventory, InventoryPin},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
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
        if r["occurrence_path"]
            .as_array()
            .is_some_and(|a| a.is_empty())
            && !layer.contains("层高")
            && !layer.contains("标高")
            && !layer.to_lowercase().contains("level")
            && !layer.to_lowercase().contains("elev")
        {
            continue;
        }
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
    let tables = grouped
        .values()
        .flat_map(|rows| parse_group(rows))
        .collect::<Vec<_>>();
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
    json!({"schema":"tomoai.dxf-source-level-tables/1","source_id":inventory["source_id"],"source_sha256":inventory["source_sha256"],
        "native_sha256":inventory["native_sha256"],"actual_tables":tables,"consensus_level_rows":consensus,"measurement_verified":false,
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
