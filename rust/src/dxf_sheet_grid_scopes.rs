//! Actual grid intersection sheets and authored axis/title locators from a
//! native DXF inventory. Do not align unrelated sheets just by global labels.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[path = "dxf_dimension_station_scopes.rs"]
mod dimension_scopes;
#[path = "dxf_disconnected_axis_frames.rs"]
mod disconnected;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SheetAnchorHints {
    #[serde(default)]
    pub source_origin_xy_m: Option<[f64; 2]>,
    pub x_axis_labels: [String; 2],
    pub y_axis_labels: [String; 2],
    #[serde(default)]
    pub nominal_position_tolerance_m: Option<f64>,
    #[serde(default)]
    pub x_axis_span_m: Option<f64>,
    #[serde(default)]
    pub y_axis_span_m: Option<f64>,
}
#[derive(Clone)]
struct Axis {
    a: usize,
    offset: f64,
    z: f64,
    lo: f64,
    hi: f64,
    reference: Value,
    native_chain_labels: Vec<Value>,
}
pub(super) fn grid_layer(s: &str) -> bool {
    let upper = s.to_uppercase();
    upper
        .split(|c: char| !c.is_alphanumeric())
        .any(|t| matches!(t, "GRID" | "AXIS" | "AXES" | "AXISLINE"))
        || s.contains("轴线")
        || s.contains("轴网")
}
fn point(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}
fn project(frame: [[f64; 2]; 2], p: [f64; 2]) -> [f64; 2] {
    [
        frame[0][0] * p[0] + frame[0][1] * p[1],
        frame[1][0] * p[0] + frame[1][1] * p[1],
    ]
}
fn transpose(m: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    [[m[0][0], m[1][0]], [m[0][1], m[1][1]]]
}
fn compose(a: [[f64; 2]; 2], b: [[f64; 2]; 2]) -> [[f64; 2]; 2] {
    std::array::from_fn(|i| std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j]))
}
fn axis_source(row: &Value, segment: &Value, frame: Option<[[f64; 2]; 2]>) -> Option<Axis> {
    let c = &segment["curve"];
    if c["kind"] != "line" {
        return None;
    }
    let mut a = super::xyz(&c["start"])?;
    let mut b = super::xyz(&c["end"])?;
    if let Some(f) = frame {
        let aa = project(f, [a[0], a[1]]);
        let bb = project(f, [b[0], b[1]]);
        a[0] = aa[0];
        a[1] = aa[1];
        b[0] = bb[0];
        b[1] = bb[1];
    }
    if a[2] != b[2] {
        return None;
    }
    let dx = (a[0] - b[0]).abs();
    let dy = (a[1] - b[1]).abs();
    let along = if dx >= dy && dy <= 1e-8 * dx.max(1.) {
        0
    } else if dy > dx && dx <= 1e-8 * dy.max(1.) {
        1
    } else {
        return None;
    };
    let lo = a[along].min(b[along]);
    let hi = a[along].max(b[along]);
    if hi <= lo {
        return None;
    }
    let mut reference = row["source_record_reference"].clone();
    reference["segment"] = segment["segment"].clone();
    reference["native_curve_receipt_sha256"] = segment["native_curve_receipt_sha256"].clone();
    Some(Axis {
        a: along,
        offset: (a[1 - along] + b[1 - along]) / 2.,
        z: a[2],
        lo,
        hi,
        reference,
        native_chain_labels: Vec::new(),
    })
}
fn find(root: &mut [usize], mut n: usize) -> usize {
    while root[n] != n {
        root[n] = root[root[n]];
        n = root[n]
    }
    n
}
fn join(root: &mut [usize], a: usize, b: usize) {
    let a = find(root, a);
    let b = find(root, b);
    if a != b {
        root[b] = a
    }
}
fn title(s: &str, layer: &str) -> bool {
    let u = s.to_uppercase();
    let l = layer.to_uppercase();
    let role = [
        "平面",
        "剖面",
        "立面",
        "布置图",
        "配筋图",
        "基础图",
        "屋面图",
    ]
    .iter()
    .any(|w| s.contains(w))
        || ["FLOOR PLAN", "PLAN", "SECTION", "ELEVATION", "FOUNDATION"]
            .iter()
            .any(|w| u.contains(w));
    role && (l.contains("SHEET")
        || l.contains("SHET")
        || l.contains("TITLE")
        || l.contains("TEXT")
        || l.contains("ANNO")
        || layer.contains("文字")
        || layer.contains("标题")
        || s.chars().count() < 40)
}
fn dimension_axis_label_layer(s: &str) -> bool {
    s.to_uppercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|t| matches!(t, "AXISDIM" | "GRIDDIM" | "AXISLABEL" | "GRIDLABEL"))
}
fn actual_label_anchor_allowance(row: &Value, p: [f64; 2]) -> f64 {
    let layer = row["effective_layer"].as_str().unwrap_or("");
    if !dimension_axis_label_layer(layer)
        || !row["occurrence_path"]
            .as_array()
            .is_some_and(|a| a.is_empty())
    {
        return 0.05;
    }
    let Some(world) = point(&row["source_world_anchor_xyz"]) else {
        return 0.05;
    };
    let Some(insert) = point(&row["source_insertion_xyz"]) else {
        return 0.05;
    };
    let Some(align) = point(&row["source_alignment_xyz"]) else {
        return 0.05;
    };
    let scales = (0..2)
        .filter(|i| world[*i].abs() > 1e-8)
        .map(|i| p[i] / world[i])
        .collect::<Vec<_>>();
    let Some(scale) = scales.first().copied() else {
        return 0.05;
    };
    if !scale.is_finite() || scale <= 0. || scales.iter().any(|s| (*s - scale).abs() > scale * 1e-8)
    {
        return 0.05;
    }
    // Explicit authored text insertion/alignment displacement justifies a
    // candidate locator allowance; it does not change the actual axis offset.
    0.05 + scale * (align[0] - insert[0]).hypot(align[1] - insert[1])
}
fn label_text(row: &Value) -> Option<&str> {
    let s = row["display_text"].as_str()?.trim();
    let layer = row["effective_layer"].as_str().unwrap_or("");
    let tag = row["attribute_tag"].as_str().unwrap_or("");
    if !grid_layer(layer)
        && !grid_layer(tag)
        && !dimension_axis_label_layer(layer)
        && !dimension_axis_label_layer(tag)
    {
        return None;
    }
    short_axis_name(s)
}
fn short_axis_name(s: &str) -> Option<&str> {
    (s.chars().count() <= 6
        && !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '-'))
    .then_some(s)
}
// Text may legally live on a generic annotation layer. A native closed
// grid circle, a single actual text locator inside it, and its uniquely
// collinear real axis endpoint provide the missing geometric role evidence.
// Never promote arbitrary short annotation text merely by proximity.
fn bubble_axis_labels(
    records: &[Value],
    labels: &[(&Value, &Value, [f64; 2])],
    axes: &[Axis],
) -> BTreeMap<usize, (usize, Value)> {
    let mut ordered: Vec<_> = (0..labels.len()).collect();
    ordered.sort_by(|a, b| labels[*a].2[0].total_cmp(&labels[*b].2[0]));
    let mut candidates = BTreeMap::<usize, Vec<(usize, Value)>>::new();
    for row in records.iter().filter(|r| {
        r["all_record_segments_seen"] == true
            && grid_layer(r["source_record_reference"]["layer"].as_str().unwrap_or(""))
    }) {
        for seg in row["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let c = &seg["curve"];
            if c["kind"] != "circle"
                || seg["domain"]["max"]
                    .as_f64()
                    .zip(seg["domain"]["min"].as_f64())
                    .is_none_or(|(hi, lo)| (hi - lo - std::f64::consts::TAU).abs() > 1e-7)
            {
                continue;
            }
            let Some(center) = super::xyz(&c["frame"]["origin"]) else {
                continue;
            };
            let Some(normal) = super::xyz(&c["frame"]["normal"]) else {
                continue;
            };
            let Some(radius) = c["radius"].as_f64().filter(|r| r.is_finite() && *r > 0.) else {
                continue;
            };
            if normal[0].abs() > 1e-7
                || normal[1].abs() > 1e-7
                || (normal[2].abs() - 1.).abs() > 1e-7
            {
                continue;
            }
            let start = ordered.partition_point(|i| labels[*i].2[0] < center[0] - radius);
            let end = ordered.partition_point(|i| labels[*i].2[0] <= center[0] + radius);
            let mut inside = ordered[start..end].iter().copied().filter(|i| {
                let p = labels[*i].2;
                (p[0] - center[0]).hypot(p[1] - center[1]) < radius
                    && labels[*i].1["nominal_world_anchor_metres"][2]
                        .as_f64()
                        .is_some_and(|z| (z - center[2]).abs() <= 1e-7)
            });
            let Some(li) = inside.next() else {
                continue;
            };
            if inside.next().is_some()
                || label_text(labels[li].1).is_some()
                || short_axis_name(labels[li].1["display_text"].as_str().unwrap_or("").trim())
                    .is_none()
            {
                continue;
            }
            let mut bound = axes.iter().enumerate().filter(|(_, a)| {
                let along = center[a.a];
                // Axis bubble must be outward from the actual segment.
                // Two actual radii permit the ordinary detached bubble
                // while excluding unrelated circles far along the infinite line.
                (center[1 - a.a] - a.offset).abs() <= 1e-7
                    && (center[2] - a.z).abs() <= 1e-7
                    && (along <= a.lo || along >= a.hi)
                    && (along - a.lo).abs().min((along - a.hi).abs()) <= 2. * radius
            });
            let Some((axis, _)) = bound.next() else {
                continue;
            };
            if bound.next().is_some() {
                continue;
            }
            let mut reference = row["source_record_reference"].clone();
            reference["segment"] = seg["segment"].clone();
            reference["native_curve_receipt_sha256"] = seg["native_curve_receipt_sha256"].clone();
            candidates.entry(li).or_default().push((axis,json!({"basis":"actual_grid_circle_unique_contained_label_and_collinear_endpoint","source_circle_reference":reference,"center_xy_m":[center[0],center[1]],"radius_m":radius})));
        }
    }
    candidates
        .into_iter()
        .filter_map(|(i, mut v)| (v.len() == 1).then(|| (i, v.pop().unwrap())))
        .collect()
}
fn bbox_distance(p: [f64; 2], b: [f64; 4]) -> f64 {
    let dx = (b[0] - p[0]).max(0.).max(p[0] - b[2]);
    let dy = (b[1] - p[1]).max(0.).max(p[1] - b[3]);
    dx.hypot(dy)
}
fn mapping(
    h: &SheetAnchorHints,
    ids: &[usize],
    axes: &[Axis],
    labels: &BTreeMap<String, Vec<(usize, Value, f64)>>,
) -> Option<Value> {
    let axis_for = |s: &str| {
        let rows = labels.get(s)?;
        // Opposite end label repeats of the same line are allowed; distinct
        // parallel offsets from the same title are competing, not auto-picked.
        let first = rows[0].0;
        rows.iter()
            .all(|(i, _, _)| {
                axes[*i].a == axes[first].a && (axes[*i].offset - axes[first].offset).abs() < 1e-7
            })
            .then_some(first)
    };
    let x0 = axis_for(&h.x_axis_labels[0]);
    let x1 = axis_for(&h.x_axis_labels[1]);
    let y0 = axis_for(&h.y_axis_labels[0]);
    let y1 = axis_for(&h.y_axis_labels[1]);
    let tolerance = h.nominal_position_tolerance_m.unwrap_or(0.01);
    if let (Some(a), Some(b), Some(c), Some(d)) = (x0, x1, y0, y1) {
        if axes[a].a != axes[b].a || axes[c].a != axes[d].a || axes[a].a == axes[c].a {
            return None;
        }
        let xa = 1 - axes[a].a;
        let ya = 1 - axes[c].a;
        let sx = (axes[b].offset - axes[a].offset).signum();
        let sy = (axes[d].offset - axes[c].offset).signum();
        if sx == 0. || sy == 0. {
            return None;
        }
        let mut anchor = [0.; 2];
        anchor[xa] = axes[a].offset;
        anchor[ya] = axes[c].offset;
        let supplied_gap = h
            .source_origin_xy_m
            .map(|p| (p[0] - anchor[0]).hypot(p[1] - anchor[1]));
        let mut used = anchor;
        if supplied_gap.is_some_and(|x| x <= tolerance) {
            used = h.source_origin_xy_m?;
        }
        let mut linear = [[0.; 2]; 2];
        linear[0][xa] = sx;
        linear[1][ya] = sy;
        return Some(
            json!({"state":"nominal_matching_authored_axis_labels","source_anchor_xy_m":used,
            "actual_grid_intersection_xy_m":anchor,"explicit_source_origin_residual_m":supplied_gap,
            "matches_explicit_origin":supplied_gap.is_some_and(|x|x<=tolerance),
            "linear_matrix":linear,"translation_m":[-sx*used[xa],-sy*used[ya]],
            "axis_label_refs":[labels[&h.x_axis_labels[0]].iter().map(|(_,r,_)|r).collect::<Vec<_>>(),
                labels[&h.x_axis_labels[1]].iter().map(|(_,r,_)|r).collect::<Vec<_>>(),
                labels[&h.y_axis_labels[0]].iter().map(|(_,r,_)|r).collect::<Vec<_>>(),
                labels[&h.y_axis_labels[1]].iter().map(|(_,r,_)|r).collect::<Vec<_>>()],
            "physical_registration_verified":false}),
        );
    }
    // Exact owner origin-axis crossing is also an anchor when the owner gave
    // spans but not an explicit source coordinate or all directional labels.
    let derived_origin = x0.zip(y0).and_then(|(i, j)| {
        let a = &axes[i];
        let b = &axes[j];
        if a.a == b.a
            || (a.z - b.z).abs() > tolerance
            || b.offset < a.lo - tolerance
            || b.offset > a.hi + tolerance
            || a.offset < b.lo - tolerance
            || a.offset > b.hi + tolerance
        {
            return None;
        }
        let mut p = [0.; 2];
        p[1 - a.a] = a.offset;
        p[1 - b.a] = b.offset;
        Some(p)
    });
    // A truly missing origin remains unresolved, not a guessed (1,A).
    let origin = h.source_origin_xy_m.or(derived_origin)?;
    let mut distances = [f64::INFINITY; 2];
    for i in ids {
        let a = &axes[*i];
        let coord = origin[a.a];
        if coord < a.lo - tolerance || coord > a.hi + tolerance {
            continue;
        }
        distances[1 - a.a] = distances[1 - a.a].min((origin[1 - a.a] - a.offset).abs());
    }
    if distances.iter().all(|d| *d <= tolerance) {
        if let (Some(xspan), Some(yspan)) = (h.x_axis_span_m, h.y_axis_span_m) {
            let mut options = Vec::new();
            for xa in 0..2 {
                let ya = 1 - xa;
                if x0.is_some_and(|i| 1 - axes[i].a != xa)
                    || y0.is_some_and(|i| 1 - axes[i].a != ya)
                {
                    continue;
                }
                for sx in [-1., 1.] {
                    for sy in [-1., 1.] {
                        if x1.is_some_and(|i| {
                            axes[i].a != ya
                                || (axes[i].offset - origin[xa] - sx * xspan).abs() > tolerance
                        }) || y1.is_some_and(|i| {
                            axes[i].a != xa
                                || (axes[i].offset - origin[ya] - sy * yspan).abs() > tolerance
                        }) {
                            continue;
                        }
                        let x = ids.iter().any(|i| {
                            let a = &axes[*i];
                            a.a == ya && (a.offset - origin[xa] - sx * xspan).abs() <= tolerance
                        });
                        let y = ids.iter().any(|i| {
                            let a = &axes[*i];
                            a.a == xa && (a.offset - origin[ya] - sy * yspan).abs() <= tolerance
                        });
                        if x && y {
                            let mut m = [[0.; 2]; 2];
                            m[0][xa] = sx;
                            m[1][ya] = sy;
                            options.push((m, [-sx * origin[xa], -sy * origin[ya]]));
                        }
                    }
                }
            }
            if options.len() == 1 {
                let (m, t) = options[0];
                return Some(
                    json!({"state":"explicit_origin_and_axis_spans_unique_nominal_mapping","source_origin_basis":if h.source_origin_xy_m.is_some(){"explicit_source_coordinate"}else{"owner_named_drawn_axis_crossing"},"source_anchor_xy_m":origin,
                    "axis_residuals_m":distances,"matches_explicit_origin":h.source_origin_xy_m.is_some(),"actual_owner_origin_axis_labels":if h.source_origin_xy_m.is_none(){json!([h.x_axis_labels[0],h.y_axis_labels[0]])}else{Value::Null},"linear_matrix":m,"translation_m":t,
                    "orientation_basis":"unique actual grid lines matching explicitly supplied owner axis spans; label mapping remains unverified","physical_registration_verified":false}),
                );
            }
        }
        Some(
            json!({"state":if h.source_origin_xy_m.is_some(){"explicit_origin_actual_grid_intersection_direction_unresolved"}else{"owner_named_crossing_direction_unresolved"},"source_anchor_xy_m":origin,"axis_residuals_m":distances,
            "matches_explicit_origin":h.source_origin_xy_m.is_some(),"physical_registration_verified":false}),
        )
    } else {
        None
    }
}
// Drawings often stop both axis families at the building perimeter. The
// connected-component method then sees only the dimension strip. Recover a
// *nominal* grid from true opposed equal-offset leaders and endpoint labels.
// Do not synthesize line entities or claim the extended intersection was drawn.
fn main_plan_title(t: &str) -> bool {
    let l = t.to_lowercase();
    (t.contains("\u{5e73}\u{9762}\u{56fe}")
        || t.contains("\u{5e73}\u{9762}\u{5e03}\u{7f6e}\u{56fe}")
        || t.contains("\u{914d}\u{7b4b}\u{56fe}")
        || l.contains("plan"))
        && ![
            "\u{697c}\u{68af}",
            "\u{8be6}\u{56fe}",
            "\u{5927}\u{6837}",
            "stair",
            "detail",
            "section",
        ]
        .iter()
        .any(|s| l.contains(s))
        && t.chars().count() < 45
}
fn endpoint_label<'a>(
    a: &Axis,
    side: f64,
    labels: &'a [(&Value, &Value, [f64; 2])],
) -> Option<(&'a Value, &'a Value, [f64; 2], f64)> {
    let end = if side < 0. { a.lo } else { a.hi };
    let span = a.hi - a.lo;
    let mut candidates = labels
        .iter()
        .filter_map(|(l, r, p)| {
            let _ = label_text(r)?;
            let q = side * (p[a.a] - end);
            let d = (p[1 - a.a] - a.offset).hypot(q);
            (q >= -span * 0.1 && d <= span * 0.25).then_some((*l, *r, *p, d))
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| a.3.total_cmp(&b.3));
    let first = *candidates.first()?;
    if candidates
        .get(1)
        .is_some_and(|v| (v.3 - first.3).abs() < 1e-7 && label_text(v.1) != label_text(first.1))
    {
        return None;
    }
    Some(first)
}
fn perimeter_scope(
    axes: &[Axis],
    bounds: [f64; 4],
    titles: &[(f64, Value)],
    labels: &[(&Value, &Value, [f64; 2])],
    hints: Option<&SheetAnchorHints>,
) -> Option<Value> {
    let (_, primary) = titles.first()?;
    let raw = primary["raw_text"].as_str()?;
    if !main_plan_title(raw) {
        return None;
    }
    let at = point(&primary["anchor_xy_m"])?;
    let size = [bounds[2] - bounds[0], bounds[3] - bounds[1]];
    let long = usize::from(size[1] > size[0]);
    let short = 1 - long;
    let band = size[short];
    let width = size[long];
    if band <= 0. || width < band * 4. || at[long] < bounds[long] || at[long] > bounds[long + 2] {
        return None;
    }
    let side = if at[short] < bounds[short] {
        -1.
    } else if at[short] > bounds[short + 2] {
        1.
    } else {
        return None;
    };
    let edge = if side < 0. {
        bounds[short + 2]
    } else {
        bounds[short]
    };
    let direction = -side;
    let candidates = axes
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            a.a == long
                && direction * (a.offset - edge) > 0.
                && direction * (a.offset - edge) <= width * 1.25
                && a.hi - a.lo >= band * 0.6
        })
        .collect::<Vec<_>>();
    let left = candidates
        .iter()
        .filter(|(_, a)| a.hi <= bounds[long] && bounds[long] - a.hi <= band)
        .collect::<Vec<_>>();
    let right = candidates
        .iter()
        .filter(|(_, a)| a.lo >= bounds[long + 2] && a.lo - bounds[long + 2] <= band)
        .collect::<Vec<_>>();
    // Group pairs by the actual inward leader endpoints. Different perimeter
    // frames compete rather than being merged merely by similar axis offsets.
    let mut groups: Vec<Vec<(usize, usize)>> = vec![];
    for &&(i, a) in &left {
        for &&(j, b) in &right {
            if (a.offset - b.offset).abs() > 1e-7
                || ((a.hi - a.lo) - (b.hi - b.lo)).abs() > band * 0.05
            {
                continue;
            }
            let la = endpoint_label(a, -1., labels);
            let lb = endpoint_label(b, 1., labels);
            if !matches!((la,lb),(Some(x),Some(y)) if label_text(x.1)==label_text(y.1)) {
                continue;
            }
            let pair = (i, j);
            if let Some(g) = groups.iter_mut().find(|g| {
                (axes[g[0].0].hi - a.hi).abs() < 1e-6 && (axes[g[0].1].lo - b.lo).abs() < 1e-6
            }) {
                g.push(pair);
            } else {
                groups.push(vec![pair]);
            }
        }
    }
    for g in &mut groups {
        g.sort_by(|a, b| axes[a.0].offset.total_cmp(&axes[b.0].offset));
        g.dedup_by(|a, b| (axes[a.0].offset - axes[b.0].offset).abs() < 1e-6);
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let pair = groups.first()?;
    if pair.len() < 3 || groups.get(1).is_some_and(|g| g.len() == pair.len()) {
        return None;
    }
    let y0 = axes[pair.first()?.0].offset;
    let y1 = axes[pair.last()?.0].offset;
    if y1 - y0 < band {
        return None;
    }
    let mut ids = Vec::new();
    let mut located = BTreeMap::<String, Vec<(usize, Value, f64)>>::new();
    let mut add = |i: usize, l: &Value, r: &Value, p: [f64; 2], d: f64| {
        let Some(name) = label_text(r) else {
            return;
        };
        ids.push(i);
        located.entry(name.into()).or_default().push((i,json!({"raw_text":name,"source":r["source"],"occurrence_path":r["occurrence_path"],"anchor_xy_m":p,"native_label_receipt_sha256":l["native_label_receipt_sha256"],"axis_source_reference":axes[i].reference}),d));
    };
    for &(i, j) in pair {
        for (k, sgn) in [(i, -1.), (j, 1.)] {
            let (l, r, p, d) = endpoint_label(&axes[k], sgn, labels)?;
            add(k, l, r, p, d);
        }
    }
    // True long grid offsets are labelled perpendicular stubs on the title
    // side of the strip; recover a stub that missed the orthogonal union by
    // floating-point endpoint separation, but not unlabelled dimensions.
    let mut cross = axes
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            if a.a != short
                || a.offset < bounds[long] - 1e-6
                || a.offset > bounds[long + 2] + 1e-6
                || a.hi - a.lo < band * 0.6
            {
                return None;
            }
            let end = if side < 0. { a.lo } else { a.hi };
            let bound = if side < 0. {
                bounds[short]
            } else {
                bounds[short + 2]
            };
            if (end - bound).abs() > band * 0.25 {
                return None;
            }
            let (l, r, p, d) = endpoint_label(a, side, labels)?;
            Some((i, l, r, p, d))
        })
        .collect::<Vec<_>>();
    cross.sort_by(|a, b| {
        axes[a.0]
            .offset
            .total_cmp(&axes[b.0].offset)
            .then(a.4.total_cmp(&b.4))
    });
    cross.dedup_by(|a, b| (axes[a.0].offset - axes[b.0].offset).abs() < 1e-6);
    if cross.len() < 3 {
        return None;
    }
    for (i, l, r, p, d) in cross {
        add(i, l, r, p, d);
    }
    let mut transform = hints.and_then(|h| {
        let mut m = mapping(h, &ids, axes, &located)?;
        let tol = h.nominal_position_tolerance_m.unwrap_or(0.01);
        for (names, span) in [
            (&h.x_axis_labels, h.x_axis_span_m),
            (&h.y_axis_labels, h.y_axis_span_m),
        ] {
            let span = span?;
            let a = located.get(&names[0])?.first()?.0;
            let b = located.get(&names[1])?.first()?.0;
            if ((axes[a].offset - axes[b].offset).abs() - span).abs() > tol {
                return None;
            }
        }
        m["nominal_extended_axis_intersection_xy_m"] = m["actual_grid_intersection_xy_m"].take();
        m["state"] = json!("nominal_intersection_of_opposed_labelled_source_axis_stubs");
        m["drawn_axis_intersection_verified"] = json!(false);
        Some(m)
    });
    // Bounds cover the actual inward perimeter leaders and known title strip;
    // they are navigation/selection candidates, not a measured floor outline.
    let mut expanded = bounds;
    expanded[long] = axes[pair[0].0].hi;
    expanded[long + 2] = axes[pair[0].1].lo;
    expanded[short] = bounds[short].min(y0);
    expanded[short + 2] = bounds[short + 2].max(y1);
    // If a true perpendicular leader on the opposite side of the same frame
    // shares one of the admitted long offsets, include its observed endpoint.
    for a in axes.iter().filter(|a| a.a == short) {
        if !ids
            .iter()
            .any(|i| axes[*i].a == short && (axes[*i].offset - a.offset).abs() < 1e-7)
        {
            continue;
        }
        let (near, far, limit) = if direction > 0. {
            (a.lo, a.hi, y1)
        } else {
            (a.hi, a.lo, y0)
        };
        if direction * (near - limit) >= -band * 0.25
            && direction * (near - limit) <= band
            && direction * (far - limit) <= band * 2.
        {
            expanded[short] = expanded[short].min(a.lo);
            expanded[short + 2] = expanded[short + 2].max(a.hi);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    let refs = ids.iter().map(|i| &axes[*i].reference).collect::<Vec<_>>();
    let id = crate::agent_loop::hash(&serde_json::to_vec(&refs).ok()?);
    let mut associated = titles
        .iter()
        .map(|(_, t)| {
            let mut t = t.clone();
            if let Some(p) = point(&t["anchor_xy_m"]) {
                t["distance_to_grid_bounds_m"] = json!(bbox_distance(p, expanded));
            }
            t
        })
        .collect::<Vec<_>>();
    associated.sort_by(|a, b| {
        a["distance_to_grid_bounds_m"]
            .as_f64()
            .unwrap_or(f64::INFINITY)
            .total_cmp(
                &b["distance_to_grid_bounds_m"]
                    .as_f64()
                    .unwrap_or(f64::INFINITY),
            )
    });
    Some(
        json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":expanded,"native_axis_segment_count":ids.len(),"actual_axis_references":refs,"title_candidates":associated,"located_axis_labels":located.iter().map(|(label,rows)|json!({"label":label,"occurrences":rows.iter().map(|(_,v,d)|json!({"source":v,"line_distance_m":d})).collect::<Vec<_>>() })).collect::<Vec<_>>(),"nominal_mapping":transform.take(),"sheet_identity_verified":false,"source_grid_basis":"opposed_labelled_perimeter_axis_stubs","drawn_axis_intersection_verified":false,"opposed_axis_pair_count":pair.len()}),
    )
}
pub(super) fn find_scopes(
    records: &[Value],
    label_evidence: &Value,
    hints: Option<&SheetAnchorHints>,
) -> Value {
    find_scopes_in_frame(records, label_evidence, hints, None)
}
fn find_scopes_in_frame(
    records: &[Value],
    label_evidence: &Value,
    hints: Option<&SheetAnchorHints>,
    frame: Option<[[f64; 2]; 2]>,
) -> Value {
    let projected_hints = frame.zip(hints).map(|(f, h)| {
        let mut h = h.clone();
        h.source_origin_xy_m = h.source_origin_xy_m.map(|p| project(f, p));
        h
    });
    let hints = projected_hints.as_ref().or(hints);
    let mut axes = Vec::new();
    for row in records {
        let grid_role = grid_layer(
            row["source_record_reference"]["layer"]
                .as_str()
                .unwrap_or(""),
        );
        if row["all_record_segments_seen"] != true {
            continue;
        }
        for seg in row["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let native = row["native_axis_chain_labels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|w| w["segment"] == seg["segment"])
                .map(|w| w["source"].clone())
                .collect::<Vec<_>>();
            if !grid_role && native.is_empty() {
                continue;
            }
            if let Some(mut a) = axis_source(row, seg, frame) {
                a.native_chain_labels = native;
                axes.push(a)
            }
        }
    }
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    for (i, a) in axes.iter().enumerate() {
        if a.a == 0 {
            horizontal.push(i)
        } else {
            vertical.push(i)
        }
    }
    vertical.sort_by(|a, b| axes[*a].offset.total_cmp(&axes[*b].offset));
    let mut root = (0..axes.len()).collect::<Vec<_>>();
    let mut intersections = 0usize;
    for i in horizontal {
        let h = &axes[i];
        let start = vertical.partition_point(|j| axes[*j].offset < h.lo - 1e-7);
        let end = vertical.partition_point(|j| axes[*j].offset <= h.hi + 1e-7);
        for j in &vertical[start..end] {
            let v = &axes[*j];
            if h.offset >= v.lo - 1e-7
                && h.offset <= v.hi + 1e-7
                && (frame.is_none() || (h.z - v.z).abs() <= 1e-6)
            {
                join(&mut root, i, *j);
                intersections += 1;
            }
        }
    }
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for i in 0..axes.len() {
        groups.entry(find(&mut root, i)).or_default().push(i);
    }
    let mut scopes = Vec::new();
    let mut unmatched = 0;
    let labels = label_evidence["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let r = &l["native_row"];
            let p = point(&r["nominal_world_anchor_metres"])?;
            Some((l, r, p))
        })
        .collect::<Vec<_>>();
    let axis_labels = labels
        .iter()
        .filter(|(_, r, _)| label_text(r).is_some())
        .copied()
        .collect::<Vec<_>>();
    let bubble_labels = if frame.is_none() {
        bubble_axis_labels(records, &labels, &axes)
    } else {
        BTreeMap::new()
    };
    for ids in groups.values() {
        if !ids.iter().any(|i| axes[*i].a == 0) || !ids.iter().any(|i| axes[*i].a == 1) {
            unmatched += ids.len();
            continue;
        }
        // A known AXIS/GRID layer may contribute unlabelled real lines to an
        // already witnessed chart. Never apply a remote chart frame to an
        // unrelated group with no native anchor on either family.
        if frame.is_some()
            && !(0..2).all(|family| {
                ids.iter()
                    .any(|i| axes[*i].a == family && !axes[*i].native_chain_labels.is_empty())
            })
        {
            continue;
        }
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for i in ids {
            let a = &axes[*i];
            bounds[a.a] = bounds[a.a].min(a.lo);
            bounds[a.a + 2] = bounds[a.a + 2].max(a.hi);
            bounds[1 - a.a] = bounds[1 - a.a].min(a.offset);
            bounds[3 - a.a] = bounds[3 - a.a].max(a.offset);
        }
        let diagonal = (bounds[2] - bounds[0]).hypot(bounds[3] - bounds[1]);
        let mut titles = Vec::new();
        let mut located = BTreeMap::<String, Vec<(usize, Value, f64)>>::new();
        let mut native_locators = std::collections::BTreeSet::new();
        for &i in ids {
            let a = &axes[i];
            for witness in &a.native_chain_labels {
                let (Some(name), Some(p)) =
                    (witness["raw_text"].as_str(), point(&witness["anchor_xy_m"]))
                else {
                    continue;
                };
                let q = frame.map_or(p, |f| project(f, p));
                let gap = (q[1 - a.a] - a.offset).abs();
                native_locators
                    .insert(json!([witness["source"], witness["occurrence_path"]]).to_string());
                located
                    .entry(name.to_owned())
                    .or_default()
                    .push((i, witness.clone(), gap));
            }
        }
        // Exact native label/line ownership takes precedence over a generic
        // proximity match for the same locator; don't create contradictory labels.
        for (label_index, (l, r, p)) in labels.iter().enumerate() {
            let local_p = frame.map_or(*p, |f| project(f, *p));
            let distance = bbox_distance(local_p, bounds);
            if distance > diagonal * 0.35 {
                continue;
            }
            let text = r["display_text"].as_str().unwrap_or("");
            if title(text, r["effective_layer"].as_str().unwrap_or("")) {
                titles.push((distance,json!({"raw_text":text,"anchor_xy_m":p,"native_label_receipt_sha256":l["native_label_receipt_sha256"],"source":r["source"],"occurrence_path":r["occurrence_path"],"layer":r["effective_layer"],"distance_to_grid_bounds_m":distance})));
            }
            if frame.is_some() {
                continue;
            } // rotated axes already have native exact locator ownership
            if !native_locators.is_empty()
                && native_locators.contains(&json!([r["source"], r["occurrence_path"]]).to_string())
            {
                continue;
            }
            if let Some((i, evidence)) = bubble_labels.get(&label_index) {
                if ids.contains(i) {
                    let name = r["display_text"].as_str().unwrap().trim();
                    let gap = (p[1 - axes[*i].a] - axes[*i].offset).abs();
                    located.entry(name.to_owned()).or_default().push((*i,json!({"raw_text":name,"source":r["source"],"occurrence_path":r["occurrence_path"],"anchor_xy_m":p,"native_label_receipt_sha256":l["native_label_receipt_sha256"],"axis_source_reference":axes[*i].reference,"axis_bubble_evidence":evidence}),gap));
                }
                continue;
            }
            let Some(name) = label_text(r) else { continue };
            let mut candidates = ids
                .iter()
                .filter_map(|i| {
                    let a = &axes[*i];
                    let gap = (p[1 - a.a] - a.offset).abs();
                    let span = a.hi - a.lo;
                    if gap > actual_label_anchor_allowance(r, *p).min(span * 0.2)
                        || p[a.a] < a.lo - span * 0.2
                        || p[a.a] > a.hi + span * 0.2
                    {
                        return None;
                    }
                    Some((*i, gap))
                })
                .collect::<Vec<_>>();
            candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, gap)) = candidates.first() {
                if candidates.get(1).is_some_and(|(j, g)| {
                    (*g - *gap).abs() < 1e-7
                        && (axes[*i].a != axes[*j].a
                            || (axes[*i].offset - axes[*j].offset).abs() > 1e-7)
                }) {
                    continue;
                }
                located.entry(name.to_owned()).or_default().push((*i,json!({"raw_text":name,"source":r["source"],"occurrence_path":r["occurrence_path"],"anchor_xy_m":p,"native_label_receipt_sha256":l["native_label_receipt_sha256"],"axis_source_reference":axes[*i].reference}),*gap));
            }
        }
        titles.sort_by(|a, b| a.0.total_cmp(&b.0));
        let refs = ids.iter().map(|i| &axes[*i].reference).collect::<Vec<_>>();
        let id = crate::agent_loop::hash(&serde_json::to_vec(&refs).expect("source refs"));
        let transform = hints.and_then(|h| mapping(h, ids, &axes, &located));
        if frame.is_none() {
            if let Some(scope) = perimeter_scope(&axes, bounds, &titles, &axis_labels, hints) {
                scopes.push(scope);
            }
        }
        let mut scope = json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":bounds,"native_axis_segment_count":ids.len(),"actual_axis_references":refs,
            "title_candidates":titles.into_iter().map(|(_,v)|v).collect::<Vec<_>>(),"located_axis_labels":located.iter().map(|(label,rows)|json!({"label":label,"occurrences":rows.iter().map(|(_,v,d)|json!({"source":v,"line_distance_m":d})).collect::<Vec<_>>() })).collect::<Vec<_>>(),
            "nominal_mapping":transform,"native_axis_chain_added_label_witness_count":located.values().flatten().filter(|(_,v,_)| v["native_axis_chain_bubble_witness"].is_object()).count(),"sheet_identity_verified":false});
        if let Some(f) = frame {
            let inv = transpose(f);
            let corners = [
                [bounds[0], bounds[1]],
                [bounds[0], bounds[3]],
                [bounds[2], bounds[1]],
                [bounds[2], bounds[3]],
            ]
            .map(|p| project(inv, p));
            let source_bounds = [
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
            scope["grid_bounds_xy_m"] = json!(source_bounds);
            scope["source_grid_basis"] = json!("native_orthogonal_frame_connected_drawn_axes");
            scope["source_axis_frame"] = json!({"source_to_chart_linear":f,"chart_bounds_xy_m":bounds,"source_bounds_are_bounding_box":true,"unit_scale":1,"physical_registration_verified":false});
            let m = &mut scope["nominal_mapping"];
            if let Ok(local) = serde_json::from_value::<[[f64; 2]; 2]>(m["linear_matrix"].clone()) {
                m["chart_to_reference_linear"] = json!(local);
                m["linear_matrix"] = json!(compose(local, f));
            }
            for key in ["source_anchor_xy_m", "actual_grid_intersection_xy_m"] {
                if let Some(p) = point(&m[key]) {
                    m[key] = json!(project(inv, p));
                }
            }
        }
        scopes.push(scope);
    }
    // When the native intersection grouping cannot associate a real plan
    // title at all, recover four-side frames from actual independent leaders.
    // Preserve original connected/perimeter candidates unchanged on known sheets.
    let has_primary = |s: &Value| {
        s["title_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|t| t["raw_text"].as_str().is_some_and(main_plan_title))
    };
    if frame.is_none()
        && !scopes.iter().any(|s| {
            has_primary(s) && (hints.is_none() || s["nominal_mapping"]["linear_matrix"].is_array())
        })
    {
        let recovered = disconnected::recover(&axes, &labels, hints);
        scopes.extend(recovered);
        if let Some(h) = hints {
            let corners = disconnected::recover_corners(&axes, &scopes, h);
            scopes.extend(corners);
        }
    }
    json!({"schema":"tomoai.dxf-sheet-grid-scopes/1","input_basis":"native source axis segments and actual located source labels; grid bounds are navigation candidates, not verified sheet boundaries","axis_segments":axes.len(),"native_axis_chain_cardinal_segments":axes.iter().filter(|a| !a.native_chain_labels.is_empty()).count(),"actual_orthogonal_intersections":intersections,"axis_segments_without_orthogonal_group":unmatched,"sheet_grid_candidates":scopes,"source_anchor_hints":hints,"measurement_verified":false})
}

