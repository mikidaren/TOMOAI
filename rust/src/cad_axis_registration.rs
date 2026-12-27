//! Advisory source-space correspondence from two actual, host-admitted CAD
//! curve observations. It neither chooses a building datum nor blocks drafting.
use serde_json::{json, Value};

#[derive(Clone)]
struct Landmark {
    xy: [f64; 2],
    row: usize,
    kind: &'static str,
    path: Value,
}
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn world(row: &Value, p: &Value) -> Option<[f64; 2]> {
    let mut q = serde_json::from_value::<[f64; 3]>(p.clone()).ok()?;
    // Actual source path matrices are root-to-leaf; apply them leaf-to-root.
    for f in row["insert_factors"].as_array()?.iter().rev() {
        let m = serde_json::from_value::<[[f64; 4]; 3]>(f["local_to_parent"].clone()).ok()?;
        q = m.map(|r| r[0] * q[0] + r[1] * q[1] + r[2] * q[2] + r[3]);
    }
    q.iter().all(|x| x.is_finite()).then_some([q[0], q[1]])
}
fn points(observation: &Value, circles: bool) -> Vec<Landmark> {
    let Some(rows) = observation["rows"].as_array() else {
        return vec![];
    };
    let Ok(region) = serde_json::from_value::<[f64; 4]>(observation["region_xy"].clone()) else {
        return vec![];
    };
    let mut result = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let c = &row["source_local_curve"];
        let candidates = if circles && c["kind"] == "circle" {
            vec![("circle_center", &c["center"])]
        } else if !circles && c["kind"] == "line" {
            vec![("line_start", &c["start"]), ("line_end", &c["end"])]
        } else if !circles && c["kind"] == "polyline" {
            c["points"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| ("polyline_vertex", p))
                .collect()
        } else {
            vec![]
        };
        for (kind, p) in candidates {
            if let Some(xy) = world(row, p) {
                if xy[0] < region[0] || xy[0] > region[2] || xy[1] < region[1] || xy[1] > region[3]
                {
                    continue;
                }
                result.push(Landmark {
                    xy,
                    row: i + 1,
                    kind,
                    path: row["source_handle_path_hex"].clone(),
                });
                if result.len() > 512 {
                    return result;
                }
            }
        }
    }
    result
}
fn numeric_tolerance(a: &[Landmark], b: &[Landmark]) -> f64 {
    // Coordinate arithmetic tolerance in raw source units only; not a building
    // tolerance, physical measurement or automatic scale conversion.
    let max_abs = a
        .iter()
        .chain(b)
        .flat_map(|p| p.xy)
        .map(f64::abs)
        .fold(1., f64::max);
    let span = |p: &[Landmark]| {
        p.iter().map(|q| q.xy).fold(
            ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
            |(lo, hi), q| {
                (
                    [lo[0].min(q[0]), lo[1].min(q[1])],
                    [hi[0].max(q[0]), hi[1].max(q[1])],
                )
            },
        )
    };
    let (al, ah) = span(a);
    let (bl, bh) = span(b);
    (64. * f64::EPSILON * max_abs).max(1e-9 * distance(al, ah).max(distance(bl, bh)).max(1.))
}
fn dedupe(mut p: Vec<Landmark>, tol: f64) -> Vec<Landmark> {
    p.sort_by(|a, b| {
        a.xy[0]
            .total_cmp(&b.xy[0])
            .then_with(|| a.xy[1].total_cmp(&b.xy[1]))
            .then_with(|| a.row.cmp(&b.row))
    });
    let mut unique: Vec<Landmark> = vec![];
    for q in p {
        if !unique.iter().any(|r| distance(r.xy, q.xy) <= tol) {
            unique.push(q);
        }
    }
    unique
}
fn reference(p: &Landmark) -> Value {
    json!({"row_index":p.row,"point_kind":p.kind,"source_xy":p.xy,"source_handle_path_hex":p.path})
}

