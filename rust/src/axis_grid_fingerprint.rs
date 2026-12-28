//! Advisory, label-independent fingerprints of decoded native straight source lines.
//! Does not decode proprietary axis objects or assert a physical datum/scale.
use serde_json::{json, Value};
use std::f64::consts::PI;

type P = [f64; 2];
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn perp(a: P) -> P {
    [-a[1], a[0]]
}
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn norm(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn world(row: &Value, p: &Value) -> Option<P> {
    let mut q = serde_json::from_value::<[f64; 3]>(p.clone()).ok()?;
    for f in row["insert_factors"].as_array()?.iter().rev() {
        let m = serde_json::from_value::<[[f64; 4]; 3]>(f["local_to_parent"].clone()).ok()?;
        q = m.map(|r| r[0] * q[0] + r[1] * q[1] + r[2] * q[2] + r[3]);
    }
    q.iter().all(|x| x.is_finite()).then_some([q[0], q[1]])
}
#[derive(Clone)]
struct Line {
    a: P,
    b: P,
    reference: Value,
}
#[derive(Clone)]
struct Axis {
    offset: f64,
    refs: Vec<Value>,
}
#[derive(Clone)]
struct Family {
    normal: P,
    axes: Vec<Axis>,
    tol: f64,
    segment_count: usize,
}
fn family_data(observation: &Value) -> (Vec<Family>, usize, usize) {
    let mut lines = Vec::new();
    let mut skipped = 0usize;
    for (i, row) in observation["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let c = &row["source_local_curve"];
        if c["kind"] != "line" {
            skipped += 1;
            continue;
        }
        let (Some(a), Some(b)) = (world(row, &c["start"]), world(row, &c["end"])) else {
            skipped += 1;
            continue;
        };
        lines.push(Line{a,b,reference:json!({"row_index":i+1,"source_handle_path_hex":row["source_handle_path_hex"],"raw_start_xy":a,"raw_end_xy":b})});
    }
    families_from_lines(lines, skipped)
}
fn families_from_lines(lines: Vec<Line>, mut skipped: usize) -> (Vec<Family>, usize, usize) {
    let mut bins: Vec<(P, Vec<Line>)> = vec![];
    let mut decoded = 0;
    for line in lines {
        let v = sub(line.b, line.a);
        let l = norm(v);
        if !l.is_finite() || l <= 0. {
            skipped += 1;
            continue;
        }
        let angle = v[1].atan2(v[0]).rem_euclid(PI);
        let d = [angle.cos(), angle.sin()];
        decoded += 1;
        if let Some((_, rows)) = bins
            .iter_mut()
            .find(|(u, _)| dot(*u, d).abs() >= 0.99999999995)
        {
            rows.push(line)
        } else {
            bins.push((d, vec![line]))
        }
    }
    let mut families = vec![];
    for (d, lines) in bins {
        if lines.len() < 2 {
            continue;
        }
        let n = perp(d);
        let max_abs = lines
            .iter()
            .flat_map(|l| l.a.into_iter().chain(l.b))
            .map(f64::abs)
            .fold(1.0, f64::max);
        let max_len = lines
            .iter()
            .map(|l| norm(sub(l.b, l.a)))
            .fold(1.0, f64::max);
        let tol = (128. * f64::EPSILON * max_abs).max(1e-9 * max_len);
        let mut offsets = lines
            .iter()
            .map(|l| ((dot(n, l.a) + dot(n, l.b)) / 2., l.reference.clone()))
            .collect::<Vec<_>>();
        offsets.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut axes: Vec<Axis> = vec![];
        for (o, r) in offsets {
            if let Some(last) = axes.last_mut().filter(|x| (x.offset - o).abs() <= tol) {
                if last.refs.len() < 3 {
                    last.refs.push(r);
                }
            } else {
                axes.push(Axis {
                    offset: o,
                    refs: vec![r],
                });
            }
        }
        if axes.len() >= 2 {
            families.push(Family {
                normal: n,
                axes,
                tol,
                segment_count: lines.len(),
            });
        }
    }
    families.sort_by(|a, b| {
        b.axes
            .len()
            .cmp(&a.axes.len())
            .then_with(|| b.segment_count.cmp(&a.segment_count))
    });
    families.truncate(8);
    (families, decoded, skipped)
}
fn gaps(f: &Family) -> Vec<f64> {
    f.axes
        .windows(2)
        .map(|w| w[1].offset - w[0].offset)
        .collect()
}
fn summary(f: &Family) -> Value {
    json!({"normal_xy":f.normal,"axis_direction_mod_180_degrees": (f.normal[1].atan2(f.normal[0]).to_degrees()-90.).rem_euclid(180.),"decoded_segment_count":f.segment_count,"distinct_parallel_line_offsets":f.axes.len(),"ordered_gap_sequence_source_units":gaps(f),"source_arithmetic_tolerance":f.tol,"axis_examples":f.axes.iter().take(24).map(|a|json!({"normal_offset_source_units":a.offset,"actual_source_line_examples":a.refs})).collect::<Vec<_>>()})
}
#[derive(Clone, Copy)]
struct Match {
    a: usize,
    b: usize,
    sign: f64,
    scale: f64,
    shift: f64,
    residual: f64,
    count: usize,
}
fn matches(a: &[Family], b: &[Family]) -> Vec<Match> {
    let mut out = vec![];
    for (i, x) in a.iter().enumerate() {
        let gx = gaps(x);
        if gx.len() < 2 {
            continue;
        }
        for (j, y) in b.iter().enumerate() {
            let gy = gaps(y);
            if gx.len() != gy.len() {
                continue;
            }
            for sign in [1., -1.] {
                let target = if sign > 0. {
                    gy.clone()
                } else {
                    gy.iter().rev().copied().collect()
                };
                let scale = target.iter().sum::<f64>() / gx.iter().sum::<f64>();
                if !scale.is_finite() || scale <= 0. {
                    continue;
                }
                let residual = gx
                    .iter()
                    .zip(&target)
                    .map(|(a, b)| (scale * a - b).abs())
                    .fold(0., f64::max);
                let tol =
                    (scale * x.tol + y.tol).max(1e-9 * target.iter().copied().fold(1., f64::max));
                if residual > tol {
                    continue;
                }
                let edge = if sign > 0. {
                    y.axes[0].offset
                } else {
                    y.axes.last().unwrap().offset
                };
                let shift = edge - sign * scale * x.axes[0].offset;
                out.push(Match {
                    a: i,
                    b: j,
                    sign,
                    scale,
                    shift,
                    residual,
                    count: x.axes.len(),
                });
            }
        }
    }
    out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.residual.total_cmp(&b.residual))
    });
    out
}
fn msummary(m: &Match) -> Value {
    json!({"first_family_index":m.a+1,"second_family_index":m.b+1,"ordered_direction":if m.sign>0.{"forward"}else{"reversed"},"raw_source_similarity_scale":m.scale,"second_normal_translation_source_units":m.shift,"matched_parallel_offsets":m.count,"max_gap_residual_source_units":m.residual,"tangent_translation_known":false})
}
fn mul(r: [[f64; 2]; 2], p: P) -> P {
    [dot(r[0], p), dot(r[1], p)]
}
/// Normal constraints are paired across two distinct orthogonal families.
/// Reflection is explicit and never silently turned into a rotation.
fn intersection_cue(a: &Family, ai: usize, b: &Family, bi: usize) -> Value {
    let u = a.normal;
    let v = b.normal;
    let p = a.axes[ai].offset;
    let q = b.axes[bi].offset;
    let den = u[0] * v[1] - u[1] * v[0];
    let xy = [(p * v[1] - q * u[1]) / den, (u[0] * q - v[0] * p) / den];
    let contains = |f: &Family, i: usize| {
        f.axes[i].refs.iter().any(|r| {
            let Ok(x) = serde_json::from_value::<P>(r["raw_start_xy"].clone()) else {
                return false;
            };
            let Ok(y) = serde_json::from_value::<P>(r["raw_end_xy"].clone()) else {
                return false;
            };
            let z = sub(y, x);
            let l = norm(z);
            if l == 0. {
                return false;
            }
            let w = sub(xy, x);
            let run = dot(w, z) / l;
            run >= -f.tol && run <= l + f.tol && (w[0] * z[1] - w[1] * z[0]).abs() / l <= f.tol
        })
    };
    json!({"source_xy":xy,"actual_line_examples":[a.axes[ai].refs,b.axes[bi].refs],"observed_segments_both_reach_intersection":contains(a,ai)&&contains(b,bi),"physical_axis_identity_verified":false})
}
fn full(a: &[Family], b: &[Family], m: &[Match]) -> Vec<Value> {
    let mut out = vec![];
    for (i, p) in m.iter().enumerate() {
        for q in m.iter().skip(i + 1) {
            if p.a == q.a || p.b == q.b || ((p.scale - q.scale).abs() > 1e-8 * p.scale.max(q.scale))
            {
                continue;
            }
            let n = a[p.a].normal;
            let u = a[q.a].normal;
            let t = b[p.b].normal;
            let v = b[q.b].normal;
            if dot(n, u).abs() > 1e-5 || dot(t, v).abs() > 1e-5 {
                continue;
            }
            let w = [p.sign * t[0], p.sign * t[1]];
            let np = perp(n);
            let wp = perp(w);
            for det in [1., -1.] {
                let r = [
                    [
                        w[0] * n[0] + det * wp[0] * np[0],
                        w[0] * n[1] + det * wp[0] * np[1],
                    ],
                    [
                        w[1] * n[0] + det * wp[1] * np[0],
                        w[1] * n[1] + det * wp[1] * np[1],
                    ],
                ];
                let ru = mul(r, u);
                if norm(sub(ru, [q.sign * v[0], q.sign * v[1]])) > 1e-5 {
                    continue;
                }
                let den = t[0] * v[1] - t[1] * v[0];
                let tx = (p.shift * v[1] - q.shift * t[1]) / den;
                let ty = (t[0] * q.shift - v[0] * p.shift) / den;
                if ![tx, ty].iter().all(|x| x.is_finite()) {
                    continue;
                }
                let bi = if p.sign > 0. {
                    0
                } else {
                    b[p.b].axes.len() - 1
                };
                let bj = if q.sign > 0. {
                    0
                } else {
                    b[q.b].axes.len() - 1
                };
                let bi2 = if p.sign > 0. { 1 } else { bi - 1 };
                let value = json!({"first_grid_intersection_candidate":intersection_cue(&a[p.a],0,&a[q.a],0),"second_grid_intersection_candidate":intersection_cue(&b[p.b],bi,&b[q.b],bj),"first_grid_second_landmark_candidate":intersection_cue(&a[p.a],1,&a[q.a],0),"second_grid_second_landmark_candidate":intersection_cue(&b[p.b],bi2,&b[q.b],bj),"family_matches":[msummary(p),msummary(q)],"raw_source_similarity_scale":p.scale,"linear_orthogonal_matrix":r,"translation_source_units":[tx,ty],"reflection_candidate":det<0.,"rotation_degrees_if_not_reflected":(det>0.).then_some(r[1][0].atan2(r[0][0]).to_degrees()),"two_nonparallel_family_constraints":true,"physical_registration_verified":false});
                if out.len() < 32 {
                    out.push(value);
                }
            }
        }
    }
    out
}
fn same_source(a: &Value, b: &Value) -> bool {
    a["schema"] == "tomoai.cad-region-evidence/1"
        && b["schema"] == a["schema"]
        && a["kind"] == "source_evidence"
        && b["kind"] == a["kind"]
        && a["evidence_kind"] == "curves"
        && b["evidence_kind"] == a["evidence_kind"]
        && a["source_sha256"].is_string()
        && a["source_sha256"] == b["source_sha256"]
}
/// Host supplies actual same-source, selected native source-curves observations.
/// Use as candidate evidence only; partial single family cannot register two dimensions.
pub(crate) fn compare_axis_grid_fingerprints(a: &Value, b: &Value) -> Value {
    if !same_source(a, b) {
        return json!({"state":"same_source_curve_observations_required","automatic_selection":false});
    }
    let (af, al, askip) = family_data(a);
    let (bf, bl, bskip) = family_data(b);
    let m = matches(&af, &bf);
    let f = full(&af, &bf, &m);
    json!({"schema":"tomoai.axis-grid-fingerprint-candidates/1","state":if !f.is_empty(){"two_family_similarity_candidates"}else if !m.is_empty(){"one_family_partial_alignment_candidates"}else{"no_matching_returned_axis_family"},"source_sha256":a["source_sha256"],"source_pages_complete":[a["offset"]==0&&a["next_offset"].is_null()&&a["omitted_unsupported_leaves"]==0&&a["omitted_insert_branches"]==0,b["offset"]==0&&b["next_offset"].is_null()&&b["omitted_unsupported_leaves"]==0&&b["omitted_insert_branches"]==0],"actual_straight_line_counts":[al,bl],"nonline_or_unusable_rows":[askip,bskip],"first_families":af.iter().map(summary).collect::<Vec<_>>(),"second_families":bf.iter().map(summary).collect::<Vec<_>>(),"family_match_count":m.len(),"family_match_candidates":m.iter().take(16).map(msummary).collect::<Vec<_>>(),"two_family_candidates":f,"automatic_selection":false,"physical_axis_labels_verified":false,"physical_registration_verified":false,"physical_scale_verified":false,"advisory_only":true})
}

