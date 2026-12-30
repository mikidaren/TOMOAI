//! Source topology candidates. Never equate native LINE records with components.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct Edge {
    start: [f64; 3],
    end: [f64; 3],
    reference: Value,
}
type Key = [u64; 3];
fn key(p: [f64; 3]) -> Key {
    p.map(|v| if v == 0. { 0 } else { v.to_bits() })
}
fn id(refs: &[Value], role: &Value) -> String {
    let identity = refs
        .iter()
        .map(|r| {
            json!({
                "source_sha256":r["source_sha256"],"record":r["record"],
                "occurrence_path":r["occurrence_path"],"segment":r["segment"]
            })
        })
        .collect::<Vec<_>>();
    crate::agent_loop::hash(
        &serde_json::to_vec(&json!([identity, role])).expect("serializable source refs"),
    )
}
fn topology(
    edges: &[Edge],
    members: &[usize],
    adj: &BTreeMap<Key, Vec<usize>>,
) -> (String, Vec<[f64; 3]>) {
    let vertices = members
        .iter()
        .flat_map(|i| [key(edges[*i].start), key(edges[*i].end)])
        .collect::<BTreeSet<_>>();
    if vertices.iter().any(|v| adj[v].len() > 2) {
        return ("branching_connected_lines".into(), vec![]);
    }
    if !vertices.iter().all(|v| adj[v].len() == 2) || members.len() < 3 {
        return ("open_connected_lines".into(), vec![]);
    }
    let first = edges[members[0]].start;
    let mut current = edges[members[0]].end;
    let mut ring = vec![first, current];
    let mut used = BTreeSet::from([members[0]]);
    while current != first && used.len() < members.len() {
        let Some(&i) = adj[&key(current)].iter().find(|i| !used.contains(i)) else {
            break;
        };
        used.insert(i);
        let e = &edges[i];
        current = if e.start == current { e.end } else { e.start };
        if current != first {
            ring.push(current);
        }
    }
    if current != first || used.len() != members.len() || ring.iter().any(|p| p[2] != first[2]) {
        return ("nonplanar_or_unresolved_loop".into(), vec![]);
    }
    ("closed_planar_line_loop".into(), ring)
}
fn cardinal_rect(ring: &[[f64; 3]]) -> Option<[[f64; 2]; 2]> {
    if ring.len() < 4 {
        return None;
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in ring {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    if lo[0] >= hi[0] || lo[1] >= hi[1] {
        return None;
    }
    let mut sides = [0.; 4];
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let side = if a[0] == b[0] && a[0] == lo[0] {
            0
        } else if a[0] == b[0] && a[0] == hi[0] {
            1
        } else if a[1] == b[1] && a[1] == lo[1] {
            2
        } else if a[1] == b[1] && a[1] == hi[1] {
            3
        } else {
            return None;
        };
        sides[side] += (a[0] - b[0]).abs() + (a[1] - b[1]).abs();
    }
    let spans = [hi[1] - lo[1], hi[1] - lo[1], hi[0] - lo[0], hi[0] - lo[0]];
    sides
        .iter()
        .zip(spans)
        .all(|(a, b)| (*a - b).abs() <= 8. * f64::EPSILON * b)
        .then_some([lo, hi])
}
#[derive(Clone, Copy)]
struct AxisLine {
    edge: usize,
    axis: usize,
    offset: f64,
    lo: f64,
    hi: f64,
    z: f64,
    deviation_m: f64,
}
fn axis_line(e: &Edge, i: usize, tolerance: f64) -> Option<AxisLine> {
    if e.start[2] != e.end[2] {
        return None;
    }
    let axis = if (e.start[0] - e.end[0]).abs() <= tolerance
        && (e.start[1] - e.end[1]).abs() > (e.start[0] - e.end[0]).abs()
    {
        1
    } else if (e.start[1] - e.end[1]).abs() <= tolerance
        && (e.start[0] - e.end[0]).abs() > (e.start[1] - e.end[1]).abs()
    {
        0
    } else {
        return None;
    };
    let lo = e.start[axis].min(e.end[axis]);
    let hi = e.start[axis].max(e.end[axis]);
    (hi > lo).then_some(AxisLine {
        edge: i,
        axis,
        offset: (e.start[1 - axis] + e.end[1 - axis]) * 0.5,
        lo,
        hi,
        z: e.start[2],
        deviation_m: (e.start[1 - axis] - e.end[1 - axis]).abs(),
    })
}
// The native source coordinates can be many metres from the local origin.
// This only compensates arithmetic roundoff near an equal geometric bound,
// not the user-visible millimetre tolerance or a change in wall thickness.
fn band_roundoff(a: AxisLine, b: AxisLine, tolerance: f64) -> f64 {
    let scale = [a.offset, b.offset, a.lo, a.hi, b.lo, b.hi]
        .into_iter()
        .map(f64::abs)
        .fold(1., f64::max);
    let epsilon = 64. * f64::EPSILON * scale;
    if tolerance > 0. {
        epsilon.min(tolerance)
    } else {
        epsilon
    }
}
fn face_end(edges: &[Edge], face: AxisLine, low: bool) -> [f64; 3] {
    let e = &edges[face.edge];
    if (e.start[face.axis] < e.end[face.axis]) == low {
        e.start
    } else {
        e.end
    }
}
fn turn_edges(
    edges: &[Edge],
    adj: &BTreeMap<Key, Vec<usize>>,
    face: AxisLine,
    low: bool,
    tolerance: f64,
) -> Vec<AxisLine> {
    adj.get(&key(face_end(edges, face, low)))
        .into_iter()
        .flatten()
        .filter_map(|&i| axis_line(&edges[i], i, tolerance))
        .filter(|r| r.axis != face.axis && r.z == face.z)
        .collect()
}
fn turn_reach(
    edges: &[Edge],
    adj: &BTreeMap<Key, Vec<usize>>,
    face: AxisLine,
    tolerance: f64,
) -> f64 {
    [true, false]
        .into_iter()
        .flat_map(|low| turn_edges(edges, adj, face, low, tolerance))
        .map(|r| (r.lo - face.offset).abs().max((r.hi - face.offset).abs()))
        .fold(0., f64::max)
}
/// Two staggered, parallel physical source faces turn along their two actual
/// perpendicular continuations. The inner corner is material junction, not
/// a third invented face. Both continuations must carry positive common span
/// beyond the inner face, rather than simply a closing jamb across a gap.
fn wall_corner(
    edges: &[Edge],
    adj: &BTreeMap<Key, Vec<usize>>,
    a: AxisLine,
    b: AxisLine,
    low: bool,
    tolerance: f64,
    epsilon: f64,
) -> Option<(f64, Value)> {
    let endpoint = |line: AxisLine| if low { line.lo } else { line.hi };
    let (outer, inner) = if (endpoint(a) < endpoint(b)) == low {
        (a, b)
    } else {
        (b, a)
    };
    if (endpoint(outer) - endpoint(inner)).abs() <= epsilon {
        return None;
    }
    let direction = if inner.offset > outer.offset { 1. } else { -1. };
    let reach = |r: AxisLine| {
        if direction > 0. {
            r.hi - inner.offset
        } else {
            inner.offset - r.lo
        }
    };
    let covers_outer_to_inner = |r: AxisLine| {
        r.lo <= outer.offset.min(inner.offset) + epsilon
            && r.hi >= outer.offset.max(inner.offset) - epsilon
    };
    let mut evidence = Vec::new();
    for outer_turn in turn_edges(edges, adj, outer, low, tolerance) {
        for inner_turn in turn_edges(edges, adj, inner, low, tolerance) {
            if outer_turn.edge == inner_turn.edge
                || !covers_outer_to_inner(outer_turn)
                || reach(outer_turn).min(reach(inner_turn)) <= epsilon
            {
                continue;
            }
            let outer_end = face_end(edges, outer_turn, direction < 0.);
            let inner_end = face_end(edges, inner_turn, direction < 0.);
            // Require the actual finite return boundary, not two long
            // unrelated crossing lines that merely happen to be parallel.
            let ends = adj
                .get(&key(outer_end))
                .into_iter()
                .flatten()
                .filter(|&&i| {
                    let e = &edges[i];
                    (e.start == outer_end && e.end == inner_end)
                        || (e.end == outer_end && e.start == inner_end)
                })
                .copied()
                .collect::<Vec<_>>();
            let [end_edge] = ends.as_slice() else {
                continue;
            };
            evidence.push(json!({"end":if low{"lower"}else{"upper"},
                "source_outer_face":edges[outer.edge].reference,
                "source_inner_face":edges[inner.edge].reference,
                "actual_outer_turn":edges[outer_turn.edge].reference,
                "actual_inner_turn":edges[inner_turn.edge].reference,
                "actual_turn_end_boundary":edges[*end_edge].reference,
                "actual_outer_endpoint_m":face_end(edges,outer,low),
                "actual_inner_endpoint_m":face_end(edges,inner,low),
                "positive_common_turn_span_m":reach(outer_turn).min(reach(inner_turn))}));
        }
    }
    let [witness] = evidence.as_slice() else {
        return None;
    };
    Some((endpoint(outer), witness.clone()))
}
fn band_candidates(
    edges: &[Edge],
    adj: &BTreeMap<Key, Vec<usize>>,
    rectangular_edges: &BTreeSet<usize>,
    role: &Value,
    tolerance: f64,
) -> Vec<Value> {
    // Nearest positive transverse gap on either side, only where actual spans
    // overlap and form a slender band. This creates a review candidate, not a
    // thickness assumption or a repaired contour. Preserve competing partners.
    if role != &json!(["wall"]) && role != &json!(["beam"]) && role != &json!(["curtain_wall"]) {
        return vec![];
    }
    let mut lines = edges
        .iter()
        .enumerate()
        .filter(|(i, _)| !rectangular_edges.contains(i))
        .filter_map(|(i, e)| axis_line(e, i, tolerance))
        .collect::<Vec<_>>();
    lines.sort_by(|a, b| {
        a.axis
            .cmp(&b.axis)
            .then(a.z.total_cmp(&b.z))
            .then(a.offset.total_cmp(&b.offset))
    });
    let mut pairs = BTreeSet::new();
    let mut out = Vec::new();
    let is_wall = role == &json!(["wall"]);
    let mut existing = BTreeSet::new();
    let mut recovered = Vec::new();
    // Preserve every ordinary prior pair, including its existing incidence.
    // A recovered wall may use only formerly unpaired main faces; a closer
    // competing source edge still prevents a farther speculative match.
    for fallback in [false, true] {
        if fallback && !is_wall {
            break;
        }
        for (i, a) in lines.iter().enumerate() {
            if fallback && existing.contains(&a.edge) {
                continue;
            }
            let mut gap: Option<f64> = None;
            let source_turn_reach = if fallback {
                turn_reach(edges, adj, *a, tolerance)
            } else {
                0.
            };
            for b in &lines[i + 1..] {
                if a.axis != b.axis || a.z != b.z {
                    break;
                }
                let d = b.offset - a.offset;
                if d <= 0. {
                    continue;
                }
                let epsilon = if fallback {
                    band_roundoff(*a, *b, tolerance)
                } else {
                    0.
                };
                if gap.is_some_and(|g| d > g + epsilon)
                    || (d > (a.hi - a.lo) * 0.25 + epsilon
                        && (!fallback || d > source_turn_reach + epsilon))
                {
                    break;
                }
                let lo = a.lo.max(b.lo);
                let hi = a.hi.min(b.hi);
                let common = hi - lo;
                let half_shorter = 0.5 * (a.hi - a.lo).min(b.hi - b.lo);
                if hi <= lo || common + epsilon < half_shorter {
                    continue;
                }
                let old_slender =
                    d <= (a.hi - a.lo) * 0.25 && d <= common * 0.25 && common >= half_shorter;
                let nominal_slender =
                    d <= (a.hi - a.lo) * 0.25 + epsilon && d <= common * 0.25 + epsilon;
                let mut corners = Vec::new();
                let (mut closed_lo, mut closed_hi) = (lo, hi);
                // Existing admitted ordinary bands keep their former geometry and
                // identity. Only a newly evidenced borderline/short wall can add
                // the actual material at a uniquely supported source turn.
                if fallback && !old_slender {
                    for low_end in [true, false] {
                        if let Some((v, evidence)) =
                            wall_corner(edges, adj, *a, *b, low_end, tolerance, epsilon)
                        {
                            if low_end {
                                closed_lo = closed_lo.min(v);
                            } else {
                                closed_hi = closed_hi.max(v);
                            }
                            corners.push(evidence);
                        }
                    }
                }
                if !nominal_slender && corners.is_empty() {
                    continue;
                }
                gap = Some(gap.map_or(d, |g| g.min(d)));
                if fallback && (old_slender || existing.contains(&b.edge)) {
                    continue;
                }
                let pair = [a.edge.min(b.edge), a.edge.max(b.edge)];
                if !pairs.insert(pair) {
                    continue;
                }
                let refs = pair.map(|k| edges[k].reference.clone()).to_vec();
                let mut bounds = [[0.; 2]; 2];
                bounds[0][a.axis] = lo;
                bounds[1][a.axis] = hi;
                bounds[0][1 - a.axis] = a.offset;
                bounds[1][1 - a.axis] = b.offset;
                let mut candidate = json!({"component_candidate_id":id(&refs,role),"semantic_candidates":role,
                "source_segment_references":refs,"geometry_basis":"nearest_parallel_overlapping_source_edges",
                "nominal_overlap_bounds_xy_m":bounds,"nominal_transverse_gap_m":d,"nominal_axis_deviation_m":a.deviation_m.max(b.deviation_m),"nominal_source_z_m":a.z,
                "boundary_ends_verified":false,"opening_relationship_verified":false,
                "candidate_only":true,"semantic_verified":false,"native_brep_generated":false});
                if !corners.is_empty() {
                    let mut closed = bounds;
                    closed[0][a.axis] = closed_lo;
                    closed[1][a.axis] = closed_hi;
                    candidate["nominal_wall_corner_closed_bounds_xy_m"] = json!(closed);
                    candidate["actual_wall_corner_boundary_evidence"] = json!(corners);
                }
                if fallback {
                    recovered.push((pair, candidate));
                } else {
                    existing.extend(pair);
                    out.push(candidate);
                }
            }
        }
    }
    let mut incidence = BTreeMap::<usize, usize>::new();
    for (pair, _) in &recovered {
        for edge in pair {
            *incidence.entry(*edge).or_default() += 1;
        }
    }
    out.extend(recovered.into_iter().filter_map(|(pair, candidate)| {
        pair.iter()
            .all(|edge| incidence[edge] == 1)
            .then_some(candidate)
    }));
    out
}
fn wide_closed_outline(row: &Value, scope: Option<[f64; 4]>) -> Option<Value> {
    let wide = &row["wide_polyline_evidence"];
    if wide["raw_source"]["closed"] != true {
        return None;
    }
    let role = &row["semantic_candidates"];
    if role.as_array()?.len() != 1 {
        return None;
    }
    let segs = wide["world_centerline_metres"].as_array()?;
    if segs.len() < 3 || segs.len() != wide["raw_source"]["vertices"].as_array()?.len() {
        return None;
    }
    let mut ring = Vec::<[f64; 3]>::new();
    let mut refs = Vec::new();
    let mut last = None;
    for segment in segs {
        let c = &segment["curve"];
        if c["kind"] != "line" {
            return None;
        }
        let a = super::xyz(&c["start"])?;
        let b = super::xyz(&c["end"])?;
        if a == b
            || a[2] != b[2]
            || last.is_some_and(|p: [f64; 3]| p != a)
            || ring.first().is_some_and(|p| p[2] != a[2])
        {
            return None;
        }
        if scope.is_some_and(|q| {
            [a, b]
                .iter()
                .any(|p| p[0] < q[0] || p[0] > q[2] || p[1] < q[1] || p[1] > q[3])
        }) {
            return None;
        }
        ring.push(a);
        last = Some(b);
        let mut r = row["source_record_reference"].clone();
        r["segment"] = segment["segment"].clone();
        r["native_wide_evidence_receipt_sha256"] = r["native_record_receipt_sha256"].clone();
        refs.push(r);
    }
    if last != ring.first().copied() {
        return None;
    }
    let rect = cardinal_rect(&ring);
    Some(
        json!({"component_candidate_id":id(&refs,role),"semantic_candidates":role,
        "geometry_basis":"closed_drawn_centerline_profile","source_segment_references":refs,
        "nominal_outline_xyz_m":ring,"nominal_exact_cardinal_rectangle_xy_m":rect,
        "wide_outline_interpretation":{"basis":"actual_closed_drawn_centerline_as_nominal_profile","raw_source_constant_width":wide["raw_source"]["source_constant_width"],
            "pen_width_not_material_width":true,"native_boundary_geometry_verified":false,"candidate_only":true},
        "candidate_only":true,"semantic_verified":false,"native_brep_generated":false}),
    )
}
/// Native filled/face outlines are distinct read-only source witnesses, never strict import curves.
fn planar_face_outline(row: &Value, scope: Option<[f64; 4]>) -> Option<Value> {
    if row["native_disposition"] != "omitted" || row["semantic_candidates"].as_array()?.len() != 1 {
        return None;
    }
    let kind = row["source_record_reference"]["entity_kind"].as_str()?;
    let witness = match kind {
        "3DFACE"
            if row["face_outline_evidence"]["source_planar_convex_outline_candidate"] == true =>
        {
            &row["face_outline_evidence"]
        }
        "SOLID" if row["solid_fill_evidence"]["source_thickness"].as_f64() == Some(0.) => {
            &row["solid_fill_evidence"]
        }
        _ => return None,
    };
    let points = witness["world_outline_metres"].as_array()?;
    let segments = witness["outline_segments"].as_array()?;
    if points.len() < 3 || segments.len() != points.len() {
        return None;
    }
    let ring: Vec<[f64; 3]> = points
        .iter()
        .map(|v| {
            let p = [v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?];
            p.iter().all(|x| x.is_finite()).then_some(p)
        })
        .collect::<Option<_>>()?;
    if ring.iter().any(|p| p[2] != ring[0][2])
        || ring.iter().map(|p| key(*p)).collect::<BTreeSet<_>>().len() != ring.len()
    {
        return None;
    }
    if scope.is_some_and(|b| {
        ring.iter()
            .any(|p| p[0] < b[0] || p[0] > b[2] || p[1] < b[1] || p[1] > b[3])
    }) {
        return None;
    }
    let mut sign = 0.;
    let mut refs = Vec::new();
    for (i, segment) in segments.iter().enumerate() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let c = ring[(i + 2) % ring.len()];
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross == 0. || (sign != 0. && cross.signum() != sign) {
            return None;
        }
        sign = cross.signum();
        let curve = &segment["curve"];
        if curve["kind"] != "line"
            || super::xyz(&curve["start"])? != a
            || super::xyz(&curve["end"])? != b
        {
            return None;
        }
        let mut r = row["source_record_reference"].clone();
        r["segment"] = segment["segment"].clone();
        r["native_planar_outline_evidence_receipt_sha256"] =
            r["native_record_receipt_sha256"].clone();
        refs.push(r);
    }
    let role = &row["semantic_candidates"];
    let rect = cardinal_rect(&ring);
    Some(
        json!({"component_candidate_id":id(&refs,role),"semantic_candidates":role,
      "geometry_basis":"actual_native_source_planar_fill_outline_candidate","source_segment_references":refs,
      "nominal_outline_xyz_m":ring,"nominal_exact_cardinal_rectangle_xy_m":rect,
      "planar_outline_interpretation":{"source_entity_kind":kind,"native_strict_curve_import_admitted":false,"physical_component_boundary_verified":false,"candidate_only":true},
      "candidate_only":true,"semantic_verified":false,"native_brep_generated":false}),
    )
}
pub(super) fn group(records: &[Value], scope: Option<[f64; 4]>, axis_tolerance_m: f64) -> Value {
    let mut sets = BTreeMap::<String, (Value, Vec<Edge>)>::new();
    let mut nonline_refs = 0;
    let mut wide_closed = Vec::new();
    let mut planar_closed = Vec::new();
    for row in records {
        if let Some(c) = planar_face_outline(row, scope) {
            planar_closed.push(c);
        }
        if let Some(c) = wide_closed_outline(row, scope) {
            wide_closed.push(c);
        }
        if row["native_disposition"] != "accepted"
            || row["all_record_segments_seen"] != true
            || !row["semantic_candidates"]
                .as_array()
                .is_some_and(|c| !c.is_empty())
        {
            continue;
        }
        let refs = &row["source_record_reference"];
        let role = row["semantic_candidates"].clone();
        let k = json!([refs["layer"], refs["occurrence_path"], role]).to_string();
        let (_, edges) = sets.entry(k).or_insert_with(|| (role, vec![]));
        for segment in row["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let curve = &segment["curve"];
            let (Some(start), Some(end)) = (super::xyz(&curve["start"]), super::xyz(&curve["end"]))
            else {
                nonline_refs += 1;
                continue;
            };
            if scope.is_some_and(|b| {
                [start, end]
                    .iter()
                    .any(|p| p[0] < b[0] || p[0] > b[2] || p[1] < b[1] || p[1] > b[3])
            }) {
                continue;
            }
            if curve["kind"] != "line" || start == end {
                nonline_refs += 1;
                continue;
            }
            let mut reference = refs.clone();
            reference["segment"] = segment["segment"].clone();
            reference["native_curve_receipt_sha256"] =
                segment["native_curve_receipt_sha256"].clone();
            edges.push(Edge {
                start,
                end,
                reference,
            });
        }
    }
    let mut components = Vec::new();
    let mut bands = Vec::new();
    let mut covered = 0;
    for (_, (role, edges)) in sets {
        let mut adj = BTreeMap::<Key, Vec<usize>>::new();
        for (i, e) in edges.iter().enumerate() {
            for p in [e.start, e.end] {
                adj.entry(key(p)).or_default().push(i);
            }
        }
        let mut seen = BTreeSet::new();
        let mut rectangular_edges = BTreeSet::new();
        for i in 0..edges.len() {
            if seen.contains(&i) {
                continue;
            }
            let mut stack = vec![i];
            let mut members = Vec::new();
            while let Some(j) = stack.pop() {
                if !seen.insert(j) {
                    continue;
                }
                members.push(j);
                for p in [edges[j].start, edges[j].end] {
                    stack.extend(adj[&key(p)].iter().copied().filter(|k| !seen.contains(k)));
                }
            }
            members.sort_unstable();
            covered += members.len();
            let (state, ring) = topology(&edges, &members, &adj);
            let rect = cardinal_rect(&ring);
            if rect.is_some() {
                rectangular_edges.extend(members.iter().copied())
            }
            let refs = members
                .iter()
                .map(|i| edges[*i].reference.clone())
                .collect::<Vec<_>>();
            components.push(json!({"component_candidate_id":id(&refs,&role),"semantic_candidates":role,
                "geometry_basis":state,"source_segment_references":refs,"nominal_outline_xyz_m":ring,
                "nominal_exact_cardinal_rectangle_xy_m":rect,
                "candidate_only":true,"semantic_verified":false,"native_brep_generated":false}));
        }
        bands.extend(band_candidates(
            &edges,
            &adj,
            &rectangular_edges,
            &role,
            axis_tolerance_m,
        ));
    }
    let wide_count = wide_closed.len();
    components.extend(wide_closed);
    let planar_count = planar_closed.len();
    components.extend(planar_closed);
    json!({"schema":"tomoai.dxf-source-component-candidates/1","actual_closed_drawn_centerline_candidates":wide_count,"actual_planar_face_outline_candidates":planar_count,"grouping":"actual exact shared endpoints within same native layer and occurrence path; distinct parallel-band candidates may overlap; neither is a final component count","connected_line_candidates":components,"parallel_band_candidates":bands,"classified_line_segments_grouped":covered,"nonline_segments_pending_grouping":nonline_refs,"measurement_verified":false,"geometry_written":false})
}