// A frame is admitted only from two actual orthogonal native direction families.
// No source line is created or rotated in the inventory itself.
fn rotated_native_frames(directions: &[Value]) -> Vec<[[f64; 2]; 2]> {
    let dirs = directions
        .iter()
        .filter_map(|d| {
            let v = serde_json::from_value::<[f64; 3]>(d["axis_direction"].clone()).ok()?;
            let n = v[0].hypot(v[1]);
            if !n.is_finite() || n <= 0. || v[2].abs() > 1e-8 {
                return None;
            }
            Some([v[0] / n, v[1] / n])
        })
        .collect::<Vec<_>>();
    let mut frames = Vec::<[[f64; 2]; 2]>::new();
    for (i, u) in dirs.iter().enumerate() {
        if u[0].abs() < 1e-8 || u[1].abs() < 1e-8 {
            continue;
        }
        if !dirs
            .iter()
            .skip(i + 1)
            .any(|v| (u[0] * v[0] + u[1] * v[1]).abs() <= 1e-8)
        {
            continue;
        }
        let mut x = *u;
        if x[0] < 0. {
            x = [-x[0], -x[1]];
        }
        if x[1] < 0. {
            x = [-x[1], x[0]];
        }
        let f = [x, [-x[1], x[0]]];
        if !frames
            .iter()
            .any(|old| (old[0][0] - f[0][0]).abs() < 1e-8 && (old[0][1] - f[0][1]).abs() < 1e-8)
        {
            frames.push(f);
        }
    }
    frames
}

