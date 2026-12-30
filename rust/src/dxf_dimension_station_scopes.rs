//! Native DIMENSION extension points are actual source station witnesses.
//! A dimension strip is not a drawn axis, and a local station frame is not
//! a measured owner origin. Keep source locators and finite plan evidence.
use super::{bbox_distance, main_plan_title, point, project, transpose, SheetAnchorHints};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct Dim {
    chart: [[f64; 3]; 2],
    actual: [[f64; 3]; 2],
    witness: Value,
    axis: usize,
}
#[derive(Clone)]
struct Chain {
    bounds: [f64; 4],
    stations: Vec<(f64, Vec<Value>)>,
}
fn root(parents: &mut [usize], mut i: usize) -> usize {
    while parents[i] != i {
        parents[i] = parents[parents[i]];
        i = parents[i];
    }
    i
}
fn union(parents: &mut [usize], a: usize, b: usize) {
    let a = root(parents, a);
    let b = root(parents, b);
    if a != b {
        parents[b] = a;
    }
}
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}
fn merged_stations(mut points: Vec<(f64, Value)>, tol: f64) -> Vec<(f64, Vec<Value>)> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut stations: Vec<(f64, Vec<Value>)> = Vec::new();
    for (v, r) in points {
        if let Some(last) = stations.last_mut() {
            if (last.0 - v).abs() <= tol {
                if !last.1.contains(&r) {
                    last.1.push(r);
                }
                continue;
            }
        }
        stations.push((v, vec![r]));
    }
    stations
}
fn chains(dims: &[Dim], axis: usize, tol: f64) -> Vec<Chain> {
    let ids = dims
        .iter()
        .enumerate()
        .filter(|(_, d)| d.axis == axis)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let mut p = (0..ids.len()).collect::<Vec<_>>();
    let mut cells = BTreeMap::<[i64; 3], Vec<(usize, [f64; 3])>>::new();
    for (i, id) in ids.iter().enumerate() {
        for pt in dims[*id].chart {
            let k = pt.map(|x| (x / tol).floor() as i64);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(v) = cells.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                            for (j, q) in v {
                                if distance(pt, *q) <= tol {
                                    union(&mut p, i, *j);
                                }
                            }
                        }
                    }
                }
            }
            cells.entry(k).or_default().push((i, pt));
        }
    }
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for (i, id) in ids.into_iter().enumerate() {
        groups.entry(root(&mut p, i)).or_default().push(id);
    }
    groups.into_values().filter_map(|ids|{
        let mut b=[f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY];
        let mut points=Vec::new();
        for id in ids {
            let d=&dims[id];
            for (i,pt) in d.chart.iter().enumerate(){
                for k in 0..2{b[k]=b[k].min(pt[k]);b[k+2]=b[k+2].max(pt[k]);}
                points.push((pt[axis],json!({"dimension":d.witness,"extension_endpoint":i,"actual_endpoint_m":d.actual[i]})));
            }
        }
        let stations=merged_stations(points,1e-7);
        (stations.len()>=2).then_some(Chain{bounds:b,stations})
    }).collect()
}
fn span(rows: &[(f64, Vec<Value>)], value: f64, tol: f64) -> bool {
    rows.iter().enumerate().any(|(i, a)| {
        rows[i + 1..]
            .iter()
            .any(|b| ((b.0 - a.0) - value).abs() <= tol)
    })
}
fn box_gap(a: [f64; 4], b: [f64; 4]) -> f64 {
    (a[0] - b[2])
        .max(0.)
        .max(b[0] - a[2])
        .hypot((a[1] - b[3]).max(0.).max(b[1] - a[3]))
}
fn enclosing(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}
fn equivalent_stations(a: &[Value], b: &[Value], tol: f64) -> bool {
    let subset = |x: &[Value], y: &[Value]| {
        x.iter().all(|r| {
            r["chart_offset_m"].as_f64().is_some_and(|v| {
                y.iter().any(|s| {
                    s["chart_offset_m"]
                        .as_f64()
                        .is_some_and(|q| (q - v).abs() <= tol)
                })
            })
        })
    };
    subset(a, b) || subset(b, a)
}
pub(super) fn dimension_scopes(
    report: &Value,
    records: &[Value],
    labels: &Value,
    hints: Option<&SheetAnchorHints>,
) -> Vec<Value> {
    let Some(h) = hints else {
        return vec![];
    };
    let (Some(xspan), Some(yspan)) = (h.x_axis_span_m, h.y_axis_span_m) else {
        return vec![];
    };
    let Some(scale) = report["metres_per_source_unit"]
        .as_f64()
        .filter(|x| x.is_finite() && *x > 0.)
    else {
        return vec![];
    };
    let tol = report["tolerance_m"]
        .as_f64()
        .filter(|x| x.is_finite() && *x > 0.)
        .unwrap_or(0.001);
    let nominal_tol = h.nominal_position_tolerance_m.unwrap_or(0.001);
    let key = |r: &Value| json!([r["source"], r["occurrence_path"], r["kind"]]).to_string();
    let locators = labels["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| (key(&l["native_row"]), l))
        .collect::<BTreeMap<_, _>>();
    let mut rows = Vec::new();
    let mut dirs = Vec::<[f64; 2]>::new();
    for d in report["dimensions"].as_array().into_iter().flatten() {
        let native = &d["source"];
        let Some(actual) = locators.get(&key(native)) else {
            continue;
        };
        if actual["native_row"]["dimension_evidence"] != native["dimension_evidence"]
            || native["kind"] != "DIMENSION"
        {
            continue;
        }
        let (Ok(pts), Ok(v)) = (
            serde_json::from_value::<[[f64; 3]; 2]>(d["extension_points_m"].clone()),
            serde_json::from_value::<[f64; 3]>(d["baseline_direction"].clone()),
        ) else {
            continue;
        };
        let e = &native["dimension_evidence"];
        let (Ok(a), Ok(b), Ok(dir)) = (
            serde_json::from_value::<[f64; 3]>(e["world_extension_point_13"].clone()),
            serde_json::from_value::<[f64; 3]>(e["world_extension_point_14"].clone()),
            serde_json::from_value::<[f64; 3]>(e["world_dimension_line_direction"].clone()),
        ) else {
            continue;
        };
        if distance(a.map(|n| n * scale), pts[0]) > 1e-6
            || distance(b.map(|n| n * scale), pts[1]) > 1e-6
            || distance(dir, v) > 1e-8
        {
            continue;
        }
        let n = v[0].hypot(v[1]);
        if n <= 0. || v[2].abs() > 1e-8 {
            continue;
        }
        let u = [v[0] / n, v[1] / n];
        let length = ((pts[1][0] - pts[0][0]) * u[0] + (pts[1][1] - pts[0][1]) * u[1]).abs();
        if length <= tol
            || d["nominal_m"]
                .as_f64()
                .is_some_and(|x| (length - x).abs() > tol)
        {
            continue;
        }
        if !dirs
            .iter()
            .any(|x| (x[0] * u[0] + x[1] * u[1]).abs() > 1. - 1e-8)
        {
            dirs.push(u);
        }
        rows.push((pts,u,json!({"source":native["source"],"occurrence_path":native["occurrence_path"],"kind":native["kind"],"native_label_receipt_sha256":actual["native_label_receipt_sha256"],"extension_points_m":pts,"baseline_direction":v,"nominal_m":d["nominal_m"]})));
    }
    let titles=labels["labels"].as_array().into_iter().flatten().filter_map(|l|{
        let r=&l["native_row"];let text=r["display_text"].as_str()?;
        if !main_plan_title(text){return None;}
        let p=point(&r["nominal_world_anchor_metres"])?;
        Some((p,json!({"raw_text":text,"anchor_xy_m":p,"source":r["source"],"occurrence_path":r["occurrence_path"],"native_label_receipt_sha256":l["native_label_receipt_sha256"]})))
    }).collect::<Vec<_>>();
    let mut result = Vec::<Value>::new();
    for (i, u) in dirs.iter().enumerate() {
        if !dirs[i + 1..]
            .iter()
            .any(|v| (u[0] * v[0] + u[1] * v[1]).abs() < 1e-8)
        {
            continue;
        }
        let mut x = *u;
        if x[0] < 0. {
            x = [-x[0], -x[1]];
        }
        if x[1] < -1e-8 {
            x = [-x[1], x[0]];
        }
        if x[0].abs() < 1e-8 {
            x = [1., 0.];
        }
        let frame = [x, [-x[1], x[0]]];
        let dims = rows
            .iter()
            .filter_map(|(pts, u, w)| {
                let q = project(frame, *u);
                let axis = if q[0].abs() > 1. - 1e-8 {
                    0
                } else if q[1].abs() > 1. - 1e-8 {
                    1
                } else {
                    return None;
                };
                let chart = pts.map(|p| {
                    let a = project(frame, [p[0], p[1]]);
                    [a[0], a[1], p[2]]
                });
                Some(Dim {
                    chart,
                    actual: *pts,
                    witness: w.clone(),
                    axis,
                })
            })
            .collect::<Vec<_>>();
        let a = chains(&dims, 0, tol);
        let b = chains(&dims, 1, tol);
        // Explicit owner spans narrow the candidate relation rather than a
        // fixed per-sheet record count. Keep both proper chart orders.
        let a = a
            .iter()
            .filter(|c| {
                span(&c.stations, xspan, nominal_tol) || span(&c.stations, yspan, nominal_tol)
            })
            .collect::<Vec<_>>();
        let b = b
            .iter()
            .filter(|c| {
                span(&c.stations, xspan, nominal_tol) || span(&c.stations, yspan, nominal_tol)
            })
            .collect::<Vec<_>>();
        for (anchor, title) in &titles {
            let p = project(frame, *anchor);
            let mut best = f64::INFINITY;
            let mut pairs = Vec::new();
            // Finite-box distance is a lower bound on title+pair distance.
            // This prunes only provably worse pairs, never a static top-N cap.
            for x in &a {
                for y in &b {
                    let direct = span(&x.stations, xspan, nominal_tol)
                        && span(&y.stations, yspan, nominal_tol);
                    let swapped = span(&x.stations, yspan, nominal_tol)
                        && span(&y.stations, xspan, nominal_tol);
                    if !direct && !swapped {
                        continue;
                    }
                    let gap = box_gap(x.bounds, y.bounds);
                    if gap > best + tol {
                        continue;
                    }
                    let score = gap + bbox_distance(p, enclosing(x.bounds, y.bounds));
                    if score < best - tol {
                        best = score;
                        pairs.clear();
                    }
                    if (score - best).abs() <= tol {
                        pairs.push((*x, *y, score));
                    }
                }
            }
            for (x, y, score) in pairs {
                let chart = [
                    x.stations.first().unwrap().0,
                    y.stations.first().unwrap().0,
                    x.stations.last().unwrap().0,
                    y.stations.last().unwrap().0,
                ];
                if chart[2] <= chart[0] || chart[3] <= chart[1] {
                    continue;
                }
                let corners = [
                    [chart[0], chart[1]],
                    [chart[0], chart[3]],
                    [chart[2], chart[1]],
                    [chart[2], chart[3]],
                ]
                .map(|q| project(transpose(frame), q));
                let source = [
                    corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
                    corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
                    corners
                        .iter()
                        .map(|p| p[0])
                        .fold(f64::NEG_INFINITY, f64::max),
                    corners
                        .iter()
                        .map(|p| p[1])
                        .fold(f64::NEG_INFINITY, f64::max),
                ];
                let stations=[&x.stations,&y.stations].map(|s|s.iter().map(|(v,r)|json!({"chart_offset_m":v,"actual_dimension_endpoint_witnesses":r})).collect::<Vec<_>>());
                let mut title = title.clone();
                title["distance_to_grid_bounds_m"] = json!(bbox_distance(p, chart));
                title["dimension_pair_spatial_rank_m"] = json!(score);
                let equivalent = result.iter_mut().find(|r| {
                    r["source_axis_frame"]["source_to_chart_linear"] == json!(frame)
                        && serde_json::from_value::<[f64; 4]>(
                            r["source_axis_frame"]["chart_bounds_xy_m"].clone(),
                        )
                        .ok()
                        .is_some_and(|b| b.iter().zip(chart).all(|(a, b)| (a - b).abs() <= tol))
                        && (0..2).all(|k| {
                            r["dimension_station_evidence"]["chart_stations"][k]
                                .as_array()
                                .is_some_and(|a| equivalent_stations(a, &stations[k], tol))
                        })
                });
                if let Some(existing) = equivalent {
                    let ts = existing["title_candidates"].as_array_mut().unwrap();
                    if !ts.iter().any(|t| {
                        t["source"] == title["source"]
                            && t["occurrence_path"] == title["occurrence_path"]
                    }) {
                        ts.push(title);
                    }
                    for axis in 0..2 {
                        let orig = existing["dimension_station_evidence"]["chart_stations"][axis]
                            .as_array_mut()
                            .unwrap();
                        for s in &stations[axis] {
                            let v = s["chart_offset_m"].as_f64().unwrap();
                            if let Some(o) = orig.iter_mut().find(|o| {
                                o["chart_offset_m"]
                                    .as_f64()
                                    .is_some_and(|x| (x - v).abs() <= tol)
                            }) {
                                let dest = o["actual_dimension_endpoint_witnesses"]
                                    .as_array_mut()
                                    .unwrap();
                                for w in
                                    s["actual_dimension_endpoint_witnesses"].as_array().unwrap()
                                {
                                    if !dest.contains(w) {
                                        dest.push(w.clone());
                                    }
                                }
                            } else {
                                orig.push(s.clone());
                            }
                        }
                        orig.sort_by(|a, b| {
                            a["chart_offset_m"]
                                .as_f64()
                                .unwrap()
                                .total_cmp(&b["chart_offset_m"].as_f64().unwrap())
                        });
                    }
                    continue;
                }
                let id = crate::agent_loop::hash(
                    &serde_json::to_vec(&json!([frame, chart, stations]))
                        .expect("actual dimension frame"),
                );
                result.push(json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":source,"actual_axis_references":[],"native_axis_segment_count":0,"title_candidates":[title],"located_axis_labels":[],"nominal_mapping":null,"source_grid_basis":"actual_dimension_extension_station_frame","source_axis_frame":{"source_to_chart_linear":frame,"chart_bounds_xy_m":chart,"source_bounds_are_bounding_box":true,"unit_scale":1,"physical_registration_verified":false},"dimension_station_evidence":{"chart_stations":stations,"metres_per_source_unit":scale,"source_tolerance_m":tol,"station_intersection_inferred":true,"measurement_verified":false,"geometry_support":{},"same_source_region_title_equivalence":true},"relative_axis_chain_evidence":{"axis_intersections_inferred":true,"drawn_intersection_verified":false,"measurement_verified":false},"sheet_identity_verified":false}));
            }
        }
    }
    // Index retained semantic stroke midpoints once. Query only the actual
    // candidate source AABB and its rotated chart, not all records per title.
    let mut support = Vec::<([f64; 2], Vec<String>, (u64, u64))>::new();
    for record in records {
        let classes = record["semantic_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|x| {
                matches!(
                    *x,
                    "wall" | "column" | "door" | "window" | "stair" | "railing"
                )
            })
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if classes.is_empty() {
            continue;
        }
        let Some(ord) = record["source_record_reference"]["record"].as_u64() else {
            continue;
        };
        for s in record["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let c = &s["curve"];
            if c["kind"] != "line" {
                continue;
            }
            let (Some(a), Some(z), Some(seg)) = (
                super::super::xyz(&c["start"]),
                super::super::xyz(&c["end"]),
                s["segment"].as_u64(),
            ) else {
                continue;
            };
            support.push((
                [(a[0] + z[0]) * 0.5, (a[1] + z[1]) * 0.5],
                classes.clone(),
                (ord, seg),
            ));
        }
    }
    support.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    for candidate in &mut result {
        let frame = serde_json::from_value::<[[f64; 2]; 2]>(
            candidate["source_axis_frame"]["source_to_chart_linear"].clone(),
        )
        .unwrap();
        let b = serde_json::from_value::<[f64; 4]>(
            candidate["source_axis_frame"]["chart_bounds_xy_m"].clone(),
        )
        .unwrap();
        let source =
            serde_json::from_value::<[f64; 4]>(candidate["grid_bounds_xy_m"].clone()).unwrap();
        let lo = support.partition_point(|p| p.0[0] < source[0] - tol);
        let hi = support.partition_point(|p| p.0[0] <= source[2] + tol);
        let mut roles = BTreeMap::<String, BTreeSet<(u64, u64)>>::new();
        for (mid, classes, id) in &support[lo..hi] {
            if mid[1] < source[1] - tol
                || mid[1] > source[3] + tol
                || bbox_distance(project(frame, *mid), b) > tol
            {
                continue;
            }
            for role in classes {
                roles.entry(role.clone()).or_default().insert(*id);
            }
        }
        candidate["dimension_station_evidence"]["geometry_support"] = json!(roles
            .into_iter()
            .map(|(k, v)| (k, v.len()))
            .collect::<BTreeMap<_, _>>());
    }
    result
}