/** Cross-file comparison of separately native-decoded DXF straight lines, in
 * each file's explicitly resolved nominal metres. The original provenance
 * stays a DXF record reference, not a DWG handle path. */
pub(crate) fn compare_normalized_dxf_axes(a: &[Value], b: &[Value]) -> Value {
    let families = |rows: &[Value]| {
        let lines=rows.iter().filter_map(|r|{
           let a: P=serde_json::from_value(r["start_xy_m"].clone()).ok()?;
           let b: P=serde_json::from_value(r["end_xy_m"].clone()).ok()?;
           Some(Line{a,b,reference:json!({"source_record_reference":r["source_record_reference"],"raw_start_xy":a,"raw_end_xy":b})})
       }).collect::<Vec<_>>();
        let missing = rows.len() - lines.len();
        families_from_lines(lines, missing)
    };
    let (af, al, askip) = families(a);
    let (bf, bl, bskip) = families(b);
    let m = matches(&af, &bf);
    let candidates = full(&af, &bf, &m);
    let mut out = json!({"schema":"tomoai.cross-dxf-axis-grid-candidates/1","coordinates":"native_normalized_metres_per_individually_resolved_source","actual_straight_line_counts":[al,bl],"unusable_line_counts":[askip,bskip],"first_families":af.iter().map(summary).collect::<Vec<_>>(),"second_families":bf.iter().map(summary).collect::<Vec<_>>(),"state":if !candidates.is_empty(){"two_family_similarity_candidates"}else if !m.is_empty(){"one_family_partial_alignment_candidates"}else{"no_matching_returned_axis_family"},"family_match_candidates":m.iter().take(16).map(msummary).collect::<Vec<_>>(),"two_family_candidates":candidates,"owner_confirmation_required":true,"automatic_selection":false,"physical_registration_verified":false,"measurement_verified":false});
    fn label(v: &mut Value) {
        match v {
            Value::Object(m) => {
                for (old, new) in [
                    ("raw_start_xy", "start_xy_m"),
                    ("raw_end_xy", "end_xy_m"),
                    (
                        "raw_source_similarity_scale",
                        "nominal_coordinate_similarity_scale",
                    ),
                    ("translation_source_units", "translation_m"),
                    (
                        "second_normal_translation_source_units",
                        "second_normal_translation_m",
                    ),
                    (
                        "ordered_gap_sequence_source_units",
                        "ordered_gap_sequence_m",
                    ),
                    ("normal_offset_source_units", "normal_offset_m"),
                    ("max_gap_residual_source_units", "max_gap_residual_m"),
                ] {
                    if let Some(x) = m.remove(old) {
                        m.insert(new.into(), x);
                    }
                }
                if let Some(scale) = m
                    .get("nominal_coordinate_similarity_scale")
                    .and_then(Value::as_f64)
                {
                    m.insert(
                        "nominal_unit_scale_consistent".into(),
                        json!((scale - 1.).abs() <= 1e-8),
                    );
                }
                for x in m.values_mut() {
                    label(x)
                }
            }
            Value::Array(a) => {
                for x in a {
                    label(x)
                }
            }
            _ => {}
        }
    }
    label(&mut out);
    out
}