/// Bind native bubble/line/label witnesses before the existing scope and
/// owner mapping pass. Geometry still comes from the retained native curve
/// page, including when an authored axis is on a general layer.
pub(super) fn find_scopes_with_native(
    records: &mut [Value],
    curves: &BTreeMap<u64, Vec<(Value, String)>>,
    label_evidence: &Value,
    hints: Option<&SheetAnchorHints>,
    native_report: Option<&Value>,
) -> Value {
    let mut families = 0usize;
    let mut native_lines =
        BTreeMap::<(u64, u64), Vec<(&Value, &Value, &Value, &Value, &Value, usize)>>::new();
    let mut native_directions = Vec::new();
    if let Some(report) = native_report {
        let lines = report["lines"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let native_labels = report["labels"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let key =
            |source: &Value, path: &Value, text: &str| json!([source, path, text]).to_string();
        let labels = label_evidence["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| {
                let r = &l["native_row"];
                Some((
                    key(
                        &r["source"],
                        &r["occurrence_path"],
                        r["display_text"].as_str()?,
                    ),
                    l,
                ))
            })
            .collect::<BTreeMap<_, _>>();
        for family in report["axis_grid"]["families"]
            .as_array()
            .into_iter()
            .flatten()
        {
            families += 1;
            native_directions.push(json!({"axis_direction":family["axis_direction"],"station_direction":family["station_direction"],"axis_count":family["axes"].as_array().map(Vec::len).unwrap_or(0)}));
            for (axis_index, axis) in family["axes"].as_array().into_iter().flatten().enumerate() {
                let Some(name) = axis["label"].as_str() else {
                    continue;
                };
                for w in axis["witnesses"].as_array().into_iter().flatten() {
                    let Some(line) = w["line"].as_u64().and_then(|i| lines.get(i as usize)) else {
                        continue;
                    };
                    let (Some(ord), Some(seg)) =
                        (line["ordinal"].as_u64(), line["segment"].as_u64())
                    else {
                        continue;
                    };
                    for bubble in w["bubbles"].as_array().into_iter().flatten() {
                        let Some(label) = bubble["label"]
                            .as_u64()
                            .and_then(|i| native_labels.get(i as usize))
                        else {
                            continue;
                        };
                        let Some(text) = label["display_text"].as_str() else {
                            continue;
                        };
                        if text.trim() != name {
                            continue;
                        }
                        let Some(original) =
                            labels.get(&key(&label["source"], &label["occurrence_path"], text))
                        else {
                            continue;
                        };
                        native_lines
                            .entry((ord, seg))
                            .or_default()
                            .push((line, *original, bubble, axis, family, axis_index));
                    }
                }
            }
        }
    }
    let mut bound_segments = 0usize;
    let mut promoted_records = 0usize;
    for row in records.iter_mut() {
        let r = &row["source_record_reference"];
        let Some(ord) = r["record"].as_u64() else {
            continue;
        };
        if row["all_record_segments_seen"] != true
            || native_lines
                .range((ord, 0)..=(ord, u64::MAX))
                .next()
                .is_none()
        {
            continue;
        }
        let Some(original_curves) = curves.get(&ord) else {
            continue;
        };
        let mut evidence = Vec::new();
        for (c, pin) in original_curves {
            let Some(seg) = c["segment"].as_u64() else {
                continue;
            };
            let Some(witnesses) = native_lines.get(&(ord, seg)) else {
                continue;
            };
            if c["curve"]["kind"] != "line" {
                continue;
            }
            let (Some(a), Some(b)) = (
                super::xyz(&c["curve"]["start"]),
                super::xyz(&c["curve"]["end"]),
            ) else {
                continue;
            };
            let mut segment_bound = false;
            for (line, label, bubble, axis, family, axis_index) in witnesses {
                if line["source_line"] != r["physical_source_line"]
                    || line["handle"] != r["handle"]
                    || line["source_kind"] != r["entity_kind"]
                    || line["occurrence_path"] != r["occurrence_path"]
                {
                    continue;
                }
                let Ok(ends) = serde_json::from_value::<[[f64; 3]; 2]>(line["endpoints_m"].clone())
                else {
                    continue;
                };
                let close =
                    |p: [f64; 3], q: [f64; 3]| p.iter().zip(q).all(|(x, y)| (x - y).abs() <= 1e-6);
                if !(close(a, ends[0]) && close(b, ends[1])
                    || close(a, ends[1]) && close(b, ends[0]))
                {
                    continue;
                }
                let lr = &label["native_row"];
                let Some(text) = lr["display_text"]
                    .as_str()
                    .and_then(|x| short_axis_name(x.trim()))
                else {
                    continue;
                };
                let Some(p) = point(&lr["nominal_world_anchor_metres"]) else {
                    continue;
                };
                let mut reference = r.clone();
                reference["segment"] = json!(seg);
                reference["native_curve_receipt_sha256"] = json!(pin);
                let adjacent = family["adjacent_spans"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|s| s["from_axis"] == *axis_index || s["to_axis"] == *axis_index)
                    .collect::<Vec<_>>();
                evidence.push(json!({"segment":seg,"source":{"raw_text":text,"source":lr["source"],"occurrence_path":lr["occurrence_path"],"anchor_xy_m":p,"native_label_receipt_sha256":label["native_label_receipt_sha256"],"axis_source_reference":reference,"native_axis_chain_bubble_witness":bubble,"native_axis_chain_station_m":axis["station_m"],"native_axis_chain_family_direction":family["axis_direction"],"native_axis_chain_adjacent_spans":adjacent}}));
                segment_bound = true;
            }
            bound_segments += usize::from(segment_bound);
        }
        if !evidence.is_empty() {
            if row["actual_native_segments_retained_inline"] != true {
                row["actual_native_segments"] = json!(original_curves.iter().map(|(c,p)| json!({"segment":c["segment"],"native_curve_receipt_sha256":p,"curve":c["curve"],"domain":c["domain"]})).collect::<Vec<_>>());
                row["actual_native_segments_retained_inline"] = json!(true);
                promoted_records += 1;
            }
            row["native_axis_chain_labels"] = json!(evidence);
        }
    }
    let mut result = find_scopes(records, label_evidence, hints);
    let frames = rotated_native_frames(&native_directions);
    let mut rotated = 0usize;
    for frame in frames {
        let local = find_scopes_in_frame(records, label_evidence, hints, Some(frame));
        if let Some(scopes) = local["sheet_grid_candidates"].as_array() {
            rotated += scopes.len();
            result["sheet_grid_candidates"]
                .as_array_mut()
                .expect("scope list")
                .extend(scopes.iter().cloned());
        }
    }
    if let Some(report) = native_report {
        let mut relative = relative_native_scopes(report, records, curves, label_evidence, hints);
        relative.extend(dimension_scopes::dimension_scopes(
            report,
            records,
            label_evidence,
            hints,
        ));
        result["native_relative_chain_scope_count"] = json!(relative.len());
        result["sheet_grid_candidates"]
            .as_array_mut()
            .expect("scope list")
            .extend(relative);
    }
    result["native_rotated_scope_count"] = json!(rotated);
    result["native_axis_chain_family_count"] = json!(families);
    result["native_axis_chain_directions"] = json!(native_directions);
    result["native_axis_chain_labelled_segment_count"] = json!(native_lines.len());
    result["native_axis_chain_bound_segment_count"] = json!(bound_segments);
    result["native_axis_chain_promoted_record_count"] = json!(promoted_records);
    result
}

/// Retain an actual two-direction terminal frame even when short drawn stubs
/// do not intersect. No labels, line extensions or owner origin are invented.
fn relative_native_scopes(
    report: &Value,
    records: &mut [Value],
    curves: &BTreeMap<u64, Vec<(Value, String)>>,
    labels: &Value,
    hints: Option<&SheetAnchorHints>,
) -> Vec<Value> {
    let grid = &report["axis_grid"];
    if [
        "unlabeled_opposed_bubble_stations",
        "unlabeled_terminal_witnesses",
    ]
    .iter()
    .all(|k| grid[*k].as_array().map_or(true, Vec::is_empty))
        && grid["families"].as_array().map_or(0, Vec::len) < 2
    {
        return vec![];
    }
    let lines = report["lines"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut requested = BTreeMap::<usize, Vec<Value>>::new();
    let mut families = Vec::<(Value, Vec<Vec<usize>>, bool)>::new();
    for f in grid["families"].as_array().into_iter().flatten() {
        let stations = f["axes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                a["witnesses"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|w| w["line"].as_u64().map(|i| i as usize))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for i in stations.iter().flatten() {
            requested.entry(*i).or_default();
        }
        families.push((f.clone(), stations, false));
    }
    for f in grid["unlabeled_opposed_bubble_stations"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let stations = f["stations"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                a["terminals"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|w| {
                        let i = w["line"].as_u64()? as usize;
                        requested.entry(i).or_default().push(w.clone());
                        Some(i)
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        families.push((f.clone(), stations, true));
    }
    for w in grid["unlabeled_terminal_witnesses"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(i) = w["line"].as_u64() {
            requested.entry(i as usize).or_default().push(w.clone());
        }
    }
    if families.len() < 2 && requested.values().all(Vec::is_empty) {
        return vec![];
    }
    let mut by_record = BTreeMap::<u64, Vec<(usize, &Value)>>::new();
    for i in requested.keys() {
        if let Some(line) = lines.get(*i) {
            if let Some(ord) = line["ordinal"].as_u64() {
                by_record.entry(ord).or_default().push((*i, line));
            }
        }
    }
    let mut bound = BTreeMap::<usize, Value>::new();
    for row in records.iter_mut() {
        let r = &row["source_record_reference"];
        let Some(ord) = r["record"].as_u64() else {
            continue;
        };
        let (Some(rows), Some(cvs)) = (by_record.get(&ord), curves.get(&ord)) else {
            continue;
        };
        if row["all_record_segments_seen"] != true {
            continue;
        }
        let mut witnesses = Vec::new();
        let mut promoted = false;
        for (i, line) in rows {
            if line["source_line"] != r["physical_source_line"]
                || line["handle"] != r["handle"]
                || line["source_kind"] != r["entity_kind"]
                || line["occurrence_path"] != r["occurrence_path"]
            {
                continue;
            }
            let Some((c, pin)) = cvs
                .iter()
                .find(|(c, _)| c["segment"] == line["segment"] && c["curve"]["kind"] == "line")
            else {
                continue;
            };
            let (Some(a), Some(b), Ok(ends)) = (
                super::xyz(&c["curve"]["start"]),
                super::xyz(&c["curve"]["end"]),
                serde_json::from_value::<[[f64; 3]; 2]>(line["endpoints_m"].clone()),
            ) else {
                continue;
            };
            let close =
                |p: [f64; 3], q: [f64; 3]| p.iter().zip(q).all(|(x, y)| (x - y).abs() <= 1e-6);
            if !(close(a, ends[0]) && close(b, ends[1]) || close(a, ends[1]) && close(b, ends[0])) {
                continue;
            }
            let mut reference = r.clone();
            reference["segment"] = c["segment"].clone();
            reference["native_curve_receipt_sha256"] = json!(pin);
            if let Some(raw) = requested.get(i) {
                if !raw.is_empty() {
                    witnesses
                        .push(json!({"axis_source_reference":reference,"native_terminals":raw}));
                }
            }
            bound.insert(*i, reference);
            promoted = true;
        }
        if promoted && row["actual_native_segments_retained_inline"] != true {
            row["actual_native_segments"]=json!(cvs.iter().map(|(c,p)|json!({"segment":c["segment"],"native_curve_receipt_sha256":p,"curve":c["curve"],"domain":c["domain"]})).collect::<Vec<_>>());
            row["actual_native_segments_retained_inline"] = json!(true);
        }
        if !witnesses.is_empty() {
            row["native_unlabeled_terminal_witnesses"] = json!(witnesses);
        }
    }
    let unit = |f: &Value| -> Option<[f64; 2]> {
        let [x, y, z] = serde_json::from_value::<[f64; 3]>(f["axis_direction"].clone()).ok()?;
        let n = x.hypot(y);
        (n > 0. && n.is_finite() && z.abs() < 1e-8).then_some([x / n, y / n])
    };
    let mut scopes = Vec::new();
    for (i, (a, as_, au)) in families.iter().enumerate() {
        for (b, bs, bu) in families.iter().skip(i + 1) {
            let (Some(x), Some(y), Some(az), Some(bz)) = (
                unit(a),
                unit(b),
                a["elevation_m"].as_f64(),
                b["elevation_m"].as_f64(),
            ) else {
                continue;
            };
            if (az - bz).abs() > 1e-6 || (x[0] * y[0] + x[1] * y[1]).abs() > 1e-8 {
                continue;
            }
            let frame = [x, [-x[1], x[0]]];
            let geometry = |stations: &[Vec<usize>],
                            unlabeled: bool,
                            axis: usize|
             -> Option<(Vec<f64>, [f64; 2], Vec<Value>, Vec<Value>)> {
                let mut offsets = Vec::new();
                let mut extent = [f64::INFINITY, f64::NEG_INFINITY];
                let mut refs = Vec::new();
                let mut station_refs = Vec::new();
                for station in stations {
                    let ids = station
                        .iter()
                        .filter(|id| bound.contains_key(*id))
                        .collect::<Vec<_>>();
                    if ids.is_empty() || (unlabeled && (ids.len() != 2 || ids[0] == ids[1])) {
                        continue;
                    }
                    let mut values = Vec::new();
                    let mut members = Vec::new();
                    for id in ids {
                        let ends = serde_json::from_value::<[[f64; 3]; 2]>(
                            lines.get(*id)?["endpoints_m"].clone(),
                        )
                        .ok()?;
                        let p = project(frame, [ends[0][0], ends[0][1]]);
                        let q = project(frame, [ends[1][0], ends[1][1]]);
                        extent[0] = extent[0].min(p[axis]).min(q[axis]);
                        extent[1] = extent[1].max(p[axis]).max(q[axis]);
                        values.push((p[1 - axis] + q[1 - axis]) * 0.5);
                        refs.push(bound.get(id)?.clone());
                        members.push(bound.get(id)?.clone());
                    }
                    let offset = values.iter().sum::<f64>() / values.len() as f64;
                    offsets.push(offset);
                    station_refs
                        .push(json!({"chart_offset_m":offset,"actual_axis_references":members}));
                }
                offsets.sort_by(f64::total_cmp);
                offsets.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
                (offsets.len() >= 2).then_some((offsets, extent, refs, station_refs))
            };
            let (Some((_, xe, _, _)), Some((_, ye, _, _))) =
                (geometry(as_, *au, 0), geometry(bs, *bu, 1))
            else {
                continue;
            };
            // A native family may span several authored plans. Keep only
            // stations covered by the other family's actual finite extent.
            let local = |stations: &[Vec<usize>], axis: usize, extent: [f64; 2]| {
                stations
                    .iter()
                    .map(|station| {
                        station
                            .iter()
                            .copied()
                            .filter(|id| {
                                let Some(line) = lines.get(*id) else {
                                    return false;
                                };
                                let Ok(p) = serde_json::from_value::<[[f64; 3]; 2]>(
                                    line["endpoints_m"].clone(),
                                ) else {
                                    return false;
                                };
                                let a = project(frame, [p[0][0], p[0][1]]);
                                let b = project(frame, [p[1][0], p[1][1]]);
                                let normal = (a[1 - axis] + b[1 - axis]) * 0.5;
                                normal >= extent[0] - 1e-6 && normal <= extent[1] + 1e-6
                            })
                            .collect::<Vec<_>>()
                    })
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            };
            let a_local = local(as_, 0, ye);
            let b_local = local(bs, 1, xe);
            let (Some((ys, xe, mut refs, y_stations)), Some((xs, ye, other, x_stations))) =
                (geometry(&a_local, *au, 0), geometry(&b_local, *bu, 1))
            else {
                continue;
            };
            // Each family must cover at least two opposing stations in its
            // finite terminal extent; projected crossings remain inferred.
            if xs
                .iter()
                .filter(|x| **x >= xe[0] - 1e-6 && **x <= xe[1] + 1e-6)
                .count()
                < 2
                || ys
                    .iter()
                    .filter(|y| **y >= ye[0] - 1e-6 && **y <= ye[1] + 1e-6)
                    .count()
                    < 2
            {
                continue;
            }
            refs.extend(other);
            refs.sort_by_key(|r| r.to_string());
            refs.dedup();
            let bounds = [xs[0], ys[0], *xs.last().unwrap(), *ys.last().unwrap()];
            let corners = [
                [bounds[0], bounds[1]],
                [bounds[0], bounds[3]],
                [bounds[2], bounds[1]],
                [bounds[2], bounds[3]],
            ]
            .map(|p| project(transpose(frame), p));
            let source_bounds = [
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
            let diagonal = (bounds[2] - bounds[0]).hypot(bounds[3] - bounds[1]);
            let titles=labels["labels"].as_array().into_iter().flatten().filter_map(|l|{
                let r=&l["native_row"];let p=point(&r["nominal_world_anchor_metres"])?;let text=r["display_text"].as_str()?;
                let gap=bbox_distance(project(frame,p),bounds);
                (title(text,r["effective_layer"].as_str().unwrap_or(""))&&gap<=diagonal*0.35).then(||json!({"raw_text":text,"anchor_xy_m":p,"source":r["source"],"occurrence_path":r["occurrence_path"],"native_label_receipt_sha256":l["native_label_receipt_sha256"],"distance_to_grid_bounds_m":gap}))
            }).collect::<Vec<_>>();
            let id = crate::agent_loop::hash(&serde_json::to_vec(&refs).expect("source refs"));
            scopes.push(json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":source_bounds,"actual_axis_references":refs,"native_axis_segment_count":refs.len(),"title_candidates":titles,"located_axis_labels":[],"nominal_mapping":null,"source_grid_basis":"native_paired_terminal_relative_frame_candidate","source_axis_frame":{"source_to_chart_linear":frame,"chart_bounds_xy_m":bounds,"source_bounds_are_bounding_box":true,"unit_scale":1,"physical_registration_verified":false},"relative_axis_chain_evidence":{"chart_station_offsets_m":[xs,ys],"chart_stations":[x_stations,y_stations],"native_family_witnesses":[a,b],"axis_intersections_inferred":true,"drawn_intersection_verified":false,"measurement_verified":false},"sheet_identity_verified":false}));
        }
    }
    // Keep one-sided terminal evidence within actual title geometry at real
    // source station scales; never turn a one-sided line into an opposed pair.
    let mut scales = Vec::new();
    if let Some(h) = hints {
        scales.extend([h.x_axis_span_m, h.y_axis_span_m].into_iter().flatten());
    }
    let mut spans = families
        .iter()
        .flat_map(|(f, _, _)| {
            f["adjacent_spans"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["distance_m"].as_f64())
                .chain(
                    f["adjacent_spans_m"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_f64),
                )
        })
        .filter(|x| x.is_finite() && *x > 0.)
        .collect::<Vec<_>>();
    spans.sort_by(f64::total_cmp);
    if let Some(mid) = spans.get(spans.len() / 2) {
        scales.push(*mid);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !scales.is_empty() && !bound.is_empty() {
        let regions =
            crate::dxf_spatial_roi_candidates::adaptive_title_regions(records, labels, &scales);
        scopes.extend(adaptive_axis_scopes(&regions, lines, &bound));
    }
    scopes.sort_by_key(|s| {
        s["sheet_grid_candidate_id"]
            .as_str()
            .unwrap_or("")
            .to_owned()
    });
    scopes.dedup_by(|a, b| a["sheet_grid_candidate_id"] == b["sheet_grid_candidate_id"]);
    scopes
}
/// Finite source-owned spatial hypotheses (including one-sided terminals).
/// They retain all plausible local two-way station evidence without claiming
/// an absolute origin, a drawn crossing, or a resolved title association.
#[cfg(not(target_arch = "wasm32"))]
fn adaptive_axis_scopes(
    regions: &[Value],
    lines: &[Value],
    bound: &BTreeMap<usize, Value>,
) -> Vec<Value> {
    let mut result = Vec::new();
    for region in regions {
        let Ok(b) = serde_json::from_value::<[f64; 4]>(region["bounds_xy_m"].clone()) else {
            continue;
        };
        let members = bound
            .iter()
            .filter_map(|(i, r)| {
                let line = lines.get(*i)?;
                let p =
                    serde_json::from_value::<[[f64; 3]; 2]>(line["endpoints_m"].clone()).ok()?;
                if (0..2).any(|k| p[0][k].max(p[1][k]) < b[k] || p[0][k].min(p[1][k]) > b[k + 2]) {
                    return None;
                }
                let dx = p[1][0] - p[0][0];
                let dy = p[1][1] - p[0][1];
                let n = dx.hypot(dy);
                (n > 0. && (p[0][2] - p[1][2]).abs() < 1e-6).then_some((p, [dx / n, dy / n], r))
            })
            .collect::<Vec<_>>();
        let mut frames = Vec::<[[f64; 2]; 2]>::new();
        for (_, u, _) in &members {
            if !members
                .iter()
                .any(|(_, v, _)| (u[0] * v[0] + u[1] * v[1]).abs() < 1e-8)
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
            let f = [x, [-x[1], x[0]]];
            if !frames
                .iter()
                .any(|o| (o[0][0] - f[0][0]).abs() < 1e-8 && (o[0][1] - f[0][1]).abs() < 1e-8)
            {
                frames.push(f);
            }
        }
        for frame in frames {
            let mut axes = [Vec::<(f64, Value)>::new(), Vec::new()];
            for (p, _, r) in &members {
                let a = project(frame, [p[0][0], p[0][1]]);
                let z = project(frame, [p[1][0], p[1][1]]);
                let (dx, dy) = ((a[0] - z[0]).abs(), (a[1] - z[1]).abs());
                let k = if dx > dy && dy <= 1e-8 * dx.max(1.) {
                    1
                } else if dy > dx && dx <= 1e-8 * dy.max(1.) {
                    0
                } else {
                    continue;
                };
                axes[k].push(((a[k] + z[k]) * 0.5, (*r).clone()));
            }
            let mut stations = [Vec::<Value>::new(), Vec::new()];
            let mut refs = Vec::new();
            for axis in 0..2 {
                axes[axis].sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut i = 0;
                while i < axes[axis].len() {
                    let start = i;
                    i += 1;
                    while i < axes[axis].len()
                        && (axes[axis][i].0 - axes[axis][start].0).abs() < 1e-7
                    {
                        i += 1;
                    }
                    let group = &axes[axis][start..i];
                    let r = group.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>();
                    let offset = group.iter().map(|(x, _)| *x).sum::<f64>() / group.len() as f64;
                    refs.extend(r.iter().cloned());
                    stations[axis]
                        .push(json!({"chart_offset_m":offset,"actual_axis_references":r}));
                }
            }
            if stations.iter().any(|s| s.len() < 2) {
                continue;
            }
            refs.sort_by_key(|r| r.to_string());
            refs.dedup();
            let id = crate::agent_loop::hash(
                &serde_json::to_vec(&json!([refs, b, region["title_candidates"]]))
                    .expect("source refs and actual title region"),
            );
            let bounds = [
                stations[0].first().unwrap()["chart_offset_m"].clone(),
                stations[1].first().unwrap()["chart_offset_m"].clone(),
                stations[0].last().unwrap()["chart_offset_m"].clone(),
                stations[1].last().unwrap()["chart_offset_m"].clone(),
            ];
            result.push(json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":b,"actual_axis_references":refs,"native_axis_segment_count":refs.len(),"title_candidates":region["title_candidates"],"located_axis_labels":[],"nominal_mapping":null,"source_grid_basis":"native_title_local_station_hypothesis","source_axis_frame":{"source_to_chart_linear":frame,"chart_bounds_xy_m":bounds,"source_bounds_are_bounding_box":true,"unit_scale":1,"physical_registration_verified":false},"relative_axis_chain_evidence":{"chart_stations":stations,"axis_intersections_inferred":true,"drawn_intersection_verified":false,"measurement_verified":false,"adaptive_title_region":region},"sheet_identity_verified":false}));
        }
    }
    result
}
#[cfg(test)]
mod pregrid_actual_tests {
    use super::*;
    use std::{fs, path::PathBuf};

    #[test]
    fn native_opposed_unlabeled_stubs_seed_relative_scope_without_drawn_crossings() {
        let mut rows = Vec::new();
        let mut curves = BTreeMap::new();
        let mut lines = Vec::new();
        let mut groups = [Vec::new(), Vec::new()];
        for (axis, stations) in [[0., 4., 11.], [0., 5., 13.]].iter().enumerate() {
            for (j, station) in stations.iter().enumerate() {
                let mut terminals = Vec::new();
                let end = if axis == 0 { 13. } else { 11. };
                for (lo, hi) in [(-2., -1.), (end + 1., end + 2.)] {
                    let (a, b) = if axis == 0 {
                        ([lo, *station, 0.], [hi, *station, 0.])
                    } else {
                        ([*station, lo, 0.], [*station, hi, 0.])
                    };
                    // rotate both families together; stubs never meet.
                    let rotate = |p: [f64; 3]| {
                        [
                            0.8 * p[0] - 0.6 * p[1] + 20.,
                            0.6 * p[0] + 0.8 * p[1] + 40.,
                            p[2],
                        ]
                    };
                    let (a, b) = (rotate(a), rotate(b));
                    let i = lines.len();
                    let reference = json!({"record":i,"physical_source_line":i,"handle":format!("H{i}"),"entity_kind":"LINE","occurrence_path":[],"layer":"GENERAL","native_record_receipt_sha256":"r"});
                    rows.push(json!({"source_record_reference":reference,"all_record_segments_seen":true}));
                    curves.insert(i as u64,vec![(json!({"segment":0,"curve":{"kind":"line","start":{"x":a[0],"y":a[1],"z":a[2]},"end":{"x":b[0],"y":b[1],"z":b[2]}}}),"c".to_owned())]);
                    lines.push(json!({"ordinal":i,"segment":0,"source_line":i,"handle":format!("H{i}"),"source_kind":"LINE","occurrence_path":[],"endpoints_m":[a,b]}));
                    terminals.push(json!({"line":i,"circle":i,"endpoint":0}));
                }
                groups[axis].push(json!({"relative_station_m":station,"station_pair_residual_m":0.,"terminals":terminals,"fixture_ordinal":j}));
            }
        }
        let report = json!({"lines":lines,"axis_grid":{"unlabeled_opposed_bubble_stations":[{"axis_direction":[0.8,0.6,0.],"station_direction":[-0.6,0.8,0.],"elevation_m":0.,"stations":groups[0]},{"axis_direction":[-0.6,0.8,0.],"station_direction":[0.8,0.6,0.],"elevation_m":0.,"stations":groups[1]}]}});
        let scopes = relative_native_scopes(&report, &mut rows, &curves, &json!({}), None);
        assert_eq!(scopes.len(), 1);
        assert_eq!(
            scopes[0]["actual_axis_references"]
                .as_array()
                .unwrap()
                .len(),
            12
        );
        assert_eq!(
            scopes[0]["relative_axis_chain_evidence"]["drawn_intersection_verified"],
            false
        );
        assert!(scopes[0]["nominal_mapping"].is_null());
        assert_eq!(scopes[0]["located_axis_labels"], json!([]));
        let mut partial = report;
        partial["axis_grid"]["unlabeled_opposed_bubble_stations"]
            .as_array_mut()
            .unwrap()
            .pop();
        assert!(relative_native_scopes(&partial, &mut rows, &curves, &json!({}), None).is_empty());
    }
    #[test]
    #[ignore = "retained actual source inventory and native axis report only; no DXF replay"]
    fn actual_retained_title_scope_assembly() {
        let root = PathBuf::from(
            std::env::var_os("TOMOAI_ACTUAL_RETAINED_SOURCE_ROOT").expect("retained source root"),
        );
        let mut chart_sets = Vec::new();
        for source in ["architectural", "structural"] {
            let folder = root.join(format!("{source}-inventory"));
            let mut inventory: Value = serde_json::from_reader(std::io::BufReader::new(
                fs::File::open(folder.join("semantic-inventory.json")).unwrap(),
            ))
            .unwrap();
            let report: Value = serde_json::from_reader(std::io::BufReader::new(
                fs::File::open(folder.join("native-building-evidence.json")).unwrap(),
            ))
            .unwrap();
            assert_eq!(inventory["all_native_pages_read"], true);
            assert_eq!(inventory["geometry_written"], false);
            let mut records = std::mem::take(inventory["semantic_records"].as_array_mut().unwrap());
            let curves = records
                .iter()
                .filter_map(|r| {
                    let ord = r["source_record_reference"]["record"].as_u64()?;
                    let segments = r["actual_native_segments"]
                        .as_array()?
                        .iter()
                        .filter_map(|s| {
                            Some((
                                s.clone(),
                                s["native_curve_receipt_sha256"].as_str()?.to_owned(),
                            ))
                        })
                        .collect::<Vec<_>>();
                    (!segments.is_empty()).then_some((ord, segments))
                })
                .collect::<BTreeMap<_, _>>();
            let hints = serde_json::from_value::<SheetAnchorHints>(
                inventory["sheet_grid_scopes"]["source_anchor_hints"].clone(),
            )
            .ok();
            let mut scopes = relative_native_scopes(
                report.get("report").unwrap_or(&report),
                &mut records,
                &curves,
                &inventory["native_label_evidence"],
                hints.as_ref(),
            );
            scopes.extend(dimension_scopes::dimension_scopes(
                report.get("report").unwrap_or(&report),
                &records,
                &inventory["native_label_evidence"],
                hints.as_ref(),
            ));
            let adaptive = scopes
                .iter()
                .filter(|s| s["source_grid_basis"] == "native_title_local_station_hypothesis")
                .count();
            assert!(scopes.iter().all(|s| s["nominal_mapping"].is_null()
                && s["relative_axis_chain_evidence"]["drawn_intersection_verified"] == false));
            println!("retained {source}: actual_relative_scopes={} adaptive_title_scopes={} source_sha256={}",scopes.len(),adaptive,inventory["source_sha256"]);
            let mut station_scopes = scopes;
            if source == "structural" {
                station_scopes.extend(
                    inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|s| s["relative_axis_chain_evidence"].is_null())
                        .cloned(),
                );
            }
            chart_sets.push(crate::dxf_sheet_registration::retained_scope_station_sets(
                &station_scopes,
                &records,
                &inventory["native_label_evidence"],
                inventory["units"]["metres_per_source_unit"]
                    .as_f64()
                    .unwrap_or(0.),
            ));
        }
        let case_input: Value = serde_json::from_reader(std::io::BufReader::new(
            fs::File::open(root.join("case-input").join("case-inputs.json")).unwrap(),
        ))
        .unwrap();
        let ranking = crate::dxf_sheet_registration::actual_retained_owner_rank(
            &chart_sets[0],
            &chart_sets[1],
            &case_input["owner_hints"],
            0.001,
        );
        println!("actual_retained_owner_rank={}", ranking);
    }
    #[test]
    #[ignore = "independently authored generic mixed-layer axis DXF and actual pinned native CLI"]
    fn actual_native_axis_witnesses_seed_scopes_and_owner_mapping() {
        let drawing = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_PREGRID_DXF").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_NATIVE_CLI").unwrap());
        let native_sha = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_PREGRID_OUT").unwrap());
        fs::create_dir(&out).unwrap();
        let sha = crate::local_cad_source::digest_local_drawing_source(
            &drawing,
            crate::local_cad_source::MAX_LOCAL_DXF_PAGED_SOURCE_BYTES,
        )
        .unwrap();
        let prepared = crate::dxf_prepared_pages::prepare_local_dxf_source_pages(
            &drawing,
            &sha,
            &native,
            &native_sha,
            Some("mm"),
            &out.join("pages"),
        )
        .unwrap();
        let request = json!({"schema":"tomoai.dxf-semantic-inventory-request/1","source_id":"architectural","drawing":drawing,"source_sha256":sha,"native":native,"native_sha256":native_sha,"out":out.join("inventory"),"unit_assumption":"mm","prepared_pages":prepared["prepared"],"time_budget_seconds":120,"build_topology":false,"retain_all_actual_segments":false,"include_native_labels":true,"sheet_anchor_hints":{"x_axis_labels":["1","2"],"y_axis_labels":["A","B"]}});
        let inv = crate::dxf_semantic_inventory::run_inventory_request(
            &serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
        assert_eq!(
            inv["native_building_evidence"]["state"],
            "verified_native_source_candidates"
        );
        let scopes = &inv["sheet_grid_scopes"];
        assert!(
            scopes["native_axis_chain_promoted_record_count"]
                .as_u64()
                .unwrap_or(0)
                > 0
        );
        assert!(
            scopes["native_axis_chain_cardinal_segments"]
                .as_u64()
                .unwrap_or(0)
                >= 4
        );
        assert!(scopes["sheet_grid_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["nominal_mapping"]["linear_matrix"].is_array()
                && s["native_axis_chain_added_label_witness_count"]
                    .as_u64()
                    .unwrap_or(0)
                    >= 4));
        assert_eq!(
            crate::local_cad_source::digest_local_drawing_source(
                &drawing,
                crate::local_cad_source::MAX_LOCAL_DXF_PAGED_SOURCE_BYTES
            )
            .unwrap(),
            sha
        );
        eprintln!(
            "actual native axis bindings {}, scopes {}",
            scopes["native_axis_chain_bound_segment_count"],
            scopes["sheet_grid_candidates"].as_array().unwrap().len()
        );
    }
}

#[cfg(test)]
mod rotated_axis_tests {
    use super::*;
    // Synthetic numeric contract only. The real native mixed-layer fixture is
    // separately exercised by actual_native_axis_witnesses_seed_scopes_and_owner_mapping.
    #[test]
    fn rotated_native_scope_retains_real_source_frame_and_named_crossing() {
        let frame = [[0.8, 0.6], [-0.6, 0.8]];
        let directions = vec![
            json!({"axis_direction":[0.8,0.6,0.]}),
            json!({"axis_direction":[-0.6,0.8,0.]}),
        ];
        assert_eq!(rotated_native_frames(&directions).len(), 1);
        assert!(rotated_native_frames(&directions[..1]).is_empty());
        let source = transpose(frame);
        let authored = [
            ([10., 20.], [10., 25.], "K17"),
            ([14., 20.], [14., 25.], "K18"),
            ([10., 20.], [14., 20.], "Q"),
            ([10., 25.], [14., 25.], "R"),
        ];
        let rows=authored.into_iter().enumerate().map(|(i,(a,b,name))| {
            let a=project(source,a);let b=project(source,b);
            let reference=json!({"record":i+1,"layer":"GENERAL","native_record_receipt_sha256":"unit-record"});
            json!({"source_record_reference":reference,"all_record_segments_seen":true,"actual_native_segments":[{"segment":0,"native_curve_receipt_sha256":"unit-curve","curve":{"kind":"line","start":{"x":a[0],"y":a[1],"z":0.},"end":{"x":b[0],"y":b[1],"z":0.}}}],"native_axis_chain_labels":[{"segment":0,"source":{"raw_text":name,"source":{"line":i},"occurrence_path":[],"anchor_xy_m":a,"native_axis_chain_bubble_witness":{"line":i}}}]})
        }).collect::<Vec<_>>();
        let hints = SheetAnchorHints {
            source_origin_xy_m: None,
            x_axis_labels: ["K17".into(), "K18".into()],
            y_axis_labels: ["Q".into(), "R".into()],
            nominal_position_tolerance_m: Some(1e-6),
            x_axis_span_m: Some(4.),
            y_axis_span_m: Some(5.),
        };
        let result = find_scopes_in_frame(&rows, &json!({"labels":[]}), Some(&hints), Some(frame));
        let scopes = result["sheet_grid_candidates"].as_array().unwrap();
        assert_eq!(scopes.len(), 1);
        let s = &scopes[0];
        assert_eq!(
            s["source_axis_frame"]["source_to_chart_linear"],
            json!(frame)
        );
        let m =
            serde_json::from_value::<[[f64; 2]; 2]>(s["nominal_mapping"]["linear_matrix"].clone())
                .unwrap();
        assert!(m
            .iter()
            .flatten()
            .zip(frame.iter().flatten())
            .all(|(a, b)| (a - b).abs() < 1e-8));
        let anchor = project(source, [10., 20.]);
        let t = serde_json::from_value::<[f64; 2]>(s["nominal_mapping"]["translation_m"].clone())
            .unwrap();
        let origin = project(m, anchor);
        assert!((origin[0] + t[0]).abs() < 1e-8 && (origin[1] + t[1]).abs() < 1e-8);
        // The owner provided both span lengths; actual drawn origin axes are
        // enough if the two directional labels are missing, never if both
        // directional alternatives fit the same actual station distances.
        let mut partial = hints.clone();
        partial.x_axis_labels[1] = "unknown-x".into();
        partial.y_axis_labels[1] = "unknown-y".into();
        let result =
            find_scopes_in_frame(&rows, &json!({"labels":[]}), Some(&partial), Some(frame));
        assert_eq!(
            result["sheet_grid_candidates"][0]["nominal_mapping"]["source_origin_basis"],
            "owner_named_drawn_axis_crossing"
        );
        assert_eq!(
            result["sheet_grid_candidates"][0]["nominal_mapping"]["matches_explicit_origin"],
            false
        );
    }
}