#[derive(Clone, Copy)]
struct Mapping {
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    cos: f64,
    sin: f64,
    matched: usize,
    max_residual: f64,
    noncollinear_match: bool,
}
fn map(p: [f64; 2], a: [f64; 2], c: [f64; 2], cos: f64, sin: f64) -> [f64; 2] {
    let x = p[0] - a[0];
    let y = p[1] - a[1];
    [c[0] + cos * x - sin * y, c[1] + sin * x + cos * y]
}
fn try_map(
    a: &[Landmark],
    b: &[Landmark],
    i: usize,
    j: usize,
    k: usize,
    l: usize,
    tol: f64,
) -> Option<Mapping> {
    let x = [a[j].xy[0] - a[i].xy[0], a[j].xy[1] - a[i].xy[1]];
    let y = [b[l].xy[0] - b[k].xy[0], b[l].xy[1] - b[k].xy[1]];
    let (lx, ly) = (x[0].hypot(x[1]), y[0].hypot(y[1]));
    if lx <= tol || ly <= tol || (lx - ly).abs() > tol {
        return None;
    }
    let cos = (x[0] * y[0] + x[1] * y[1]) / (lx * ly);
    let sin = (x[0] * y[1] - x[1] * y[0]) / (lx * ly);
    let mut used = vec![false; b.len()];
    let mut matched = 0;
    let mut max_residual: f64 = 0.;
    let mut noncollinear_match = false;
    for p in a {
        let target = map(p.xy, a[i].xy, b[k].xy, cos, sin);
        if let Some((idx, r)) = b
            .iter()
            .enumerate()
            .filter(|(m, _)| !used[*m])
            .map(|(m, q)| (m, distance(target, q.xy)))
            .filter(|(_, r)| *r <= tol)
            .min_by(|x, y| x.1.total_cmp(&y.1))
        {
            used[idx] = true;
            matched += 1;
            max_residual = max_residual.max(r);
            noncollinear_match |=
                ((p.xy[0] - a[i].xy[0]) * x[1] - (p.xy[1] - a[i].xy[1]) * x[0]).abs() / lx > tol;
        }
    }
    Some(Mapping {
        a: i,
        b: j,
        c: k,
        d: l,
        cos,
        sin,
        matched,
        max_residual,
        noncollinear_match,
    })
}
fn same_source(a: &Value, b: &Value) -> bool {
    a["schema"] == "tomoai.cad-region-evidence/1"
        && b["schema"] == a["schema"]
        && a["kind"] == "source_evidence"
        && b["kind"] == a["kind"]
        && a["evidence_kind"] == "curves"
        && b["evidence_kind"] == a["evidence_kind"]
        && a["source_sha256"].as_str().is_some_and(|s| s.len() == 64)
        && a["source_sha256"] == b["source_sha256"]
}
fn complete(v: &Value) -> bool {
    v["offset"] == 0
        && v["next_offset"].is_null()
        && v["omitted_unsupported_leaves"] == 0
        && v["omitted_insert_branches"] == 0
}