/// Resolve actual parallel edges using widths observed in a registered structural
/// dimension drawing. Different authored layers may describe opposite faces of
/// the same member. A shared long source edge can support different disjoint spans.
pub(super) fn observed_width_beam_bands(
    records: &[Value],
    scope: [f64; 4],
    tolerance: f64,
    widths: &BTreeMap<i64, Value>,
) -> Vec<Value> {
    if widths.is_empty() {
        return vec![];
    }
    let mut edges = Vec::<Edge>::new();
    for row in records {
        let authored_dashed_beam_edge = row["source_record_reference"]["layer"]
            .as_str()
            .is_some_and(|l| {
                let n = l
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_ascii_uppercase();
                n.contains("BEAMDASH") || n.contains("DASHBEAM")
            });
        if (row["semantic_candidates"] != json!(["beam"]) && !authored_dashed_beam_edge)
            || row["native_disposition"] != "accepted"
            || row["all_record_segments_seen"] != true
        {
            continue;
        }
        for seg in row["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let c = &seg["curve"];
            if c["kind"] != "line" {
                continue;
            }
            let (Some(a), Some(b)) = (super::xyz(&c["start"]), super::xyz(&c["end"])) else {
                continue;
            };
            if [a, b]
                .iter()
                .any(|p| p[0] < scope[0] || p[0] > scope[2] || p[1] < scope[1] || p[1] > scope[3])
            {
                continue;
            }
            let mut reference = row["source_record_reference"].clone();
            reference["segment"] = seg["segment"].clone();
            reference["native_curve_receipt_sha256"] = seg["native_curve_receipt_sha256"].clone();
            edges.push(Edge {
                start: a,
                end: b,
                reference,
            });
        }
    }
    let mut lines = edges
        .iter()
        .enumerate()
        .filter_map(|(i, e)| axis_line(e, i, tolerance))
        .collect::<Vec<_>>();
    lines.sort_by(|a, b| a.axis.cmp(&b.axis).then(a.offset.total_cmp(&b.offset)));
    let max_width = *widths.keys().max().unwrap() as f64 * 0.001;
    let mut pairs = Vec::new();
    for (i, a) in lines.iter().enumerate() {
        for b in &lines[i + 1..] {
            if a.axis != b.axis || b.offset - a.offset > max_width + 2. * tolerance {
                break;
            }
            if (a.z - b.z).abs() > tolerance
                || edges[a.edge].reference["occurrence_path"]
                    != edges[b.edge].reference["occurrence_path"]
            {
                continue;
            }
            let d = b.offset - a.offset;
            let matching = widths
                .iter()
                .filter(|(w, _)| (d - **w as f64 * 0.001).abs() <= 2. * tolerance + 1e-9)
                .collect::<Vec<_>>();
            if matching.len() != 1 {
                continue;
            }
            let lo = a.lo.max(b.lo);
            let hi = a.hi.min(b.hi);
            if hi - lo <= tolerance {
                continue;
            }
            pairs.push((*a, *b, lo, hi, *matching[0].0, matching[0].1));
        }
    }
    // The same actual drawn edge may continue on the other side of an intervening
    // joint. Do not reject disjoint overlaps or select among overlapping alternatives.
    let mut out = Vec::new();
    for (i, (a, b, lo, hi, width, source_width)) in pairs.iter().enumerate() {
        if pairs.iter().enumerate().any(|(j, (c, d, cl, ch, _, _))| {
            i != j
                && [a.edge, b.edge]
                    .iter()
                    .any(|x| [*&c.edge, *&d.edge].contains(x))
                && lo.max(*cl) + tolerance < hi.min(*ch)
        }) {
            continue;
        }
        let mut order = [a.edge, b.edge];
        order.sort_unstable();
        let refs = order.map(|k| edges[k].reference.clone()).to_vec();
        let mut bounds = [[0.; 2]; 2];
        bounds[0][a.axis] = *lo;
        bounds[1][a.axis] = *hi;
        bounds[0][1 - a.axis] = a.offset;
        bounds[1][1 - a.axis] = b.offset;
        out.push(json!({"component_candidate_id":id(&refs,&json!(["beam"])),"semantic_candidates":["beam"],"source_segment_references":refs,
             "geometry_basis":"observed_width_parallel_source_edges","nominal_overlap_bounds_xy_m":bounds,"nominal_transverse_gap_m":b.offset-a.offset,"nominal_source_z_m":a.z,
             "source_width_evidence":source_width,"source_width_mm":width,"source_span_pair_unambiguous":true,"boundary_ends_verified":false,"candidate_only":true,"semantic_verified":false,"native_brep_generated":false}));
    }
    out
}

