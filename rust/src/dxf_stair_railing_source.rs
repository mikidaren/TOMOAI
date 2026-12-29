//! Read-only stair/railing hypotheses from pinned native DXF source lines.
//! Plan marks are not risers, guard heights, or a certified stair.
use crate::{
    dxf_sheet_registration::{load_inventory, InventoryPin},
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
type Point = [i64; 3];
#[derive(Clone)]
struct Line {
    a: Point,
    b: Point,
    source: Value,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn point(v: &Value, tol: f64) -> Option<Point> {
    let p = [v["x"].as_f64()?, v["y"].as_f64()?, v["z"].as_f64()?];
    let mut m = [0; 3];
    for i in 0..3 {
        let n = p[i] * 1000.;
        if !n.is_finite() || n.abs() > i64::MAX as f64 / 4. || (n - n.round()).abs() > tol {
            return None;
        }
        m[i] = n.round() as i64;
    }
    Some(m)
}
fn refs(lines: &[Line], ids: &[usize]) -> Vec<Value> {
    ids.iter().map(|i| lines[*i].source.clone()).collect()
}
fn id(v: &Value) -> String {
    crate::agent_loop::hash(&serde_json::to_vec(v).expect("serializable source evidence"))
}
fn inside(p: Point, b: [f64; 4]) -> bool {
    let x = p[0] as f64 / 1000.;
    let y = p[1] as f64 / 1000.;
    x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3]
}
fn cardinal(l: &Line) -> Option<usize> {
    if l.a[2] != l.b[2] {
        None
    } else if l.a[0] == l.b[0] && l.a[1] != l.b[1] {
        Some(1)
    } else if l.a[1] == l.b[1] && l.a[0] != l.b[0] {
        Some(0)
    } else {
        None
    }
}
fn scan(inventory: &Value, role: &str, b: [f64; 4], tol: f64) -> Vec<Line> {
    scan_role_lines(inventory, role, b, tol, true)
}
fn scan_role_lines(
    inventory: &Value,
    role: &str,
    b: [f64; 4],
    tol: f64,
    cardinal_only: bool,
) -> Vec<Line> {
    let mut lines = Vec::new();
    for row in inventory["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
    {
        // Ambiguous stair/railing/slab annotations are not accepted as a path.
        if row["semantic_candidates"] != json!([role]) {
            continue;
        }
        for seg in row["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if seg["curve"]["kind"] != "line" {
                continue;
            }
            let Some(a) = point(&seg["curve"]["start"], tol) else {
                continue;
            };
            let Some(b0) = point(&seg["curve"]["end"], tol) else {
                continue;
            };
            if a == b0 || !inside(a, b) || !inside(b0, b) {
                continue;
            }
            let line = Line {
                a,
                b: b0,
                source: json!({"source_record_reference":row["source_record_reference"],"segment":seg["segment"],"native_curve_receipt_sha256":seg["native_curve_receipt_sha256"],"actual_line":seg["curve"]}),
            };
            if !cardinal_only || cardinal(&line).is_some() {
                lines.push(line);
            }
        }
    }
    lines
}
#[derive(Clone)]
struct Flight {
    axis: usize,
    lo: i64,
    hi: i64,
    z: i64,
    positions: Vec<i64>,
    pitch: i64,
    ids: Vec<usize>,
}
fn flights(lines: &[Line]) -> Vec<Flight> {
    let mut groups: BTreeMap<(usize, i64, i64, i64), BTreeMap<i64, Vec<usize>>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        let a = cardinal(l).unwrap();
        let run = 1 - a;
        let lo = l.a[a].min(l.b[a]);
        let hi = l.a[a].max(l.b[a]);
        groups
            .entry((run, lo, hi, l.a[2]))
            .or_default()
            .entry(l.a[run])
            .or_default()
            .push(i);
    }
    let mut found = Vec::new();
    for ((axis, lo, hi, z), rows) in groups {
        let marks = rows.keys().copied().collect::<Vec<_>>();
        let mut i = 0;
        while i + 2 < marks.len() {
            let pitch = marks[i + 1] - marks[i];
            if pitch <= 0 || marks[i + 2] - marks[i + 1] != pitch {
                i += 1;
                continue;
            }
            let mut j = i + 2;
            while j + 1 < marks.len() && marks[j + 1] - marks[j] == pitch {
                j += 1;
            }
            let positions = marks[i..=j].to_vec();
            let ids = positions
                .iter()
                .flat_map(|p| rows[p].iter().copied())
                .collect();
            found.push(Flight {
                axis,
                lo,
                hi,
                z,
                positions,
                pitch,
                ids,
            });
            // Shared boundary marks can participate in adjacent runs; do not
            // silently turn a different next pitch into part of this flight.
            i = j;
        }
    }
    found
}
fn flight_json(f: &Flight, lines: &[Line]) -> Value {
    let references = refs(lines, &f.ids);
    json!({"candidate_id":id(&json!(["flight",references])),"run_axis":f.axis,
      "nominal_source_z_mm":f.z,"cross_span_mm":[f.lo,f.hi],"nominal_clear_width_candidate_mm":f.hi-f.lo,
      "parallel_mark_positions_mm":f.positions,"observed_spacing_intervals":f.positions.len()-1,
      "nominal_spacing_mm":f.pitch,"nominal_run_mm":f.positions.last().unwrap()-f.positions[0],
      "source_lines":references,"riser_count_verified":false,"ascending_direction_verified":false,
      "source_role":"repeated_parallel_stair_layer_marks"})
}
fn landings(f: &[Flight], lines: &[Line]) -> Vec<Value> {
    let mut out = Vec::new();
    for (i, a) in f.iter().enumerate() {
        for (j, b) in f.iter().enumerate() {
            if i == j || a.axis != b.axis || a.z != b.z || a.lo != b.lo || a.hi != b.hi {
                continue;
            }
            let start = *a.positions.last().unwrap();
            let end = b.positions[0];
            if end <= start || end - start <= a.pitch.max(b.pitch) {
                continue;
            }
            let side = |cross: i64| {
                lines
                    .iter()
                    .enumerate()
                    .filter_map(|(k, l)| {
                        let c = 1 - a.axis;
                        (cardinal(l) == Some(a.axis)
                            && l.a[c] == cross
                            && l.a[2] == a.z
                            && l.a[a.axis].min(l.b[a.axis]) <= start
                            && l.a[a.axis].max(l.b[a.axis]) >= end)
                            .then_some(k)
                    })
                    .collect::<Vec<_>>()
            };
            let lo = side(a.lo);
            let hi = side(a.hi);
            if lo.is_empty() || hi.is_empty() {
                continue;
            }
            let mut all = lo;
            all.extend(hi);
            let first = flight_json(a, lines);
            let second = flight_json(b, lines);
            out.push(json!({"candidate_id":id(&json!(["straight-two-flight",first["candidate_id"],second["candidate_id"],refs(lines,&all)])),
          "family_id":"continuous_stair_plate/1","source_relationship":"same_axis_separated_repeated_runs_with_two_actual_landing_side_edges",
          "first_flight_id":first["candidate_id"],"second_flight_id":second["candidate_id"],
          "nominal_lower_axis_position_mm":a.positions[0],"nominal_upper_axis_position_mm":b.positions.last(),
          "nominal_cross_span_mm":[a.lo,a.hi],"run_axis":a.axis,
          "planning_parameters":{"observed_spacing_intervals":[a.positions.len()-1,b.positions.len()-1],
             "tread_depths_mm":[a.pitch,b.pitch],"clear_width_mm":a.hi-a.lo,"platform_length_mm":end-start},
          "landing_axis_bounds_mm":[start,end],"landing_side_source_lines":refs(lines,&all),
          "unresolved_parameters":["riser_counts","total_rise_mm","intermediate_rise_mm","ascending_direction","slab_vertical_thickness_mm","finish_thickness_mm","materials","registered_floor_placement"],
          "native_recipe_ready":false,"measurement_verified":false}));
        }
    }
    out
}
fn return_platform_evidence(a: &Flight, b: &Flight, lines: &[Line]) -> Vec<Value> {
    let mut out = Vec::new();
    let axis = a.axis;
    let cross = 1 - axis;
    let endpoints = [
        (a.positions[0], b.positions[0], -1),
        (
            *a.positions.last().unwrap(),
            *b.positions.last().unwrap(),
            1,
        ),
    ];
    for (station, other, sign) in endpoints {
        if station != other {
            continue;
        }
        let side = |c: i64| {
            let mut ends: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
            for (i, l) in lines.iter().enumerate() {
                if cardinal(l) != Some(axis) || l.a[cross] != c || l.a[2] != a.z {
                    continue;
                }
                let low = l.a[axis].min(l.b[axis]);
                let high = l.a[axis].max(l.b[axis]);
                if low <= station && station <= high {
                    let end = if sign > 0 { high } else { low };
                    if sign * (end - station) > 0 {
                        ends.entry(end).or_default().push(i);
                    }
                }
            }
            ends
        };
        let first = side(a.lo);
        let second = side(b.hi);
        for (end, left) in first {
            let Some(right) = second.get(&end) else {
                continue;
            };
            let mut intervals = Vec::new();
            for (i, l) in lines.iter().enumerate() {
                if cardinal(l) == Some(cross) && l.a[axis] == end && l.a[2] == a.z {
                    let lo = l.a[cross].min(l.b[cross]).max(a.lo);
                    let hi = l.a[cross].max(l.b[cross]).min(b.hi);
                    if lo < hi {
                        intervals.push((lo, hi, i));
                    }
                }
            }
            intervals.sort_unstable();
            let mut coverage = a.lo;
            let mut gaps = 0i64;
            let mut members = Vec::new();
            for (lo, hi, i) in intervals {
                if lo > coverage {
                    gaps += lo - coverage;
                }
                coverage = coverage.max(hi);
                members.push(i);
            }
            gaps += b.hi - coverage;
            let mut bounds = [0i64; 4];
            bounds[axis] = station.min(end);
            bounds[axis + 2] = station.max(end);
            bounds[cross] = a.lo;
            bounds[cross + 2] = b.hi;
            out.push(json!({"nominal_platform_region_xy_mm":bounds,"shared_station_mm":station,
               "outer_side_source_lines":[refs(lines,&left),refs(lines,right)],"far_edge_source_lines":refs(lines,&members),
               "far_edge_uncovered_nominal_mm":gaps,"actual_far_edge_continuous":gaps==0,
               "platform_role_verified":false,"registration_verified":false}));
        }
    }
    out
}
fn return_flights(f: &[Flight], lines: &[Line]) -> Vec<Value> {
    let mut out = Vec::new();
    for a in f {
        for b in f {
            let a0 = a.positions[0];
            let a1 = *a.positions.last().unwrap();
            let b0 = b.positions[0];
            let b1 = *b.positions.last().unwrap();
            if a.axis != b.axis
                || a.z != b.z
                || b.lo < a.hi
                || a.pitch != b.pitch
                || b.lo - a.hi > (a.hi - a.lo).min(b.hi - b.lo)
                || a1.min(b1) <= a0.max(b0)
                || (a0 != b0 && a1 != b1)
            {
                continue;
            }
            let fa = flight_json(a, lines);
            let fb = flight_json(b, lines);
            out.push(json!({"candidate_id":id(&json!(["parallel-return",fa["candidate_id"],fb["candidate_id"]])),
          "source_relationship":"parallel_adjacent_equal_pitch_runs_with_shared_end_station",
          "flight_ids":[fa["candidate_id"].clone(),fb["candidate_id"].clone()],
          "run_axis":a.axis,"run_spans_mm":[[a0,a1],[b0,b1]],"cross_spans_mm":[[a.lo,a.hi],[b.lo,b.hi]],"nominal_between_flights_gap_mm":b.lo-a.hi,
          "shared_axis_stations_mm":[(a0==b0).then_some(a0),(a1==b1).then_some(a1)],
          "planning_parameters":{"observed_spacing_intervals":[a.positions.len()-1,b.positions.len()-1],
            "tread_depths_mm":[a.pitch,b.pitch],"clear_widths_mm":[a.hi-a.lo,b.hi-b.lo]},
          "return_or_parallel_layout_unresolved":true,"landing_and_turn_verified":false,"platform_outline_candidates":return_platform_evidence(a,b,lines),
          "unresolved_parameters":["riser_counts","ascending_directions","landing_geometry","total_rise_mm","intermediate_rise_mm","slab_vertical_thickness_mm","registered_floor_placement"],
          "native_recipe_ready":false,"measurement_verified":false}));
        }
    }
    out
}
fn rail_paths(lines: &[Line]) -> Vec<Value> {
    // Actual endpoint connectivity only. Duplicates preserve all source refs.
    let mut edge_refs: BTreeMap<(Point, Point), Vec<usize>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        let key = if l.a < l.b { (l.a, l.b) } else { (l.b, l.a) };
        edge_refs.entry(key).or_default().push(i);
    }
    let edges = edge_refs.keys().copied().collect::<Vec<_>>();
    let mut adjacency: BTreeMap<Point, Vec<usize>> = BTreeMap::new();
    for (i, (a, b)) in edges.iter().enumerate() {
        adjacency.entry(*a).or_default().push(i);
        adjacency.entry(*b).or_default().push(i);
    }
    let mut remaining = (0..edges.len()).collect::<BTreeSet<_>>();
    let mut out = Vec::new();
    while let Some(&seed) = remaining.iter().next() {
        let mut member = BTreeSet::new();
        let mut todo = vec![seed];
        while let Some(i) = todo.pop() {
            if !remaining.remove(&i) {
                continue;
            }
            member.insert(i);
            for p in [edges[i].0, edges[i].1] {
                todo.extend(adjacency[&p].iter().copied());
            }
        }
        let vertices = member
            .iter()
            .flat_map(|i| [edges[*i].0, edges[*i].1])
            .collect::<BTreeSet<_>>();
        let endpoints = vertices
            .iter()
            .filter(|p| adjacency[*p].len() == 1)
            .copied()
            .collect::<Vec<_>>();
        let closed = endpoints.is_empty() && vertices.iter().all(|p| adjacency[p].len() == 2);
        let simple =
            closed || (endpoints.len() == 2 && vertices.iter().all(|p| adjacency[p].len() <= 2));
        let mut path = Vec::new();
        if simple {
            let start = endpoints
                .first()
                .copied()
                .unwrap_or(*vertices.iter().next().unwrap());
            let mut current = start;
            let mut seen = BTreeSet::new();
            path.push(start);
            while let Some(i) = adjacency[&current]
                .iter()
                .copied()
                .find(|i| !seen.contains(i))
            {
                if !seen.insert(i) {
                    break;
                }
                let (a, b) = edges[i];
                current = if a == current { b } else { a };
                if current != start {
                    path.push(current);
                } else {
                    break;
                }
            }
            if seen.len() != member.len() {
                path.clear();
            }
        }
        let ids = member
            .iter()
            .flat_map(|i| edge_refs[&edges[*i]].iter().copied())
            .collect::<Vec<_>>();
        let rr = refs(lines, &ids);
        out.push(json!({"candidate_id":id(&json!(["rail-path",rr])),"family_id":"rectangular_railing/1",
            "source_relationship":if path.is_empty(){"branching_or_unresolved_rail_layer_graph"}else{"connected_actual_rail_layer_path"},
            "source_lines":rr,"nominal_source_path_xyz_mm":path,"closed":closed&&!path.is_empty(),
            "physical_centerline_verified":false,"roof_access_verified":false,"native_recipe_ready":false,
            "unresolved_parameters":["centerline_or_outline_role","registered_floor_placement","height_mm","post_spacing_and_section","handrail_section","infill","materials","edge_role"],
            "measurement_verified":false}));
    }
    out
}
/// Two authored straight longitudinal edges and two actual end edges suggest
/// a strip even when a surrounding railing graph branches. This is a possible
/// centreline and width, not proof of a handrail, post, panel or guard height.
fn rail_strips(lines: &[Line]) -> Vec<Value> {
    let mut groups: BTreeMap<(usize, i64, i64, i64), BTreeMap<i64, Vec<usize>>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        let a = cardinal(l).unwrap();
        groups
            .entry((a, l.a[a].min(l.b[a]), l.a[a].max(l.b[a]), l.a[2]))
            .or_default()
            .entry(l.a[1 - a])
            .or_default()
            .push(i);
    }
    let mut out = Vec::new();
    for ((axis, lo, hi, z), rows) in groups {
        let positions = rows.keys().copied().collect::<Vec<_>>();
        for pair in positions.windows(2) {
            let a = pair[0];
            let b = pair[1];
            let width = b - a;
            if width <= 0 || width >= hi - lo {
                continue;
            }
            let end = |station: i64| {
                lines
                    .iter()
                    .enumerate()
                    .filter_map(|(i, l)| {
                        let cross = 1 - axis;
                        (cardinal(l) == Some(cross)
                            && l.a[axis] == station
                            && l.a[2] == z
                            && l.a[cross].min(l.b[cross]) <= a
                            && l.a[cross].max(l.b[cross]) >= b)
                            .then_some(i)
                    })
                    .collect::<Vec<_>>()
            };
            let low = end(lo);
            let high = end(hi);
            if low.is_empty() || high.is_empty() {
                continue;
            }
            let edges = rows[&a]
                .iter()
                .chain(&rows[&b])
                .copied()
                .collect::<Vec<_>>();
            let mut p = [0, 0, z];
            let mut q = p;
            p[axis] = lo;
            q[axis] = hi;
            let center = a.checked_add(b).filter(|v| v % 2 == 0).map(|v| v / 2);
            let nominal = center.map(|c| {
                p[1 - axis] = c;
                q[1 - axis] = c;
                vec![p, q]
            });
            let refs0 = refs(lines, &edges);
            let lowref = refs(lines, &low);
            let highref = refs(lines, &high);
            out.push(json!({"candidate_id":id(&json!(["rail-strip",refs0,lowref,highref])),
               "family_id":"rectangular_railing/1","source_relationship":"two_actual_parallel_rail_layer_edges_with_two_actual_end_edges",
               "nominal_strip_width_mm":width,"nominal_source_path_xyz_mm":nominal,"closed":false,
               "parallel_source_lines":refs0,"end_source_lines":[lowref,highref],
               "physical_centerline_verified":false,"roof_access_verified":false,"native_recipe_ready":false,
               "unresolved_parameters":["rail_strip_role","registered_floor_placement","height_mm","post_spacing_and_section","handrail_section","infill","materials","edge_role"],
               "measurement_verified":false}));
        }
    }
    out
}