/// Input must come from host-owned actual same-run source_curves receipts.
/// The returned numbers are advisory raw source-space geometry, never a
/// physical unit calibration or an automatic selected registration.
pub(crate) fn compare_axis_candidates(first: &Value, second: &Value) -> Value {
    let result = |state: &str| {
        json!({"schema":"tomoai.cad-axis-registration-candidates/1","state":state,
        "source_sha256":first["source_sha256"],"source_regions":[first["region_xy"],second["region_xy"]],
        "source_pages_complete":[complete(first),complete(second)],"candidates":[],
        "physical_anchor_verified":false,"physical_orientation_verified":false,"measurement_verified":false,
        "drafting_allowed_without_candidate":true,"automatic_selection":false})
    };
    if !same_source(first, second) {
        return result("same_source_curve_observations_required");
    }
    let (mut a, mut b) = (points(first, true), points(second, true));
    if a.len() < 3 || b.len() < 3 {
        (a, b) = (points(first, false), points(second, false));
    }
    if a.is_empty() || b.is_empty() {
        return result("insufficient_landmarks");
    }
    if a.len() > 512 || b.len() > 512 {
        return result("choose_focused_axis_layer_or_region");
    }
    let mut tol = numeric_tolerance(&a, &b);
    a = dedupe(a, tol);
    b = dedupe(b, tol);
    if a.len() < 3 || b.len() < 3 {
        let (x, y) = (points(first, false), points(second, false));
        if !x.is_empty() && !y.is_empty() {
            if x.len() > 512 || y.len() > 512 {
                return result("choose_focused_axis_layer_or_region");
            }
            tol = numeric_tolerance(&x, &y);
            a = dedupe(x, tol);
            b = dedupe(y, tol);
        }
    }
    // Use a longest available direction in the smaller point set; common
    // rigid patterns are then searched in the other region. Returning no
    // candidate on clipped/mismatched charts is advisory, never blocks design.
    let mut reversed = false;
    if a.len() > b.len() {
        std::mem::swap(&mut a, &mut b);
        reversed = true;
    }
    let mut out = result("insufficient_landmarks");
    out["landmarks_in_returned_pages"] = if reversed {
        json!([b.len(), a.len()])
    } else {
        json!([a.len(), b.len()])
    };
    out["numeric_match_tolerance_raw_source_units"] = json!(tol);
    if a.len() < 2 || b.len() < 2 {
        return out;
    }
    // Bound work by the strongest spread so densely tessellated unrelated
    // curves cannot cause quadratic model latency. Inputs are paged at <=128
    // source curves and only actual returned point candidates are evaluated.
    if a.len() > 512 || b.len() > 512 {
        out["state"] = json!("choose_focused_axis_layer_or_region");
        return out;
    }
    let mut longest = (0, 1, 0.);
    for i in 0..a.len() {
        for j in i + 1..a.len() {
            let d = distance(a[i].xy, a[j].xy);
            if d > longest.2 {
                longest = (i, j, d);
            }
        }
    }
    let (i, j, d) = longest;
    if d <= tol {
        return out;
    }
    let mut best = 0;
    let mut ties = 0usize;
    let mut candidates = Vec::new();
    for k in 0..b.len() {
        for l in 0..b.len() {
            if k == l || (distance(b[k].xy, b[l].xy) - d).abs() > tol {
                continue;
            }
            let Some(m) = try_map(&a, &b, i, j, k, l, tol) else {
                continue;
            };
            if m.matched < 2 {
                continue;
            }
            if m.matched > best {
                best = m.matched;
                ties = 0;
                candidates.clear();
            }
            if m.matched == best {
                ties += 1;
                if candidates.len() < 8 {
                    candidates.push(m);
                }
            }
        }
    }
    out["best_matched_landmarks"] = json!(best);
    out["equal_best_candidate_count"] = json!(ties);
    out["candidates_truncated"] = json!(ties > candidates.len());
    if candidates.is_empty() {
        out["state"] = json!("no_equal_length_direction_found");
        return out;
    }
    let support = best >= 3 && candidates.iter().any(|m| m.noncollinear_match);
    let full = best == a.len() && best == b.len();
    out["state"] = json!(if !support {
        "two_point_or_collinear_candidate_only"
    } else if ties > 1 {
        "multiple_relative_candidates"
    } else if full {
        "one_full_returned_pattern_candidate"
    } else {
        "partial_pattern_candidate"
    });
    out["full_returned_pattern_matched"] = json!(full);
    out["relative_direction_nominal_support"] = json!(support);
    out["unique_candidate_in_returned_pattern"] =
        json!(ties == 1 && support && full && complete(first) && complete(second));
    out["candidates"] = json!(candidates
        .iter()
        .map(|m| {
            let angle = m.sin.atan2(m.cos).to_degrees();
            let (aa, bb, cc, dd, angle) = if reversed {
                (&b[m.c], &b[m.d], &a[m.a], &a[m.b], -angle)
            } else {
                (&a[m.a], &a[m.b], &b[m.c], &b[m.d], angle)
            };
            json!({"first_anchor":reference(aa),"first_direction_landmark":reference(bb),
            "second_anchor":reference(cc),"second_direction_landmark":reference(dd),
            "rotation_first_to_second_degrees":angle,
            "relative_mapping":"rotate raw first point minus first_anchor, then add second_anchor",
            "matched_landmarks":m.matched,"relative_direction_nominal_support":m.noncollinear_match&&m.matched>=3,"max_raw_coordinate_residual":m.max_residual})
        })
        .collect::<Vec<_>>());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    // Generic asymmetric source chart. This is a unit geometry fixture, not
    // a provider decision or actual user drawing.
    fn circles(points: &[[f64; 2]], mtx: [[f64; 4]; 3], region: [f64; 4]) -> Value {
        let rows = points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                json!({
                    "source_local_curve":{"kind":"circle","center":[p[0],p[1],0.],"radius":0.1},
                    "source_handle_path_hex":["1",format!("{:x}",i+4)],
                    "insert_factors":[{"local_to_parent":mtx}]
                })
            })
            .collect::<Vec<_>>();
        json!({"schema":"tomoai.cad-region-evidence/1","kind":"source_evidence","evidence_kind":"curves",
            "source_sha256":"a".repeat(64),"region_xy":region,"rows":rows,"offset":0,"next_offset":null,
            "omitted_unsupported_leaves":0,"omitted_insert_branches":0})
    }
    #[test]
    fn axis_translation_rotation_and_ambiguous_or_incomplete_receipts() {
        let p = [[0., 0.], [7., 0.], [2., 3.], [5., 1.]];
        let identity = [[1., 0., 0., 10.], [0., 1., 0., 20.], [0., 0., 1., 0.]];
        let a = circles(&p, identity, [0., 0., 50., 50.]);
        let b = circles(
            &p,
            [[1., 0., 0., 100.], [0., 1., 0., 200.], [0., 0., 1., 0.]],
            [90., 190., 150., 250.],
        );
        let same = compare_axis_candidates(&a, &b);
        assert_eq!(same["state"], "one_full_returned_pattern_candidate");
        assert_eq!(same["best_matched_landmarks"], 4);
        assert_eq!(same["unique_candidate_in_returned_pattern"], true);
        assert_eq!(
            same["candidates"][0]["rotation_first_to_second_degrees"],
            0.0
        );
        assert!(same["candidates"][0]["first_anchor"]["row_index"].is_u64());
        assert!(
            same["candidates"][0]["second_direction_landmark"]["source_handle_path_hex"].is_array()
        );
        let rotated = circles(
            &p,
            [[0., -1., 0., 100.], [1., 0., 0., 200.], [0., 0., 1., 0.]],
            [90., 190., 150., 250.],
        );
        let r = compare_axis_candidates(&a, &rotated);
        assert_eq!(r["best_matched_landmarks"], 4);
        assert!(
            (r["candidates"][0]["rotation_first_to_second_degrees"]
                .as_f64()
                .unwrap()
                - 90.)
                .abs()
                < 1e-8
        );
        let mirrored = circles(
            &p,
            [[-1., 0., 0., 100.], [0., 1., 0., 200.], [0., 0., 1., 0.]],
            [90., 190., 150., 250.],
        );
        let m = compare_axis_candidates(&a, &mirrored);
        assert_ne!(m["full_returned_pattern_matched"], true);
        let square = [[0., 0.], [4., 0.], [4., 4.], [0., 4.]];
        let a_square = circles(&square, identity, [0., 0., 50., 50.]);
        let b_square = circles(
            &square,
            [[1., 0., 0., 100.], [0., 1., 0., 200.], [0., 0., 1., 0.]],
            [90., 190., 150., 250.],
        );
        let ambiguous = compare_axis_candidates(&a_square, &b_square);
        assert_eq!(ambiguous["state"], "multiple_relative_candidates");
        assert!(ambiguous["equal_best_candidate_count"].as_u64().unwrap() > 1);
        assert_eq!(ambiguous["unique_candidate_in_returned_pattern"], false);
        let mut partial = b.clone();
        partial["next_offset"] = json!(4);
        let incomplete = compare_axis_candidates(&a, &partial);
        assert_eq!(incomplete["full_returned_pattern_matched"], true);
        assert_eq!(incomplete["unique_candidate_in_returned_pattern"], false);
        assert_eq!(incomplete["source_pages_complete"], json!([true, false]));
        for r in [same, r, m, ambiguous, incomplete] {
            assert_eq!(r["automatic_selection"], false);
            assert_eq!(r["measurement_verified"], false);
            assert_eq!(r["physical_orientation_verified"], false);
            assert_eq!(r["drafting_allowed_without_candidate"], true);
        }
    }

    #[test]
    #[ignore = "actual read-only public source observations; no model"]
    fn actual_public_axis_candidates_from_selected_regions() {
        use crate::local_cad_region::CadRegionSession;
        use sha2::{Digest, Sha256};
        let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
        let drawing = path("TOMOAI_AXIS_TEST_DWG");
        let native = path("TOMOAI_AXIS_TEST_NATIVE");
        let digest = |p: &PathBuf| {
            Sha256::digest(std::fs::read(p).unwrap())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        let source = digest(&drawing);
        let pin = digest(&native);
        let root = path("TOMOAI_AXIS_TEST_OUT");
        let regions: Vec<Value> =
            serde_json::from_str(&std::env::var("TOMOAI_AXIS_TEST_REGIONS").unwrap()).unwrap();
        assert_eq!(regions.len(), 2);
        let layer = std::env::var("TOMOAI_AXIS_TEST_LAYER").ok();
        let mut session =
            CadRegionSession::new(&drawing, &source, &native, &pin, &root, None).unwrap();
        session.project("overview", None).unwrap();
        let a = session
            .query(&json!({"kind":"source_curves","region_xy":regions[0],"layer":layer,"limit":32}))
            .unwrap();
        let b = session
            .query(&json!({"kind":"source_curves","region_xy":regions[1],"layer":layer,"limit":32}))
            .unwrap();
        assert_eq!(a["source_sha256"], source);
        assert_eq!(b["source_sha256"], source);
        assert!(a["rows"].as_array().unwrap().len() > 0 && b["rows"].as_array().unwrap().len() > 0);
        let result = compare_axis_candidates(&a, &b);
        assert_ne!(result["state"], "same_source_curve_observations_required");
        assert_eq!(result["automatic_selection"], false);
        assert_eq!(result["measurement_verified"], false);
        std::fs::write(
            root.join("axis-candidates.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
        assert_eq!(digest(&drawing), source);
        println!(
            "actual source rows {}/{}; returned pattern {}; candidates {}",
            a["rows"].as_array().unwrap().len(),
            b["rows"].as_array().unwrap().len(),
            result["state"],
            result["candidates"].as_array().unwrap().len()
        );
    }
}
