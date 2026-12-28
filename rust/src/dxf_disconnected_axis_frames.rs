//! Four independently terminated source grid sides. Neither the virtual grid
//! intersection nor a sheet identity is a native CAD entity or a survey.
use super::{
    bbox_distance, endpoint_label, label_text, main_plan_title, mapping, title, Axis,
    SheetAnchorHints,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct Stub<'a> {
    axis: usize,
    side: f64,
    end: f64,
    inner: f64,
    name: String,
    label: &'a Value,
    row: &'a Value,
    anchor: [f64; 2],
    residual: f64,
}
#[derive(Clone)]
struct Pair {
    dir: usize,
    left: usize,
    right: usize,
    gap: f64,
    offsets: [f64; 2],
    inner: [f64; 2],
    matched: usize,
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}
fn pair_runs(axes: &[Axis], runs: &[Vec<Stub<'_>>]) -> Vec<Pair> {
    let mut pairs = Vec::new();
    for (i, left) in runs.iter().enumerate() {
        if left[0].side >= 0. {
            continue;
        }
        for (j, right) in runs.iter().enumerate() {
            if right[0].side <= 0. || axes[left[0].axis].a != axes[right[0].axis].a {
                continue;
            }
            let lo = left.iter().map(|s| s.inner).max_by(f64::total_cmp).unwrap();
            let hi = right
                .iter()
                .map(|s| s.inner)
                .min_by(f64::total_cmp)
                .unwrap();
            if hi <= lo {
                continue;
            }
            let matched = left
                .iter()
                .filter_map(|a| {
                    right
                        .iter()
                        .find(|b| {
                            a.name == b.name
                                && (axes[a.axis].offset - axes[b.axis].offset).abs() <= 0.001
                        })
                        .map(|b| (a, b))
                })
                .collect::<Vec<_>>();
            if matched.len() < 3 || matched.len() * 5 < left.len().min(right.len()) * 4 {
                continue;
            }
            let min = matched
                .iter()
                .map(|(a, _)| axes[a.axis].offset)
                .min_by(f64::total_cmp)
                .unwrap();
            let max = matched
                .iter()
                .map(|(a, _)| axes[a.axis].offset)
                .max_by(f64::total_cmp)
                .unwrap();
            pairs.push(Pair {
                dir: axes[left[0].axis].a,
                left: i,
                right: j,
                gap: hi - lo,
                offsets: [min, max],
                inner: [lo, hi],
                matched: matched.len(),
            });
        }
    }
    pairs
        .iter()
        .filter(|p| {
            !pairs.iter().any(|q| {
                q.left == p.left && q.right != p.right && (q.gap < p.gap || near(q.gap, p.gap))
                    || q.right == p.right
                        && q.left != p.left
                        && (q.gap < p.gap || near(q.gap, p.gap))
            })
        })
        .cloned()
        .collect()
}
fn rows<'a>(axes: &[Axis], labels: &'a [(&Value, &Value, [f64; 2])]) -> Vec<Vec<Stub<'a>>> {
    let mut stubs = Vec::new();
    for (i, a) in axes.iter().enumerate() {
        for (side, end, inner) in [(-1., a.lo, a.hi), (1., a.hi, a.lo)] {
            if let Some((l, r, p, d)) = endpoint_label(a, side, labels) {
                if let Some(name) = label_text(r) {
                    stubs.push(Stub {
                        axis: i,
                        side,
                        end,
                        inner,
                        name: name.into(),
                        label: l,
                        row: r,
                        anchor: p,
                        residual: d,
                    });
                }
            }
        }
    }
    stubs.sort_by(|a, b| {
        axes[a.axis]
            .a
            .cmp(&axes[b.axis].a)
            .then(a.side.total_cmp(&b.side))
            .then(a.end.total_cmp(&b.end))
    });
    let mut groups: Vec<Vec<Stub<'a>>> = Vec::new();
    for s in stubs {
        if let Some(g) = groups.last_mut().filter(|g| {
            axes[g[0].axis].a == axes[s.axis].a
                && g[0].side == s.side
                && (g[0].end - s.end).abs() <= 1e-5
        }) {
            g.push(s);
        } else {
            groups.push(vec![s]);
        }
    }
    let mut runs = Vec::new();
    for mut g in groups {
        g.sort_by(|a, b| {
            axes[a.axis]
                .offset
                .total_cmp(&axes[b.axis].offset)
                .then(a.residual.total_cmp(&b.residual))
        });
        g.dedup_by(|a, b| near(axes[a.axis].offset, axes[b.axis].offset));
        if g.len() < 3 {
            continue;
        }
        let mut gaps = g
            .windows(2)
            .map(|w| axes[w[1].axis].offset - axes[w[0].axis].offset)
            .collect::<Vec<_>>();
        gaps.sort_by(f64::total_cmp);
        let gap = gaps[gaps.len() / 2];
        let mut block: Vec<Stub<'a>> = Vec::new();
        let mut names = BTreeSet::new();
        for a in g {
            if block.last().is_some_and(|b| {
                names.contains(&a.name)
                    || axes[a.axis].offset - axes[b.axis].offset > (gap * 3.).max(1.)
            }) {
                if block.len() >= 3 {
                    runs.push(std::mem::take(&mut block));
                } else {
                    block.clear();
                }
                names.clear();
            }
            names.insert(a.name.clone());
            block.push(a);
        }
        if block.len() >= 3 {
            runs.push(block);
        }
    }
    runs
}
fn inside(a: [f64; 2], b: [f64; 2]) -> bool {
    a[0] >= b[0] - 1e-6 && a[1] <= b[1] + 1e-6
}
fn same_bounds(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| near(*x, *y))
}
pub(super) fn recover(
    axes: &[Axis],
    labels: &[(&Value, &Value, [f64; 2])],
    hints: Option<&SheetAnchorHints>,
) -> Vec<Value> {
    let axis_labels = labels
        .iter()
        .filter(|(_, r, _)| label_text(r).is_some())
        .copied()
        .collect::<Vec<_>>();
    let runs = rows(axes, &axis_labels);
    let pairs = pair_runs(axes, &runs);
    let mut frames: Vec<([f64; 4], BTreeSet<usize>, usize)> = vec![];
    for h in pairs.iter().filter(|x| x.dir == 0) {
        for v in pairs.iter().filter(|x| x.dir == 1) {
            if !inside(v.offsets, h.inner) || !inside(h.offsets, v.inner) {
                continue;
            }
            let b = [h.inner[0], v.inner[0], h.inner[1], v.inner[1]];
            let ids = [h.left, h.right, v.left, v.right];
            let score = h.matched + v.matched;
            if let Some(f) = frames.iter_mut().find(|f| same_bounds(&f.0, &b)) {
                f.1.extend(ids);
                f.2 = f.2.max(score);
            } else {
                frames.push((b, ids.into_iter().collect(), score));
            }
        }
    }
    let mut result = Vec::new();
    for (b, rids, score) in frames {
        let mut located = BTreeMap::<String, Vec<(usize, Value, f64)>>::new();
        let mut ids = BTreeSet::new();
        // Single-ended extra labels on one of the four confirmed sides remain
        // source evidence; they are not invented counterparts. A repeated label on
        // conflicting offsets is retained and cannot make a unique owner mapping.
        for id in &rids {
            for s in &runs[*id] {
                let a = &axes[s.axis];
                let k = 1 - a.a;
                if a.offset < b[k] - 1e-6 || a.offset > b[k + 2] + 1e-6 {
                    continue;
                }
                ids.insert(s.axis);
                let entry = located.entry(s.name.clone()).or_default();
                if !entry.iter().any(|(i, v, _)| {
                    *i == s.axis
                        && v["source"] == s.row["source"]
                        && v["occurrence_path"] == s.row["occurrence_path"]
                }) {
                    entry.push((s.axis,json!({"raw_text":s.name,"source":s.row["source"],"occurrence_path":s.row["occurrence_path"],"anchor_xy_m":s.anchor,"native_label_receipt_sha256":s.label["native_label_receipt_sha256"],"axis_source_reference":a.reference}),s.residual));
                }
            }
        }
        let diagonal = (b[2] - b[0]).hypot(b[3] - b[1]);
        let mut titles = vec![];
        for (l, r, p) in labels {
            let text = r["display_text"].as_str().unwrap_or("");
            let dist = bbox_distance(*p, b);
            if dist <= diagonal * 0.35
                && title(text, r["effective_layer"].as_str().unwrap_or(""))
                && main_plan_title(text)
            {
                titles.push((dist,json!({"raw_text":text,"anchor_xy_m":p,"native_label_receipt_sha256":l["native_label_receipt_sha256"],"source":r["source"],"occurrence_path":r["occurrence_path"],"layer":r["effective_layer"],"distance_to_grid_bounds_m":dist})));
            }
        }
        titles.sort_by(|a, b| a.0.total_cmp(&b.0));
        let ids = ids.into_iter().collect::<Vec<_>>();
        let refs = ids.iter().map(|i| &axes[*i].reference).collect::<Vec<_>>();
        let id = crate::agent_loop::hash(&serde_json::to_vec(&refs).expect("actual axis refs"));
        let transform = hints.and_then(|h| {
            // For a nominal source-owner match require named true stubs and explicit
            // requested spans; no arbitrary layout inference or mirrored axes.
            let tol = h.nominal_position_tolerance_m.unwrap_or(0.01);
            for (names, span) in [
                (&h.x_axis_labels, h.x_axis_span_m),
                (&h.y_axis_labels, h.y_axis_span_m),
            ] {
                let span = span?;
                let first = located.get(&names[0])?.first()?.0;
                let second = located.get(&names[1])?.first()?.0;
                if ((axes[first].offset - axes[second].offset).abs() - span).abs() > tol {
                    return None;
                }
            }
            let mut m = mapping(h, &ids, axes, &located)?;
            if !m["linear_matrix"].is_array() {
                return None;
            }
            m["nominal_extended_axis_intersection_xy_m"] =
                m["actual_grid_intersection_xy_m"].take();
            m["state"] = json!("nominal_intersection_of_four_sided_labelled_source_axes");
            m["drawn_axis_intersection_verified"] = json!(false);
            Some(m)
        });
        result.push(json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":b,"native_axis_segment_count":ids.len(),"actual_axis_references":refs,"title_candidates":titles.into_iter().map(|(_,v)|v).collect::<Vec<_>>(),"located_axis_labels":located.iter().map(|(label,rows)|json!({"label":label,"occurrences":rows.iter().map(|(_,v,d)|json!({"source":v,"line_distance_m":d})).collect::<Vec<_>>() })).collect::<Vec<_>>(),"nominal_mapping":transform,"sheet_identity_verified":false,"source_grid_basis":"four_sided_labelled_axis_stub_frame","drawn_axis_intersection_verified":false,"opposed_match_count":score,"independent_edge_run_count":rids.len()}));
    }
    result
}

// If an owner's explicit X/Y pair is split into two nearby orthogonal border
// strips, prove the nominal corner independently of four-side completeness.
// Matching text is source context only: both actual title locators remain.
pub(super) fn recover_corners(axes: &[Axis], scopes: &[Value], h: &SheetAnchorHints) -> Vec<Value> {
    let mut result = Vec::new();
    for (i, a) in scopes.iter().enumerate() {
        for b in scopes.iter().skip(i + 1) {
            let Some(ta) = a["title_candidates"].as_array().and_then(|t| t.first()) else {
                continue;
            };
            let Some(tb) = b["title_candidates"].as_array().and_then(|t| t.first()) else {
                continue;
            };
            let Some(text) = ta["raw_text"].as_str() else {
                continue;
            };
            if !main_plan_title(text) || tb["raw_text"] != text {
                continue;
            }
            let Ok(ba) = serde_json::from_value::<[f64; 4]>(a["grid_bounds_xy_m"].clone()) else {
                continue;
            };
            let Ok(bb) = serde_json::from_value::<[f64; 4]>(b["grid_bounds_xy_m"].clone()) else {
                continue;
            };
            let sa = [ba[2] - ba[0], ba[3] - ba[1]];
            let sb = [bb[2] - bb[0], bb[3] - bb[1]];
            let la = usize::from(sa[1] > sa[0]);
            let lb = usize::from(sb[1] > sb[0]);
            if la == lb
                || sa[1 - la] <= 0.
                || sb[1 - lb] <= 0.
                || sa[la] < sa[1 - la] * 4.
                || sb[lb] < sb[1 - lb] * 4.
            {
                continue;
            }
            let band = sa[1 - la].min(sb[1 - lb]);
            let gap = |k: usize| (ba[k] - bb[k + 2]).max(bb[k] - ba[k + 2]).max(0.);
            let overlap = |k: usize| (ba[k + 2].min(bb[k + 2]) - ba[k].max(bb[k])).max(0.);
            if gap(0) > band * 0.5
                || gap(1) > band * 0.5
                || overlap(0) > band * 0.25
                || overlap(1) > band * 0.25
            {
                continue;
            }
            let groups = |s: &Value| {
                s["located_axis_labels"]
                    .as_array()
                    .map(|ls| {
                        ls.iter()
                            .filter_map(|v| Some(v["label"].as_str()?.to_owned()))
                            .collect::<BTreeSet<_>>()
                    })
                    .unwrap_or_default()
            };
            let na = groups(a);
            let nb = groups(b);
            let both =
                |names: &[String; 2], v: &BTreeSet<String>| names.iter().all(|n| v.contains(n));
            if !((both(&h.x_axis_labels, &na) && both(&h.y_axis_labels, &nb))
                || (both(&h.x_axis_labels, &nb) && both(&h.y_axis_labels, &na)))
            {
                continue;
            }
            let mut ids = BTreeSet::new();
            let mut located = BTreeMap::<String, Vec<(usize, Value, f64)>>::new();
            for s in [a, b] {
                for r in s["actual_axis_references"].as_array().into_iter().flatten() {
                    if let Some(ix) = axes.iter().position(|x| x.reference == *r) {
                        ids.insert(ix);
                    }
                }
                for v in s["located_axis_labels"].as_array().into_iter().flatten() {
                    let Some(name) = v["label"].as_str() else {
                        continue;
                    };
                    for o in v["occurrences"].as_array().into_iter().flatten() {
                        let src = &o["source"];
                        if let Some(ix) = axes
                            .iter()
                            .position(|x| x.reference == src["axis_source_reference"])
                        {
                            located.entry(name.into()).or_default().push((
                                ix,
                                src.clone(),
                                o["line_distance_m"].as_f64().unwrap_or(0.),
                            ));
                        }
                    }
                }
            }
            let ids = ids.into_iter().collect::<Vec<_>>();
            let span_ok = |names: &[String; 2], span: Option<f64>| -> Option<bool> {
                let x = located.get(&names[0])?.first()?.0;
                let y = located.get(&names[1])?.first()?.0;
                Some(
                    ((axes[x].offset - axes[y].offset).abs() - span?).abs()
                        <= h.nominal_position_tolerance_m.unwrap_or(0.01),
                )
            };
            if span_ok(&h.x_axis_labels, h.x_axis_span_m) != Some(true)
                || span_ok(&h.y_axis_labels, h.y_axis_span_m) != Some(true)
            {
                continue;
            }
            let Some(mut map) = mapping(h, &ids, axes, &located) else {
                continue;
            };
            if !map["linear_matrix"].is_array() {
                continue;
            }
            map["nominal_extended_axis_intersection_xy_m"] =
                map["actual_grid_intersection_xy_m"].take();
            map["state"] = json!("nominal_corner_of_adjacent_orthogonal_source_strips");
            map["drawn_axis_intersection_verified"] = json!(false);
            let bounds = [
                ba[0].min(bb[0]),
                ba[1].min(bb[1]),
                ba[2].max(bb[2]),
                ba[3].max(bb[3]),
            ];
            let mut titles = vec![ta.clone(), tb.clone()];
            for t in &mut titles {
                if let Some(p) = super::point(&t["anchor_xy_m"]) {
                    t["distance_to_grid_bounds_m"] = json!(bbox_distance(p, bounds));
                }
            }
            titles.sort_by(|a, b| {
                a["distance_to_grid_bounds_m"]
                    .as_f64()
                    .unwrap_or(f64::INFINITY)
                    .total_cmp(
                        &b["distance_to_grid_bounds_m"]
                            .as_f64()
                            .unwrap_or(f64::INFINITY),
                    )
            });
            let refs = ids.iter().map(|i| &axes[*i].reference).collect::<Vec<_>>();
            let id = crate::agent_loop::hash(&serde_json::to_vec(&refs).expect("actual axis refs"));
            result.push(json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":bounds,"native_axis_segment_count":ids.len(),"actual_axis_references":refs,"title_candidates":titles,"located_axis_labels":located.iter().map(|(label,rows)|json!({"label":label,"occurrences":rows.iter().map(|(_,v,d)|json!({"source":v,"line_distance_m":d})).collect::<Vec<_>>() })).collect::<Vec<_>>(),"nominal_mapping":map,"source_grid_basis":"adjacent_orthogonal_labelled_strip_corner","parent_scope_ids":[a["sheet_grid_candidate_id"],b["sheet_grid_candidate_id"]],"corner_source_gap_m":[gap(0),gap(1)],"sheet_identity_verified":false,"four_sided_frame_verified":false,"drawn_axis_intersection_verified":false}));
        }
    }
    result
}