// Source dimensions/arrow geometry augment—not replace—the existing finite
// tread/landing candidate. A section's 13 risers are not 13 tread intervals.
fn native_labels(inventory: &Value) -> impl Iterator<Item = (&Value, &str, [f64; 3])> {
    inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some((
                r,
                r["native_row"]["display_text"].as_str()?,
                serde_json::from_value(r["native_row"]["nominal_world_anchor_metres"].clone())
                    .ok()?,
            ))
        })
}
fn endpoint_other(l: &Line, p: Point) -> Option<Point> {
    if l.a == p {
        Some(l.b)
    } else if l.b == p {
        Some(l.a)
    } else {
        None
    }
}
fn arrow_evidence(
    lines: &[Line],
    axis: usize,
    run: [i64; 2],
    cross: [i64; 2],
) -> Option<(i64, Vec<Value>)> {
    let tr = 1 - axis;
    let mut matches = Vec::new();
    for shaft in lines.iter().filter(|l| {
        cardinal(l) == Some(axis)
            && (l.a[axis] - l.b[axis]).abs() * 2 > run[1] - run[0]
            && (l.a[axis] - l.b[axis]).abs() < run[1] - run[0]
            && l.a[tr] * 2 == cross[0] + cross[1]
            && [l.a, l.b]
                .iter()
                .all(|p| run[0] <= p[axis] && p[axis] <= run[1])
    }) {
        for (tip, tail) in [(shaft.a, shaft.b), (shaft.b, shaft.a)] {
            let d = (tip[axis] - tail[axis]).signum();
            let wings = lines
                .iter()
                .filter_map(|l| {
                    let other = endpoint_other(l, tip)?;
                    let forward = (tip[axis] - other[axis]) * d;
                    let side = other[tr] - tip[tr];
                    (forward > 0
                        && forward < (tip[axis] - tail[axis]).abs()
                        && side != 0
                        && other[tr] > cross[0]
                        && other[tr] < cross[1])
                        .then_some((forward, side, &l.source))
                })
                .collect::<Vec<_>>();
            if wings.len() == 2 && wings[0].0 == wings[1].0 && wings[0].1 == -wings[1].1 {
                matches.push((
                    d,
                    vec![shaft.source.clone(), wings[0].2.clone(), wings[1].2.clone()],
                ));
            }
        }
    }
    (matches.len() == 1).then(|| matches.pop().unwrap())
}
fn step_chain(
    lines: &[Line],
    start: Point,
    direction: i64,
    risers: i64,
    rise: i64,
    tread: i64,
) -> Option<(Point, Vec<Value>)> {
    if !(2..=1000).contains(&risers) || rise <= 0 || tread <= 0 {
        return None;
    }
    let mut p = start;
    let mut refs = Vec::new();
    for i in 0..risers {
        let next = [p[0], p[1] + rise, p[2]];
        let matches = lines
            .iter()
            .filter(|l| endpoint_other(l, p) == Some(next))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return None;
        }
        refs.push(matches[0].source.clone());
        p = next;
        if i + 1 < risers {
            let next = [p[0] + direction * tread, p[1], p[2]];
            let matches = lines
                .iter()
                .filter(|l| endpoint_other(l, p) == Some(next))
                .collect::<Vec<_>>();
            if matches.len() != 1 {
                return None;
            }
            refs.push(matches[0].source.clone());
            p = next;
        }
    }
    Some((p, refs))
}
fn section_evidence(
    inventory: &Value,
    risers: i64,
    rise: i64,
    tread: i64,
    platform_run: i64,
    tol: f64,
) -> Option<Value> {
    let all = scan_role_lines(inventory, "stair", [-1e9, -1e9, 1e9, 1e9], tol, false);
    let mid_regex = regex::Regex::new(r"(?i)(?:平台|landing)\s*([+-]?\d+\.\d+)\s*(?:m)?$").ok()?;
    let thickness_regex=regex::Regex::new(r"(?i)(?:板厚|slab thickness)\s*[:：=]?\s*(\d+)\s*(?:mm)?[^\d]*(?:面层|finish)\s*[:：=]?\s*(\d+)").ok()?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for l in &all {
        if l.a[0] != l.b[0] || (l.a[1] - l.b[1]).abs() != rise {
            continue;
        }
        let start = if l.a[1] < l.b[1] { l.a } else { l.b };
        for d in [-1, 1] {
            let Some((mid, first)) = step_chain(&all, start, d, risers, rise, tread) else {
                continue;
            };
            let Some((top, second)) = step_chain(&all, mid, -d, risers, rise, tread) else {
                continue;
            };
            if !seen.insert((start, d)) {
                continue;
            }
            let far = [mid[0] + d * platform_run, mid[1], mid[2]];
            let top_edge = all
                .iter()
                .filter(|l| endpoint_other(l, mid) == Some(far))
                .collect::<Vec<_>>();
            if top_edge.len() != 1 {
                continue;
            }
            let slopes = |(a, b): (Point, Point)| {
                all.iter()
                    .filter_map(|l| {
                        let (p, q) = if l.a[0] == a[0] && l.b[0] == b[0] {
                            (l.a, l.b)
                        } else if l.b[0] == a[0] && l.a[0] == b[0] {
                            (l.b, l.a)
                        } else {
                            return None;
                        };
                        let z0 = p[1] - a[1];
                        let z1 = q[1] - b[1];
                        (p[2] == a[2] && q[2] == b[2] && z0 < 0 && z0 == z1)
                            .then_some((z0, z1, &l.source))
                    })
                    .collect::<Vec<_>>()
            };
            let (s1, s2) = (slopes((start, mid)), slopes((mid, top)));
            if s1.len() != 1 || s2.len() != 1 {
                continue;
            }
            let depth = -s1[0].1;
            let bottom_a = [mid[0], mid[1] - depth, mid[2]];
            let bottom_b = [far[0], far[1] - depth, far[2]];
            let edges = [(mid, bottom_a), (far, bottom_b), (bottom_a, bottom_b)];
            let platform_refs = edges
                .iter()
                .map(|(a, b)| {
                    all.iter()
                        .find(|l| endpoint_other(l, *a) == Some(*b))
                        .map(|l| l.source.clone())
                })
                .collect::<Option<Vec<_>>>();
            let Some(mut platform_refs) = platform_refs else {
                continue;
            };
            platform_refs.push(top_edge[0].source.clone());
            let lower_x = start[0].min(mid[0]).min(far[0]);
            let upper_x = start[0].max(mid[0]).max(far[0]);
            let mid_label = native_labels(inventory)
                .filter_map(|(r, t, xy)| {
                    let c = mid_regex.captures(t)?;
                    let mm = (c.get(1)?.as_str().parse::<f64>().ok()? * 1000.).round() as i64;
                    let p = [xy[0] * 1000., xy[1] * 1000.];
                    ((p[0] >= mid[0].min(far[0]) as f64 && p[0] <= mid[0].max(far[0]) as f64)
                        && (p[1] - mid[1] as f64).abs() <= tread as f64 * 2.)
                        .then_some((mm, r))
                })
                .collect::<Vec<_>>();
            let note = native_labels(inventory)
                .filter_map(|(r, t, xy)| {
                    let c = thickness_regex.captures(t)?;
                    let thick = c.get(1)?.as_str().parse::<i64>().ok()?;
                    let finish = c.get(2)?.as_str().parse::<i64>().ok()?;
                    let p = [xy[0] * 1000., xy[1] * 1000.];
                    (p[0] >= lower_x as f64
                        && p[0] <= upper_x as f64
                        && p[1] >= start[1] as f64
                        && p[1] <= top[1] as f64)
                        .then_some((thick, finish, r))
                })
                .collect::<Vec<_>>();
            if mid_label.len() != 1 || note.len() != 1 {
                continue;
            }
            out.push(json!({"basis":"actual_two_opposed_section_sequences_and_closed_landing_with_explicit_mid_level_and_thickness_note","lower_finished_level_mm":mid_label[0].0-risers*rise,"intermediate_finished_level_mm":mid_label[0].0,"upper_finished_level_mm":mid_label[0].0+risers*rise,"actual_mid_level_label":mid_label[0].1,"actual_thickness_label":note[0].2,"authored_board_thickness_mm":note[0].0,"authored_finish_thickness_mm":note[0].1,"drawn_platform_vertical_depth_mm":depth,"drawn_first_underside_endpoint_offsets_mm":[s1[0].0,s1[0].1],"drawn_second_underside_endpoint_offsets_mm":[s2[0].0,s2[0].1],"actual_section_first_flight":first,"actual_section_second_flight":second,"actual_section_underside_lines":[s1[0].2,s2[0].2],"actual_section_platform_edges":platform_refs,"thickness_and_finish_geometry_basis_requires_confirmation":note[0].0+note[0].1!=depth,"measurement_verified":false}));
        }
    }
    (out.len() == 1).then(|| out.pop().unwrap())
}
fn annotate_return_candidates(
    inventory: &Value,
    scope: [f64; 4],
    candidates: &mut [Value],
    tol: f64,
) {
    let re = regex::Regex::new(
        r"(?i)^(?:上|up)\s*(\d+)\s*R\s*[×x*]\s*(\d+)\s*/\s*(\d+)\s*T\s*[×x*]\s*(\d+)\s*$",
    )
    .unwrap();
    let all = scan_role_lines(inventory, "stair", scope, tol, false);
    for c in candidates {
        let Some(axis) = c["run_axis"]
            .as_u64()
            .filter(|i| *i < 2)
            .map(|i| i as usize)
        else {
            continue;
        };
        let Ok(runs) = serde_json::from_value::<[[i64; 2]; 2]>(c["run_spans_mm"].clone()) else {
            continue;
        };
        let Ok(cross) = serde_json::from_value::<[[i64; 2]; 2]>(c["cross_spans_mm"].clone()) else {
            continue;
        };
        let tr = 1 - axis;
        let mut both = Vec::new();
        let mut signs = Vec::new();
        for i in 0..2 {
            let marks = native_labels(inventory)
                .filter_map(|(r, t, xy)| {
                    let m = re.captures(t)?;
                    let vals = (1..=4)
                        .map(|j| m.get(j)?.as_str().parse::<i64>().ok())
                        .collect::<Option<Vec<_>>>()?;
                    let a = xy[axis] * 1000.;
                    let b = xy[tr] * 1000.;
                    (a >= runs[i][0] as f64
                        && a <= runs[i][1] as f64
                        && b >= cross[i][0] as f64
                        && b <= cross[i][1] as f64
                        && vals[0] == vals[2] + 1
                        && vals[2]
                            == c["planning_parameters"]["observed_spacing_intervals"][i]
                                .as_i64()?
                        && vals[3] == c["planning_parameters"]["tread_depths_mm"][i].as_i64()?)
                    .then_some((vals, r))
                })
                .collect::<Vec<_>>();
            if marks.len() != 1 {
                break;
            }
            let Some((sign, refs)) = arrow_evidence(&all, axis, runs[i], cross[i]) else {
                break;
            };
            signs.push(sign);
            let (v, r) = &marks[0];
            both.push(json!({"riser_count":v[0],"riser_height_mm":v[1],"tread_count":v[2],"tread_depth_mm":v[3],"actual_mark":r,"actual_ascent_arrow_lines":refs,"source_ascent_sign":sign}));
        }
        if both.len() != 2 || signs[0] == signs[1] {
            continue;
        }
        let platforms = c["platform_outline_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter(|(_, p)| p["actual_far_edge_continuous"] == true)
            .collect::<Vec<_>>();
        if platforms.len() != 1 {
            continue;
        }
        let (index, p) = platforms[0];
        let station = p["shared_station_mm"].as_i64().unwrap_or(i64::MIN);
        let Some(first) = (0..2).find(|i| {
            if signs[*i] > 0 {
                runs[*i][1] == station
            } else {
                runs[*i][0] == station
            }
        }) else {
            continue;
        };
        let a = &both[first];
        let b = &both[1 - first];
        if a["riser_count"] != b["riser_count"]
            || a["riser_height_mm"] != b["riser_height_mm"]
            || a["tread_depth_mm"] != b["tread_depth_mm"]
        {
            continue;
        }
        let Ok(box0) =
            serde_json::from_value::<[i64; 4]>(p["nominal_platform_region_xy_mm"].clone())
        else {
            continue;
        };
        let plat = box0[axis + 2] - box0[axis];
        let section = section_evidence(
            inventory,
            a["riser_count"].as_i64().unwrap(),
            a["riser_height_mm"].as_i64().unwrap(),
            a["tread_depth_mm"].as_i64().unwrap(),
            plat,
            tol,
        );
        c["actual_annotated_stair_controls"] = json!({"flights":both,"platform_candidate_index":index,"first_ascending_flight_index":first,"terminal_riser_at_landing":true,"section":section,"measurement_verified":false});
    }
}
// Paired long rail edges can meet at a drawn post without an authored end cap.
// Derive a nominal centreline only when actual square posts include both ends.
fn source_path(c: &Value) -> Option<Vec<Point>> {
    serde_json::from_value(c["nominal_source_path_xyz_mm"].clone()).ok()
}
fn square_post(c: &Value) -> Option<(Point, i64)> {
    if c["closed"] != true {
        return None;
    }
    let p = source_path(c)?;
    if p.len() != 4 {
        return None;
    }
    let lo = [p.iter().map(|p| p[0]).min()?, p.iter().map(|p| p[1]).min()?];
    let hi = [p.iter().map(|p| p[0]).max()?, p.iter().map(|p| p[1]).max()?];
    let size = hi[0] - lo[0];
    if size <= 0
        || hi[1] - lo[1] != size
        || size % 2 != 0
        || !p
            .iter()
            .all(|p| [lo[0], hi[0]].contains(&p[0]) && [lo[1], hi[1]].contains(&p[1]))
    {
        return None;
    }
    Some(([(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, p[0][2]], size))
}
fn paired_post_rails(paths: &[Value]) -> Vec<Value> {
    let posts = paths
        .iter()
        .filter_map(|c| square_post(c).map(|(p, s)| (p, s, c)))
        .collect::<Vec<_>>();
    let edges = paths
        .iter()
        .filter(|c| c["closed"] == false)
        .filter_map(|c| {
            let p = source_path(c)?;
            if p.len() != 2 {
                return None;
            }
            let ax = (0..2).find(|i| {
                p[0][*i] != p[1][*i] && p[0][1 - *i] == p[1][1 - *i] && p[0][2] == p[1][2]
            })?;
            Some((p, ax, c))
        })
        .collect::<Vec<_>>();
    let mut segments = Vec::<(Point, Point, i64, i64, Vec<Value>, Vec<Value>, i64)>::new();
    for (i, (a, ax, ca)) in edges.iter().enumerate() {
        let ax = *ax;
        let tr = 1 - ax;
        for (b, other, cb) in &edges[i + 1..] {
            if *other != ax || a[0][2] != b[0][2] {
                continue;
            }
            let lo = a[0][ax].min(a[1][ax]);
            let hi = a[0][ax].max(a[1][ax]);
            if lo != b[0][ax].min(b[1][ax]) || hi != b[0][ax].max(b[1][ax]) {
                continue;
            }
            let width = (a[0][tr] - b[0][tr]).abs();
            if width <= 0 || width % 2 != 0 {
                continue;
            }
            let center = (a[0][tr] + b[0][tr]) / 2;
            let mut on = posts
                .iter()
                .filter(|(p, size, _)| {
                    p[tr] == center
                        && p[2] == a[0][2]
                        && p[ax] >= lo
                        && p[ax] <= hi
                        && *size <= width
                })
                .collect::<Vec<_>>();
            on.sort_by_key(|(p, _, _)| p[ax]);
            if on.len() < 2
                || on[0].0[ax] != lo
                || on.last().unwrap().0[ax] != hi
                || on.iter().any(|p| p.1 != on[0].1)
            {
                continue;
            }
            let station_spacing = on
                .windows(2)
                .map(|w| w[1].0[ax] - w[0].0[ax])
                .collect::<Vec<_>>();
            if station_spacing.iter().any(|d| *d <= 0) {
                continue;
            }
            let mut begin = [center, center, a[0][2]];
            let mut end = begin;
            begin[ax] = lo;
            end[ax] = hi;
            segments.push((
                begin,
                end,
                width,
                on[0].1,
                vec![(*ca).clone(), (*cb).clone()],
                on.iter().map(|p| p.2.clone()).collect(),
                *station_spacing.iter().max().unwrap(),
            ));
        }
    }
    // A nonbranching pair of perpendicular centreline segments sharing an actual
    // end post forms an L; disconnected segments are not silently joined.
    let mut used = BTreeSet::new();
    let mut result = Vec::new();
    for i in 0..segments.len() {
        if used.contains(&i) {
            continue;
        }
        let a = &segments[i];
        let links = (0..segments.len())
            .filter(|j| {
                *j != i
                    && !used.contains(j)
                    && segments[*j].2 == a.2
                    && segments[*j].3 == a.3
                    && [a.0, a.1]
                        .iter()
                        .any(|p| *p == segments[*j].0 || *p == segments[*j].1)
            })
            .collect::<Vec<_>>();
        if links.len() > 1 {
            continue;
        }
        let (points, edges, mut posts, spacing) = if let Some(j) = links.first() {
            let b = &segments[*j];
            let shared = if a.0 == b.0 || a.0 == b.1 { a.0 } else { a.1 };
            let before = if a.0 == shared { a.1 } else { a.0 };
            let after = if b.0 == shared { b.1 } else { b.0 };
            if before == after {
                continue;
            }
            used.insert(*j);
            let mut e = a.4.clone();
            e.extend(b.4.clone());
            let mut p = a.5.clone();
            p.extend(b.5.clone());
            (vec![before, shared, after], e, p, a.6.max(b.6))
        } else {
            (vec![a.0, a.1], a.4.clone(), a.5.clone(), a.6)
        };
        used.insert(i);
        posts.sort_by_key(|p| p["candidate_id"].to_string());
        posts.dedup_by(|a, b| a["candidate_id"] == b["candidate_id"]);
        let refs = edges
            .iter()
            .chain(posts.iter())
            .flat_map(|c| c["source_lines"].as_array().into_iter().flatten().cloned())
            .collect::<Vec<_>>();
        result.push(json!({"candidate_id":id(&json!(["paired-post-rail",points,refs])),"family_id":"rectangular_railing/1","source_relationship":"actual_paired_rail_edges_and_end_post_centres","nominal_source_path_xyz_mm":points,"closed":false,"source_lines":refs,"actual_rail_edge_candidates":edges,"actual_post_candidates":posts,"actual_drawn_rail_width_mm":a.2,"actual_drawn_square_post_size_mm":a.3,"actual_max_post_station_spacing_mm":spacing,"physical_centerline_verified":false,"measurement_verified":false,"native_recipe_ready":false}));
    }
    result
}
fn annotated_guard(inventory: &Value, c: &Value) -> Option<Value> {
    let path = source_path(c)?;
    let x0 = path.iter().map(|p| p[0]).min()?;
    let x1 = path.iter().map(|p| p[0]).max()?;
    let y0 = path.iter().map(|p| p[1]).min()?;
    let y1 = path.iter().map(|p| p[1]).max()?;
    let prox = c["actual_max_post_station_spacing_mm"].as_i64()? as f64;
    let local = native_labels(inventory)
        .filter(|(_, _, xy)| {
            xy[0] * 1000. >= x0 as f64 - prox
                && xy[0] * 1000. <= x1 as f64 + prox
                && xy[1] * 1000. >= y0 as f64 - prox
                && xy[1] * 1000. <= y1 as f64 + prox
        })
        .collect::<Vec<_>>();
    let excluded = local
        .iter()
        .filter(|(_, s, _)| s.contains("不上人") || s.contains("不设栏杆") || s.contains("投影"))
        .map(|(r, _, _)| *r)
        .collect::<Vec<_>>();
    if !excluded.is_empty() {
        return Some(
            json!({"state":"excluded_projection_or_non_accessible_source_role","actual_exclusion_labels":excluded,"native_recipe_ready":false}),
        );
    }
    let access_re =
        regex::Regex::new(r"(?i)(?:上人露台|accessible terrace)\s*([+-]?\d+\.\d+)").ok()?;
    let access = local
        .iter()
        .filter_map(|(r, t, _)| {
            let m = access_re.captures(t)?;
            Some((
                (m.get(1)?.as_str().parse::<f64>().ok()? * 1000.).round() as i64,
                *r,
            ))
        })
        .collect::<Vec<_>>();
    if access.len() != 1 {
        return None;
    }
    let mark_re = regex::Regex::new(
        r"(?i)^([A-Z][A-Z0-9_-]*\d[A-Z0-9_-]*)\s*(?:栏杆|guardrail|railing)\s*H\s*=?\s*(\d+)",
    )
    .ok()?;
    let marks = local
        .iter()
        .filter_map(|(r, t, _)| {
            let m = mark_re.captures(t)?;
            Some((
                m.get(1)?.as_str().to_owned(),
                m.get(2)?.as_str().parse::<i64>().ok()?,
                *r,
            ))
        })
        .collect::<Vec<_>>();
    if marks.len() != 1 {
        return None;
    }
    let (mark, h, mark_ref) = &marks[0];
    let detail_re=regex::Regex::new(r"(?i)(?:立柱|post)\s*(\d+)\s*[×x*]\s*(\d+).*?(?:扶手|handrail)\s*(\d+)\s*[×x*]\s*(\d+).*?(?:净距|clear gap)\s*(?:≤|<=|不大于)\s*(\d+)").ok()?;
    let details = native_labels(inventory)
        .filter_map(|(r, t, xy)| {
            if !t.starts_with(mark) || !t.contains("栏杆") {
                return None;
            }
            let m = detail_re.captures(t)?;
            let vals = (1..=5)
                .map(|i| m.get(i)?.as_str().parse::<i64>().ok())
                .collect::<Option<Vec<_>>>()?;
            Some((vals, r, xy))
        })
        .collect::<Vec<_>>();
    if details.len() != 1 {
        return None;
    }
    let (v, detail, xy) = &details[0];
    if v[0] != v[1]
        || v[0] != c["actual_drawn_square_post_size_mm"].as_i64()?
        || v[2] != c["actual_drawn_rail_width_mm"].as_i64()?
    {
        return None;
    }
    // Detail geometry: actual repeated narrow rectangles with common vertical
    // bounds. Width is observed, out-of-plane depth and a lower rail are not.
    let lines = scan_role_lines(inventory, "railing", [-1e9, -1e9, 1e9, 1e9], 0.5, true);
    let paths = rail_paths(&lines);
    let mut groups = BTreeMap::<(i64, i64, i64), Vec<(i64, Value)>>::new();
    for p in paths.iter().filter(|p| p["closed"] == true) {
        let Some(q) = source_path(p) else {
            continue;
        };
        if q.len() != 4 {
            continue;
        }
        let lo = q.iter().map(|p| p[0]).min()?;
        let hi = q.iter().map(|p| p[0]).max()?;
        let y = q.iter().map(|p| p[1]).min()?;
        let top_y = q.iter().map(|p| p[1]).max()?;
        let width = hi - lo;
        if width <= 0
            || width >= v[0]
            || top_y - y <= *h / 2
            || top_y - y >= *h
            || ((y + top_y) as f64 / 2. - xy[1] * 1000.).abs() > *h as f64 * 2.
            || ((lo + hi) as f64 / 2. - xy[0] * 1000.).abs() > *h as f64 * 4.
        {
            continue;
        }
        groups
            .entry((y, top_y, width))
            .or_default()
            .push((lo, p.clone()));
    }
    let mut bar_candidates = Vec::new();
    for ((y, top, width), mut b) in groups {
        b.sort_by_key(|x| x.0);
        if b.len() < 3 {
            continue;
        }
        let steps = b.windows(2).map(|w| w[1].0 - w[0].0).collect::<Vec<_>>();
        if steps
            .iter()
            .any(|s| *s <= width || *s - width > v[4] || (*s - steps[0]).abs() > 1)
        {
            continue;
        }
        let bottom_clear = *h - v[3] - (top - y);
        if bottom_clear < 0 {
            continue;
        }
        bar_candidates.push(json!({"bar_width_mm":width,"actual_bar_clear_gap_mm":steps[0]-width,"actual_bar_bottom_clearance_mm":bottom_clear,"actual_detail_bars":b.into_iter().map(|x|x.1).collect::<Vec<_>>(),"depth_mm_unresolved":true,"lower_rail_unresolved":true}));
    }
    let infill = (bar_candidates.len() == 1).then(|| bar_candidates.pop().unwrap());
    Some(
        json!({"state":"actual_accessible_terrace_and_matching_guard_detail","nominal_base_elevation_mm":access[0].0,"actual_access_label":access[0].1,"actual_guard_mark_label":mark_ref,"actual_guard_detail_label":detail,"height_mm":h,"post_size_mm":v[0],"handrail_width_mm":v[2],"handrail_height_mm":v[3],"maximum_clear_gap_mm":v[4],"actual_detail_infill":infill,"measurement_verified":false}),
    )
}
pub fn analyze_scope(
    inventory: &Value,
    scope_id: &str,
    region: [f64; 4],
    nominal_rounding_tolerance_mm: f64,
) -> Result<Value> {
    if !(0.0..=0.5).contains(&nominal_rounding_tolerance_mm)
        || region.iter().any(|x| !x.is_finite())
        || region[0] >= region[2]
        || region[1] >= region[3]
    {
        return Err(bad("invalid source scope or rounding tolerance"));
    }
    let stairs = scan(inventory, "stair", region, nominal_rounding_tolerance_mm);
    let rails = scan(inventory, "railing", region, nominal_rounding_tolerance_mm);
    let f = flights(&stairs);
    let mut returns = return_flights(&f, &stairs);
    annotate_return_candidates(
        inventory,
        region,
        &mut returns,
        nominal_rounding_tolerance_mm,
    );
    let mut rail_paths = rail_paths(&rails);
    let mut paired = paired_post_rails(&rail_paths);
    for c in &mut paired {
        c["actual_guard_controls"] = json!(annotated_guard(inventory, c));
        // Exclude the actual constituent paths of a projected/non-accessible
        // guard as well; a manual selection cannot bypass the source role by
        // choosing one of the two drawn sides or a post rectangle.
        if c["actual_guard_controls"]["state"]
            == "excluded_projection_or_non_accessible_source_role"
        {
            let ids = c["actual_rail_edge_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(c["actual_post_candidates"].as_array().into_iter().flatten())
                .map(|p| p["candidate_id"].clone())
                .collect::<Vec<_>>();
            for p in &mut rail_paths {
                if ids.contains(&p["candidate_id"]) {
                    p["actual_guard_controls"] = c["actual_guard_controls"].clone();
                }
            }
        }
    }
    rail_paths.extend(paired);
    Ok(
        json!({"schema":"tomoai.dxf-stair-railing-source/1","source_sha256":inventory["source_sha256"],"scope_id":scope_id,
       "region_xy_m":region,"nominal_rounding_tolerance_mm":nominal_rounding_tolerance_mm,
       "actual_cardinal_stair_lines":stairs.len(),"actual_cardinal_railing_lines":rails.len(),
       "stair_flight_candidates":f.iter().map(|x|flight_json(x,&stairs)).collect::<Vec<_>>(),
       "straight_stair_family_candidates":landings(&f,&stairs),"parallel_return_flight_candidates":returns,"railing_path_candidates":rail_paths,"railing_strip_candidates":rail_strips(&rails),
       "geometry_written":false,"measurement_verified":false,"provider_calls":0}),
    )
}
/// Remaining architectural choices must be supplied explicitly by the caller
/// (source level/section binding or adjustable concept). Never derive them
/// from a repeated line count without declaring that interpretation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StraightStairControls {
    pub key: String,
    pub group: String,
    pub lower_level_mm: i64,
    pub upper_level_mm: i64,
    pub intermediate_level_mm: Option<i64>,
    pub ascending_from_lower_axis_station: bool,
    pub source_intervals_interpreted_as_risers: bool,
    pub slab_vertical_thickness_mm: i64,
    pub finish_thickness_mm: i64,
    pub structure_material: String,
    pub finish_material: String,
    pub registered_origin_xy_mm: [i64; 2],
    pub source_basis_note: String,
}
pub fn straight_stair_recipe(candidate: &Value, c: StraightStairControls) -> Result<Value> {
    if candidate["family_id"] != "continuous_stair_plate/1"
        || candidate["source_relationship"]
            != "same_axis_separated_repeated_runs_with_two_actual_landing_side_edges"
        || !c.source_intervals_interpreted_as_risers
        || c.source_basis_note.trim().is_empty()
    {
        return Err(bad(
            "actual straight stair candidate and declared riser/level basis required",
        ));
    }
    let p = &candidate["planning_parameters"];
    let axis = candidate["run_axis"]
        .as_u64()
        .ok_or_else(|| bad("stair axis"))?;
    let mut counts = serde_json::from_value::<[i64; 2]>(p["observed_spacing_intervals"].clone())
        .map_err(|_| bad("stair intervals"))?;
    let mut depths = serde_json::from_value::<[i64; 2]>(p["tread_depths_mm"].clone())
        .map_err(|_| bad("stair pitch"))?;
    let direction = match (axis, c.ascending_from_lower_axis_station) {
        (0, true) => "positive_x",
        (0, false) => "negative_x",
        (1, true) => "positive_y",
        (1, false) => "negative_y",
        _ => return Err(bad("stair axis")),
    };
    if !c.ascending_from_lower_axis_station {
        counts.reverse();
        depths.reverse();
    }
    let rise = c
        .upper_level_mm
        .checked_sub(c.lower_level_mm)
        .filter(|z| *z > 0)
        .ok_or_else(|| bad("stair level span"))?;
    let intermediate = c
        .intermediate_level_mm
        .map(|z| {
            z.checked_sub(c.lower_level_mm)
                .filter(|d| *d > 0 && *d < rise)
                .ok_or_else(|| bad("stair intermediate level"))
        })
        .transpose()?
        .unwrap_or(0);
    Ok(
        json!({"family_id":"continuous_stair_plate/1","key":c.key,"riser_counts":counts,"tread_depths_mm":depths,
      "total_rise_mm":rise,"intermediate_rise_mm":intermediate,"clear_width_mm":p["clear_width_mm"],"platform_length_mm":p["platform_length_mm"],
      "slab_vertical_thickness_mm":c.slab_vertical_thickness_mm,"finish_thickness_mm":c.finish_thickness_mm,
      "structure_material":c.structure_material,"finish_material":c.finish_material,"direction":direction,"source_basis_note":c.source_basis_note,
      "occurrences":[{"key":c.key,"group":c.group,"origin_mm":[c.registered_origin_xy_mm[0],c.registered_origin_xy_mm[1],c.lower_level_mm]}]}),
    )
}
/// Interpret a source-observed pair and an explicitly selected complete
/// platform as one adjustable switchback. The caller provides actual source
/// registration and level evidence, or declares its nominal vertical controls.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwitchbackControls {
    pub key: String,
    pub group: String,
    pub platform_candidate_index: usize,
    pub first_ascending_flight_index: usize,
    pub source_intervals_interpreted_as_risers: bool,
    pub lower_level_mm: i64,
    pub upper_level_mm: i64,
    pub intermediate_level_mm: Option<i64>,
    pub slab_vertical_thickness_mm: i64,
    pub finish_thickness_mm: i64,
    pub structure_material: String,
    pub finish_material: String,
    pub source_basis_note: String,
    pub nominal_registration: Value,
    pub nominal_rounding_tolerance_mm: f64,
}
pub fn switchback_stair_recipe(candidate: &Value, c: SwitchbackControls) -> Result<Value> {
    if candidate["source_relationship"]
        != "parallel_adjacent_equal_pitch_runs_with_shared_end_station"
        || c.first_ascending_flight_index > 1
        || c.source_basis_note.trim().is_empty()
        || !(0.0..=0.5).contains(&c.nominal_rounding_tolerance_mm)
    {
        return Err(bad(
            "actual return-run evidence and explicit stair interpretation required",
        ));
    }
    let platform = candidate["platform_outline_candidates"]
        .get(c.platform_candidate_index)
        .filter(|p| p["actual_far_edge_continuous"] == true)
        .ok_or_else(|| bad("actual complete source platform outline required"))?;
    let observed = (!c.source_intervals_interpreted_as_risers)
        .then(|| &candidate["actual_annotated_stair_controls"]);
    if let Some(a) = observed {
        let sec = &a["section"];
        if a["terminal_riser_at_landing"] != true
            || a["platform_candidate_index"] != c.platform_candidate_index
            || a["first_ascending_flight_index"] != c.first_ascending_flight_index
            || sec["lower_finished_level_mm"] != c.lower_level_mm
            || sec["upper_finished_level_mm"] != c.upper_level_mm
            || sec["intermediate_finished_level_mm"].as_i64() != c.intermediate_level_mm
            || sec["authored_board_thickness_mm"] != c.slab_vertical_thickness_mm
            || sec["authored_finish_thickness_mm"] != c.finish_thickness_mm
        {
            return Err(bad(
                "actual annotated stair section and finished-floor controls must agree",
            ));
        }
    }
    let source_axis = candidate["run_axis"]
        .as_u64()
        .filter(|v| *v < 2)
        .ok_or_else(|| bad("source run axis"))? as usize;
    let m: [[f64; 2]; 2] = serde_json::from_value(c.nominal_registration["linear_matrix"].clone())
        .map_err(|_| bad("actual source mapping matrix"))?;
    let t: [f64; 2] = serde_json::from_value(c.nominal_registration["translation_m"].clone())
        .map_err(|_| bad("actual source mapping translation"))?;
    let axis = (0..2)
        .find(|i| m[*i][source_axis].abs() == 1. && m[*i][1 - source_axis] == 0.)
        .filter(|i| m[1 - *i][source_axis] == 0. && m[1 - *i][1 - source_axis].abs() == 1.)
        .ok_or_else(|| bad("cardinal source registration required"))?;
    let cross = 1 - axis;
    type Box2 = [[i64; 2]; 2];
    let mapped = |raw: [i64; 4]| -> Result<Box2> {
        let mut bounds = [[i64::MAX; 2], [i64::MIN; 2]];
        for x in [raw[0], raw[2]] {
            for y in [raw[1], raw[3]] {
                for k in 0..2 {
                    let v = m[k][0] * x as f64 + m[k][1] * y as f64 + t[k] * 1000.;
                    if !v.is_finite()
                        || v.abs() > 1e9
                        || (v - v.round()).abs() > c.nominal_rounding_tolerance_mm
                    {
                        return Err(bad("registered nominal source point not representable"));
                    }
                    let n = v.round() as i64;
                    bounds[0][k] = bounds[0][k].min(n);
                    bounds[1][k] = bounds[1][k].max(n);
                }
            }
        }
        Ok(bounds)
    };
    let raw_platform =
        serde_json::from_value::<[i64; 4]>(platform["nominal_platform_region_xy_mm"].clone())
            .map_err(|_| bad("source platform bounds"))?;
    let landing = mapped(raw_platform)?;
    let runs: [[i64; 2]; 2] = serde_json::from_value(candidate["run_spans_mm"].clone())
        .map_err(|_| bad("source run bounds"))?;
    let crosses: [[i64; 2]; 2] = serde_json::from_value(candidate["cross_spans_mm"].clone())
        .map_err(|_| bad("source cross bounds"))?;
    let p = &candidate["planning_parameters"];
    let counts: [i64; 2] = serde_json::from_value(p["observed_spacing_intervals"].clone())
        .map_err(|_| bad("source riser interpretation"))?;
    let physical_counts = counts;
    let counts = if let Some(a) = observed {
        [
            a["flights"][0]["riser_count"]
                .as_i64()
                .ok_or_else(|| bad("actual first riser count"))?,
            a["flights"][1]["riser_count"]
                .as_i64()
                .ok_or_else(|| bad("actual second riser count"))?,
        ]
    } else {
        counts
    };
    let pitches: [i64; 2] = serde_json::from_value(p["tread_depths_mm"].clone())
        .map_err(|_| bad("source tread pitch"))?;
    let widths: [i64; 2] = serde_json::from_value(p["clear_widths_mm"].clone())
        .map_err(|_| bad("source flight widths"))?;
    let mut boxes = [[[0; 2]; 2]; 2];
    for i in 0..2 {
        let mut raw = [0i64; 4];
        raw[source_axis] = runs[i][0];
        raw[source_axis + 2] = runs[i][1];
        raw[1 - source_axis] = crosses[i][0];
        raw[3 - source_axis] = crosses[i][1];
        boxes[i] = mapped(raw)?;
        if physical_counts[i].checked_mul(pitches[i]) != Some(boxes[i][1][axis] - boxes[i][0][axis])
            || widths[i] != boxes[i][1][cross] - boxes[i][0][cross]
        {
            return Err(bad("registered source footprint and tread spans differ"));
        }
    }
    let origin = [
        boxes[0][0][0].min(boxes[1][0][0]).min(landing[0][0]),
        boxes[0][0][1].min(boxes[1][0][1]).min(landing[0][1]),
    ];
    let total = c
        .upper_level_mm
        .checked_sub(c.lower_level_mm)
        .filter(|n| *n > 0)
        .ok_or_else(|| bad("stair nominal vertical interval"))?;
    let order = [
        c.first_ascending_flight_index,
        1 - c.first_ascending_flight_index,
    ];
    let r1 = c
        .intermediate_level_mm
        .map(|n| {
            n.checked_sub(c.lower_level_mm)
                .filter(|r| *r > 0 && *r < total)
                .ok_or_else(|| bad("nominal intermediate level"))
        })
        .transpose()?
        .unwrap_or_else(|| {
            ((total as f64) * (counts[order[0]] as f64) / (counts[0] + counts[1]) as f64).round()
                as i64
        });
    let mut flights = Vec::new();
    for (stage, i) in order.into_iter().enumerate() {
        let b = boxes[i];
        let (begin, end, sign) = if b[1][axis] == landing[0][axis] {
            (b[0][axis], b[1][axis], 1)
        } else if b[0][axis] == landing[1][axis] {
            (b[1][axis], b[0][axis], -1)
        } else {
            return Err(bad("registered flight does not meet actual landing edge"));
        };
        let dir = match (axis, if stage == 0 { sign } else { -sign }) {
            (0, 1) => "positive_x",
            (0, -1) => "negative_x",
            (1, 1) => "positive_y",
            _ => "negative_y",
        };
        let mut xy = [0, 0];
        xy[axis] = (if stage == 0 { begin } else { end }) - origin[axis];
        xy[cross] = b[0][cross] - origin[cross];
        let rise = if stage == 0 { r1 } else { total - r1 };
        let mut flight = json!({"direction":dir,"origin_xy_mm":xy,"rise_mm":rise,"riser_count":counts[i],"tread_depth_mm":pitches[i],"clear_width_mm":widths[i]});
        if let Some(a) = observed {
            let sec = &a["section"];
            let offsets: [i64; 2] = serde_json::from_value(
                sec[if stage == 0 {
                    "drawn_first_underside_endpoint_offsets_mm"
                } else {
                    "drawn_second_underside_endpoint_offsets_mm"
                }]
                .clone(),
            )
            .map_err(|_| bad("actual section underside endpoint offsets"))?;
            let drawn = sec["drawn_platform_vertical_depth_mm"]
                .as_i64()
                .ok_or_else(|| bad("actual drawn platform depth"))?;
            // The authored thickness+finish and the line-drawn gross depth may differ.
            // Choose the explicit adjustable written dimensions, retaining source slope
            // and reporting the offset rather than claiming graphic thickness equality.
            let delta = c.slab_vertical_thickness_mm + c.finish_thickness_mm - drawn;
            flight["terminal_riser_at_landing"] = json!(true);
            flight["underside_endpoints_z_mm"] =
                json!([offsets[0] - delta, rise + offsets[1] - delta]);
        }
        flights.push(flight);
    }
    let mut family = json!({"family_id":"switchback_stair_plate/1","key":c.key,"flights":flights,
      "platform":{"origin_xy_mm":[landing[0][0]-origin[0],landing[0][1]-origin[1]],"size_xy_mm":[landing[1][0]-landing[0][0],landing[1][1]-landing[0][1]]},
      "slab_vertical_thickness_mm":c.slab_vertical_thickness_mm,"finish_thickness_mm":c.finish_thickness_mm,"structure_material":c.structure_material,"finish_material":c.finish_material,
      "source_basis_note":c.source_basis_note,"occurrences":[{"key":c.key,"group":c.group,"origin_mm":[origin[0],origin[1],c.lower_level_mm]}]});
    if observed.is_some() {
        family["landing_vertical_thickness_mm"] = json!(c.slab_vertical_thickness_mm);
    }
    Ok(family)
}

/// A connected drawing path is not automatically a guard centerline; only
/// explicitly interpreted source paths may form a family recipe.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailControls {
    pub key: String,
    pub group: String,
    pub source_path_interpreted_as_centerline: bool,
    pub registered_origin_mm: [i64; 3],
    pub base_mm: i64,
    pub height_mm: i64,
    pub max_post_spacing_mm: i64,
    pub post_size_mm: i64,
    pub handrail_width_mm: i64,
    pub handrail_height_mm: i64,
    pub post_material: String,
    pub handrail_material: String,
    pub edge_role: String,
    pub infill: Value,
}
pub fn railing_recipe(candidate: &Value, c: RailControls) -> Result<Value> {
    if candidate["family_id"] != "rectangular_railing/1" || !c.source_path_interpreted_as_centerline
    {
        return Err(bad("declared source railing centerline required"));
    }
    let raw = serde_json::from_value::<Vec<Point>>(candidate["nominal_source_path_xyz_mm"].clone())
        .map_err(|_| bad("source rail path"))?;
    if raw.len() < 2 {
        return Err(bad("source rail path unresolved"));
    }
    let origin = raw[0];
    let path = raw
        .iter()
        .map(|p| [p[0] - origin[0], p[1] - origin[1]])
        .collect::<Vec<_>>();
    Ok(
        json!({"family_id":"rectangular_railing/1","key":c.key,"path_xy_mm":path,"closed":candidate["closed"],
      "base_mm":c.base_mm,"height_mm":c.height_mm,"max_post_spacing_mm":c.max_post_spacing_mm,"post_size_mm":c.post_size_mm,
      "handrail_width_mm":c.handrail_width_mm,"handrail_height_mm":c.handrail_height_mm,"post_material":c.post_material,
      "handrail_material":c.handrail_material,"edge_role":c.edge_role,"infill":c.infill,
      "occurrences":[{"key":c.key,"group":c.group,"origin_mm":c.registered_origin_mm}]}),
    )
}
/// Map an actual source path into the same nominal registered chart before
/// generating relative rail geometry. The caller chooses the vertical datum
/// and nominal member controls; source XY is not a caller-adjustable guess.
pub fn registered_railing_recipe(
    candidate: &Value,
    mapping: &Value,
    mut c: RailControls,
    tol: f64,
) -> Result<Value> {
    if !(0.0..=0.5).contains(&tol) {
        return Err(bad("nominal source rounding tolerance"));
    }
    let m: [[f64; 2]; 2] = serde_json::from_value(mapping["linear_matrix"].clone())
        .map_err(|_| bad("source rail registration matrix"))?;
    let t: [f64; 2] = serde_json::from_value(mapping["translation_m"].clone())
        .map_err(|_| bad("source rail registration translation"))?;
    let cardinal = (m[0][0].abs() == 1. && m[0][1] == 0. && m[1][0] == 0. && m[1][1].abs() == 1.)
        || (m[0][1].abs() == 1. && m[0][0] == 0. && m[1][1] == 0. && m[1][0].abs() == 1.);
    if !cardinal {
        return Err(bad("source rail registration not cardinal"));
    }
    let raw = serde_json::from_value::<Vec<Point>>(candidate["nominal_source_path_xyz_mm"].clone())
        .map_err(|_| bad("actual source rail path"))?;
    let mapped = raw
        .iter()
        .map(|p| {
            let mut q = *p;
            for k in 0..2 {
                let v = m[k][0] * p[0] as f64 + m[k][1] * p[1] as f64 + t[k] * 1000.;
                if !v.is_finite() || v.abs() > 1e9 || (v - v.round()).abs() > tol {
                    return Err(bad("registered source rail point not representable"));
                }
                q[k] = v.round() as i64;
            }
            Ok(q)
        })
        .collect::<Result<Vec<_>>>()?;
    let first = mapped
        .first()
        .ok_or_else(|| bad("source rail path absent"))?;
    c.registered_origin_mm[0] = first[0];
    c.registered_origin_mm[1] = first[1];
    let mut placed = candidate.clone();
    placed["nominal_source_path_xyz_mm"] = json!(mapped);
    railing_recipe(&placed, c)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    source: InventoryPin,
    native: PathBuf,
    native_sha256: String,
    #[serde(default)]
    scope_ids: Vec<String>,
    #[serde(default)]
    owner_region_xy_m: Option<[f64; 4]>,
    nominal_rounding_tolerance_mm: f64,
}
pub fn run_source_request(raw: &[u8]) -> Result<Value> {
    let r: Request =
        serde_json::from_slice(raw).map_err(|_| bad("invalid source stair/railing request"))?;
    if r.schema != "tomoai.dxf-stair-railing-request/1" {
        return Err(bad("source stair/railing request schema"));
    }
    let v = load_inventory(&r.source, &r.native, &r.native_sha256)?;
    let mut results = Vec::new();
    if let Some(b) = r.owner_region_xy_m {
        results.push(analyze_scope(
            &v,
            "owner_selected_region",
            b,
            r.nominal_rounding_tolerance_mm,
        )?);
    } else {
        for scope in v["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(key) = scope["sheet_grid_candidate_id"].as_str() else {
                continue;
            };
            if !r.scope_ids.is_empty() && !r.scope_ids.iter().any(|s| s == key) {
                continue;
            }
            let Ok(b) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone())
            else {
                continue;
            };
            results.push(analyze_scope(&v, key, b, r.nominal_rounding_tolerance_mm)?);
        }
    }
    Ok(
        json!({"schema":"tomoai.dxf-stair-railing-source-review/1","source_id":r.source.source_id,"source_sha256":r.source.source_sha256,
      "inventory_sha256":r.source.inventory_sha256,"scope_results":results,"geometry_written":false,"measurement_verified":false,"provider_calls":0}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};
    #[test]
    fn true_terminal_steps_and_post_bound_rail_pairs() {
        let line = |a: Point, b: Point| Line {
            a,
            b,
            source: json!({"a":a,"b":b}),
        };
        let lines = vec![
            line([0, 0, 0], [0, 150, 0]),
            line([0, 150, 0], [250, 150, 0]),
            line([250, 150, 0], [250, 300, 0]),
            line([250, 300, 0], [500, 300, 0]),
            line([500, 300, 0], [500, 450, 0]),
        ];
        let actual = step_chain(&lines, [0, 0, 0], 1, 3, 150, 250).unwrap();
        assert_eq!(actual.0, [500, 450, 0]);
        assert_eq!(actual.1.len(), 5);
        assert!(step_chain(&lines, [0, 0, 0], 1, 4, 150, 250).is_none());
        let path = |id: &str, pts: Vec<Point>, closed: bool| json!({"candidate_id":id,"nominal_source_path_xyz_mm":pts,"closed":closed,"source_lines":[{"actual_line_ref":id}]});
        let post = |id: &str, x: i64, y: i64| {
            path(
                id,
                vec![
                    [x - 20, y - 20, 0],
                    [x + 20, y - 20, 0],
                    [x + 20, y + 20, 0],
                    [x - 20, y + 20, 0],
                ],
                true,
            )
        };
        let mut rails = vec![
            path("a", vec![[0, -25, 0], [2000, -25, 0]], false),
            path("b", vec![[0, 25, 0], [2000, 25, 0]], false),
            path("c", vec![[1975, 0, 0], [1975, 1500, 0]], false),
            path("d", vec![[2025, 0, 0], [2025, 1500, 0]], false),
            post("p1", 0, 0),
            post("p2", 1000, 0),
            post("p3", 2000, 0),
            post("p4", 2000, 750),
            post("p5", 2000, 1500),
        ];
        let pair = paired_post_rails(&rails);
        assert_eq!(pair.len(), 1);
        assert_eq!(
            pair[0]["nominal_source_path_xyz_mm"],
            json!([[0, 0, 0], [2000, 0, 0], [2000, 1500, 0]])
        );
        assert_eq!(pair[0]["actual_max_post_station_spacing_mm"], 1000);
        let inventory = json!({"native_label_evidence":{"labels":[{"native_row":{"display_text":"下层栏杆投影；本屋面不上人","nominal_world_anchor_metres":[1.9,1.2,0.]}}]}});
        assert_eq!(
            annotated_guard(&inventory, &pair[0]).unwrap()["state"],
            "excluded_projection_or_non_accessible_source_role"
        );
        rails.pop();
        assert_eq!(paired_post_rails(&rails).len(), 1);
        assert_eq!(
            paired_post_rails(&rails)[0]["nominal_source_path_xyz_mm"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn return_recipe_uses_registered_source_spans_and_selected_platform() {
        // Reused source-family DTO shape; rotation demonstrates mapping source
        // cardinal axis to a common registered chart, without source dimensions.
        let candidate = json!({"source_relationship":"parallel_adjacent_equal_pitch_runs_with_shared_end_station","run_axis":1,
          "run_spans_mm":[[0,900],[0,900]],"cross_spans_mm":[[0,1000],[1100,2100]],
          "planning_parameters":{"observed_spacing_intervals":[3,3],"tread_depths_mm":[300,300],"clear_widths_mm":[1000,1000]},
          "platform_outline_candidates":[{"nominal_platform_region_xy_mm":[0,900,2100,1900],"actual_far_edge_continuous":true}]});
        let controls = SwitchbackControls {
            key: "return".into(),
            group: "floor".into(),
            platform_candidate_index: 0,
            first_ascending_flight_index: 0,
            source_intervals_interpreted_as_risers: true,
            lower_level_mm: 100,
            upper_level_mm: 1180,
            intermediate_level_mm: None,
            slab_vertical_thickness_mm: 150,
            finish_thickness_mm: 0,
            structure_material: "concrete".into(),
            finish_material: "concrete".into(),
            source_basis_note: "explicit nominal lower/upper and ascent".into(),
            nominal_registration: json!({"linear_matrix":[[0,-1],[1,0]],"translation_m":[10.,20.]}),
            nominal_rounding_tolerance_mm: 0.001,
        };
        let recipe = switchback_stair_recipe(&candidate, controls).unwrap();
        assert_eq!(
            recipe["occurrences"][0]["origin_mm"],
            json!([8100, 20000, 100])
        );
        assert_eq!(recipe["flights"][0]["direction"], "negative_x");
        assert_eq!(recipe["flights"][1]["direction"], "positive_x");
        assert_eq!(recipe["flights"][0]["rise_mm"], 540);
        assert_eq!(recipe["platform"]["size_xy_mm"], json!([1000, 2100]));
    }
    #[test]
    #[ignore = "requires actual frozen native carrier"]
    fn actual_source_parallel_marks_and_railing_to_typed_native_stair() {
        let native = PathBuf::from(std::env::var_os("TOMOAI_A5_NATIVE").expect("native"));
        let pin = std::env::var("TOMOAI_A5_NATIVE_SHA256").expect("pin");
        let root =
            PathBuf::from(std::env::var_os("TOMOAI_A5_STAIR_PROOF_OUT").expect("fresh proof path"));
        fs::create_dir(&root).unwrap();
        let source = root.join("source.dxf");
        let mut drawing=String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n");
        for name in ["0", "STAIR", "RAILING"] {
            drawing.push_str(&format!(
                "0\nLAYER\n2\n{name}\n70\n0\n62\n7\n6\nCONTINUOUS\n"
            ));
        }
        drawing.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
        let mut handle = 1;
        let mut line = |layer: &str, a: [i64; 2], b: [i64; 2]| {
            drawing.push_str(&format!("0\nLINE\n5\n{handle:x}\n8\n{layer}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",a[0],a[1],b[0],b[1]));
            handle += 1;
        };
        for y in [0, 300, 600, 900, 2100, 2400, 2700, 3000] {
            line("STAIR", [0, y], [1200, y]);
        }
        line("STAIR", [0, 900], [0, 2100]);
        line("STAIR", [1200, 900], [1200, 2100]);
        // Adjacent two-run morphology, not a confirmed switchback.
        for x in [4000, 5300] {
            for y in [0, 280, 560, 840] {
                line("STAIR", [x, y], [x + 1200, y]);
            }
        }
        line("RAILING", [8000, 0], [10500, 0]);
        line("RAILING", [10500, 0], [10500, 1700]);
        line("RAILING", [8000, 2500], [10000, 2500]);
        line("RAILING", [8000, 2600], [10000, 2600]);
        line("RAILING", [8000, 2500], [8000, 2600]);
        line("RAILING", [10000, 2500], [10000, 2600]);
        drawing.push_str("0\nENDSEC\n0\nEOF\n");
        fs::write(&source, &drawing).unwrap();
        let sha = crate::agent_loop::hash(drawing.as_bytes());
        let packet = crate::dxf_prepared_pages::prepare_local_dxf_source_pages(
            &source,
            &sha,
            &native,
            &pin,
            Some("mm"),
            &root.join("prepared"),
        )
        .unwrap();
        let inventory_out = root.join("inventory");
        let inv=crate::dxf_semantic_inventory::run_inventory_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":"generic-stairs","drawing":source,"source_sha256":sha,"native":native,"native_sha256":pin,"out":inventory_out,"unit_assumption":"mm","prepared_pages":packet["prepared"],"build_topology":false,"time_budget_seconds":120})).unwrap()).unwrap();
        assert_eq!(inv["all_native_pages_read"], true);
        let path = inventory_out.join("semantic-inventory.json");
        let inv_pin = crate::reference_runner::digest_file(&path, 512 * 1024 * 1024).unwrap();
        let review=run_source_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-stair-railing-request/1","source":{"source_id":"generic-stairs","drawing":source,"source_sha256":sha,"inventory":path,"inventory_sha256":inv_pin,"unit_assumption":"mm"},"native":native,"native_sha256":pin,"owner_region_xy_m":[-1.,-1.,12.,4.],"nominal_rounding_tolerance_mm":0.001})).unwrap()).unwrap();
        let scope = &review["scope_results"][0];
        assert_eq!(
            scope["stair_flight_candidates"].as_array().unwrap().len(),
            4
        );
        assert_eq!(
            scope["straight_stair_family_candidates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            scope["parallel_return_flight_candidates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            scope["railing_path_candidates"].as_array().unwrap().len(),
            2
        );
        fs::write(
            root.join("source-review.json"),
            serde_json::to_vec(&review).unwrap(),
        )
        .unwrap();
        let cand = &scope["straight_stair_family_candidates"][0];
        assert_eq!(
            cand["planning_parameters"],
            json!({"observed_spacing_intervals":[3,3],"tread_depths_mm":[300,300],"clear_width_mm":1200,"platform_length_mm":1200})
        );
        let controls = StraightStairControls {
            key: "stair".into(),
            group: "floor".into(),
            lower_level_mm: 0,
            upper_level_mm: 1080,
            intermediate_level_mm: Some(540),
            ascending_from_lower_axis_station: true,
            source_intervals_interpreted_as_risers: true,
            slab_vertical_thickness_mm: 150,
            finish_thickness_mm: 0,
            structure_material: "concrete".into(),
            finish_material: "concrete".into(),
            registered_origin_xy_mm: [0, 0],
            source_basis_note:
                "Generic source plan marks; explicit adjustable level and section controls".into(),
        };
        let recipe = straight_stair_recipe(cand, controls).unwrap();
        let input = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"stairs","evidence":{"kind":"explicit_concept"},"materials":[{"key":"concrete","rgb":[160,160,160]}],"prototypes":[],"instances":[],"stair_plate_families":[recipe]});
        let plan = crate::component_layout_analytic::prepare_analytic_component_layout(
            &serde_json::to_vec(&input).unwrap(),
        )
        .unwrap();
        let result = crate::reference_runner::run_agent_draft(
            &plan,
            &json!({"source_evidence":{"state":"explicit_concept","source_review":review}}),
            Path::new(&native),
            &pin,
            &root.join("native-stair"),
        )
        .unwrap();
        assert_eq!(result["actual_geometry_generated"], true);
        let rail = railing_recipe(
            &scope["railing_path_candidates"][0],
            RailControls {
                key: "rail".into(),
                group: "floor".into(),
                source_path_interpreted_as_centerline: true,
                registered_origin_mm: [8000, 0, 0],
                base_mm: 0,
                height_mm: 1100,
                max_post_spacing_mm: 1000,
                post_size_mm: 60,
                handrail_width_mm: 60,
                handrail_height_mm: 60,
                post_material: "steel".into(),
                handrail_material: "steel".into(),
                edge_role: "other_edge".into(),
                infill: json!({"kind":"none"}),
            },
        )
        .unwrap();
        assert_eq!(rail["path_xy_mm"], json!([[0, 0], [2500, 0], [2500, 1700]]));
        fs::write(
            root.join("rail-typed-recipe.json"),
            serde_json::to_vec(&rail).unwrap(),
        )
        .unwrap();
        assert_eq!(crate::agent_loop::hash(&fs::read(&source).unwrap()), sha);
    }
}