#[cfg(test)]
mod actual_wall_turn_tests {
    use super::*;
    fn edge(n: usize, a: [f64; 2], b: [f64; 2]) -> Edge {
        Edge {
            start: [a[0], a[1], 0.],
            end: [b[0], b[1], 0.],
            reference: json!({"record":n,"segment":0,"layer":"wall","occurrence_path":[]}),
        }
    }
    fn adjacency(edges: &[Edge]) -> BTreeMap<Key, Vec<usize>> {
        let mut adj = BTreeMap::<Key, Vec<usize>>::new();
        for (i, e) in edges.iter().enumerate() {
            for p in [e.start, e.end] {
                adj.entry(key(p)).or_default().push(i);
            }
        }
        adj
    }
    fn is_pair(row: &Value, a: usize, b: usize) -> bool {
        let r = row["source_segment_references"].as_array().unwrap();
        r.len() == 2 && r.iter().any(|v| v["record"] == a) && r.iter().any(|v| v["record"] == b)
    }
    #[test]
    fn source_wall_equal_slender_bound_survives_coordinate_roundoff() {
        // Decimal geometry at a translated source chart. Binary subtraction
        // can put the equal quarter-ratio on either side of the threshold.
        let edges = [
            edge(0, [400., 10.], [400., 10.4]),
            edge(1, [400.1, 10.], [400.1, 10.4]),
        ];
        assert!(band_candidates(
            &edges,
            &adjacency(&edges),
            &BTreeSet::new(),
            &json!(["wall"]),
            0.001
        )
        .iter()
        .any(|r| is_pair(r, 0, 1)));
    }
    #[test]
    fn actual_short_wall_turn_closes_only_source_supported_corner() {
        let mut edges = vec![
            edge(0, [1., 0.], [1., 0.6]),
            edge(1, [1.18, 0.1], [1.18, 0.6]),
        ];
        assert!(band_candidates(
            &edges,
            &adjacency(&edges),
            &BTreeSet::new(),
            &json!(["wall"]),
            0.001
        )
        .is_empty());
        // Genuine corresponding outer/inner return wall faces, both with
        // positive common continuation beyond the inner face.
        edges.extend([
            edge(2, [1., 0.], [1.8, 0.]),
            edge(3, [1.18, 0.1], [1.8, 0.1]),
            edge(4, [1.8, 0.], [1.8, 0.1]),
        ]);
        let candidates = band_candidates(
            &edges,
            &adjacency(&edges),
            &BTreeSet::new(),
            &json!(["wall"]),
            0.001,
        );
        let wall = candidates
            .iter()
            .find(|r| is_pair(r, 0, 1))
            .expect("actual continuous short return wall");
        assert_eq!(
            wall["nominal_overlap_bounds_xy_m"],
            json!([[1., 0.1], [1.18, 0.6]])
        );
        assert_eq!(
            wall["nominal_wall_corner_closed_bounds_xy_m"],
            json!([[1., 0.], [1.18, 0.6]])
        );
        assert_eq!(
            wall["actual_wall_corner_boundary_evidence"][0]["actual_outer_turn"]["record"],
            2
        );
        assert_eq!(
            wall["actual_wall_corner_boundary_evidence"][0]["actual_inner_turn"]["record"],
            3
        );
        // A perpendicular closing jamb alone has no positive turn continuation.
        edges[2] = edge(2, [1., 0.], [1.18, 0.]);
        assert!(!band_candidates(
            &edges,
            &adjacency(&edges),
            &BTreeSet::new(),
            &json!(["wall"]),
            0.001
        )
        .iter()
        .any(|r| is_pair(r, 0, 1)));
    }
    #[test]
    #[ignore = "retained actual scope line references and selected prepared curve pages, no source parse"]
    fn actual_retained_wall_turn_source_band() {
        use std::{fs, path::PathBuf};
        let scope = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_WALL_TURN_SCOPE").unwrap());
        let pages = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_WALL_TURN_PAGES").unwrap());
        let first = std::env::var("TOMOAI_ACTUAL_WALL_TURN_FACE_A").unwrap();
        let second = std::env::var("TOMOAI_ACTUAL_WALL_TURN_FACE_B").unwrap();
        let read =
            |p: &std::path::Path| serde_json::from_slice::<Value>(&fs::read(p).unwrap()).unwrap();
        let d = read(&scope);
        let all = d["connected_line_candidates"].as_array().unwrap();
        let identity = |r: &Value| json!([r["layer"], r["occurrence_path"]]).to_string();
        let wanted = all
            .iter()
            .flat_map(|c| c["source_segment_references"].as_array().unwrap())
            .find(|r| r["handle"] == first)
            .map(identity)
            .unwrap();
        let index = read(&pages.join("index.json"));
        let index = index["geometry_pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["sha256"].as_str().unwrap().to_owned(),
                    r["relative_path"].as_str().unwrap().to_owned(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let mut refs = BTreeMap::<(u64, u64), Value>::new();
        let mut rectangle_refs = BTreeSet::new();
        for c in all {
            if c["semantic_candidates"] != json!(["wall"]) {
                continue;
            }
            for r in c["source_segment_references"].as_array().unwrap() {
                if identity(r) != wanted {
                    continue;
                }
                let k = (
                    r["record"].as_u64().unwrap(),
                    r["segment"].as_u64().unwrap(),
                );
                refs.insert(k, r.clone());
                if c["nominal_exact_cardinal_rectangle_xy_m"].is_array() {
                    rectangle_refs.insert(k);
                }
            }
        }
        let mut curves = BTreeMap::<String, Value>::new();
        let mut edges = Vec::new();
        let mut rectangles = BTreeSet::new();
        for (k, r) in refs {
            let pin = r["native_curve_receipt_sha256"].as_str().unwrap();
            let payload = curves.entry(pin.to_owned()).or_insert_with(|| {
                let bytes = fs::read(pages.join(&index[pin])).unwrap();
                assert_eq!(crate::agent_loop::hash(&bytes), pin);
                serde_json::from_slice(&bytes).unwrap()
            });
            let row = payload["report"]["curves"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["source_record"] == k.0 && v["segment"] == k.1)
                .unwrap();
            let c = &row["curve"];
            if c["kind"] == "line" {
                if rectangle_refs.contains(&k) {
                    rectangles.insert(edges.len());
                }
                edges.push(Edge {
                    start: super::super::xyz(&c["start"]).unwrap(),
                    end: super::super::xyz(&c["end"]).unwrap(),
                    reference: r,
                });
            }
        }
        let candidates = band_candidates(
            &edges,
            &adjacency(&edges),
            &rectangles,
            &json!(["wall"]),
            0.0005,
        );
        let wall = candidates
            .iter()
            .find(|r| {
                let rs = r["source_segment_references"].as_array().unwrap();
                rs.iter().any(|v| v["handle"] == first) && rs.iter().any(|v| v["handle"] == second)
            })
            .expect("actual previously missing wall face pair");
        let witnesses = wall["actual_wall_corner_boundary_evidence"]
            .as_array()
            .unwrap();
        assert!(!witnesses.is_empty());
        assert_ne!(
            wall["nominal_overlap_bounds_xy_m"],
            wall["nominal_wall_corner_closed_bounds_xy_m"]
        );
        assert!(wall["nominal_transverse_gap_m"]
            .as_f64()
            .is_some_and(|v| v > 0.));
        eprintln!("actual retained wall candidate restored: {} corner witnesses, {} selected native curve pages, source pair width {:.9}m",witnesses.len(),curves.len(),wall["nominal_transverse_gap_m"].as_f64().unwrap());
    }
}
#[cfg(test)]
mod dashed_beam_tests {
    use super::*;
    #[test]
    fn dashed_beam_uses_actual_pair_and_observed_section_width_only() {
        let edge = |layer: &str, y: f64, id: u32| json!({"semantic_candidates":[],"native_disposition":"accepted","all_record_segments_seen":true,"source_record_reference":{"layer":layer,"record":id,"occurrence_path":[]},"actual_native_segments":[{"segment":0,"native_curve_receipt_sha256":format!("curve-{id}"),"curve":{"kind":"line","start":{"x":0.,"y":y,"z":0.},"end":{"x":4.,"y":y,"z":0.}}}]});
        let rows = vec![
            edge("S-BEAM-DASH", 1., 1),
            edge("S-DASH-BEAM", 1.3, 2),
            edge("ANNOTATION-DASH", 1.6, 3),
        ];
        let widths = BTreeMap::from([(300, json!({"source":"observed_section"}))]);
        let bands = observed_width_beam_bands(&rows, [0., 0., 5., 4.], 0.001, &widths);
        assert_eq!(bands.len(), 1);
        assert_eq!(bands[0]["source_width_mm"], 300);
        assert_eq!(
            bands[0]["source_segment_references"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(bands[0]["source_segment_references"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["record"] == 1 || r["record"] == 2));
        assert!(
            observed_width_beam_bands(&rows, [0., 0., 5., 4.], 0.001, &BTreeMap::new()).is_empty()
        );
    }
}
