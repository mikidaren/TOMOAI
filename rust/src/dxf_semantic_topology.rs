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
fn band_candidates(
    edges: &[Edge],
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
    for (i, a) in lines.iter().enumerate() {
        let mut gap = None;
        for b in &lines[i + 1..] {
            if a.axis != b.axis || a.z != b.z {
                break;
            }
            let d = b.offset - a.offset;
            if d <= 0. {
                continue;
            }
            if gap.is_some_and(|g| d > g) || d > (a.hi - a.lo) * 0.25 {
                break;
            }
            let lo = a.lo.max(b.lo);
            let hi = a.hi.min(b.hi);
            if hi <= lo || hi - lo < 0.5 * (a.hi - a.lo).min(b.hi - b.lo) || d > (hi - lo) * 0.25 {
                continue;
            }
            gap = Some(d);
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
            out.push(json!({"component_candidate_id":id(&refs,role),"semantic_candidates":role,
                "source_segment_references":refs,"geometry_basis":"nearest_parallel_overlapping_source_edges",
                "nominal_overlap_bounds_xy_m":bounds,"nominal_transverse_gap_m":d,"nominal_axis_deviation_m":a.deviation_m.max(b.deviation_m),"nominal_source_z_m":a.z,
                "boundary_ends_verified":false,"opening_relationship_verified":false,
                "candidate_only":true,"semantic_verified":false,"native_brep_generated":false}));
        }
    }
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
