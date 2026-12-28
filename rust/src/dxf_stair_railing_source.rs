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
            if cardinal(&line).is_some() {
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
    Ok(
        json!({"schema":"tomoai.dxf-stair-railing-source/1","source_sha256":inventory["source_sha256"],"scope_id":scope_id,
       "region_xy_m":region,"nominal_rounding_tolerance_mm":nominal_rounding_tolerance_mm,
       "actual_cardinal_stair_lines":stairs.len(),"actual_cardinal_railing_lines":rails.len(),
       "stair_flight_candidates":f.iter().map(|x|flight_json(x,&stairs)).collect::<Vec<_>>(),
       "straight_stair_family_candidates":landings(&f,&stairs),"parallel_return_flight_candidates":return_flights(&f,&stairs),"railing_path_candidates":rail_paths(&rails),"railing_strip_candidates":rail_strips(&rails),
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
        || !c.source_intervals_interpreted_as_risers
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
        if counts[i].checked_mul(pitches[i]) != Some(boxes[i][1][axis] - boxes[i][0][axis])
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
        flights.push(json!({"direction":dir,"origin_xy_mm":xy,"rise_mm":if stage==0{r1}else{total-r1},"riser_count":counts[i],"tread_depth_mm":pitches[i],"clear_width_mm":widths[i]}));
    }
    Ok(
        json!({"family_id":"switchback_stair_plate/1","key":c.key,"flights":flights,
      "platform":{"origin_xy_mm":[landing[0][0]-origin[0],landing[0][1]-origin[1]],"size_xy_mm":[landing[1][0]-landing[0][0],landing[1][1]-landing[0][1]]},
      "slab_vertical_thickness_mm":c.slab_vertical_thickness_mm,"finish_thickness_mm":c.finish_thickness_mm,"structure_material":c.structure_material,"finish_material":c.finish_material,
      "source_basis_note":c.source_basis_note,"occurrences":[{"key":c.key,"group":c.group,"origin_mm":[origin[0],origin[1],c.lower_level_mm]}]}),
    )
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
