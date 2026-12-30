//! Resolve repeated associations of one actual title occurrence among already
//! owner-compatible grid scopes. A real duplicate title or tied geometry
//! remains unresolved; this is not physical registration or a sheet identity.
use serde_json::Value;

fn identity(t: &Value) -> Option<(&str, u64, &Value, &str, &str)> {
    let handle = t["source"]["handle"].as_str()?;
    let line = t["source"]["line"].as_u64()?;
    let path = &t["occurrence_path"];
    let hash = t["native_label_receipt_sha256"].as_str()?;
    let raw = t["raw_text"].as_str()?;
    (path.is_array() && hash.len() == 64 && !handle.is_empty() && !raw.is_empty())
        .then_some((handle, line, path, hash, raw))
}

fn distance(scope: &Value, title: &Value) -> Option<f64> {
    let b = scope["grid_bounds_xy_m"].as_array()?;
    let p = title["anchor_xy_m"].as_array()?;
    if b.len() != 4 || p.len() != 2 {
        return None;
    }
    let (x, y) = (p[0].as_f64()?, p[1].as_f64()?);
    let (lo_x, lo_y, hi_x, hi_y) = (
        b[0].as_f64()?,
        b[1].as_f64()?,
        b[2].as_f64()?,
        b[3].as_f64()?,
    );
    if lo_x >= hi_x || lo_y >= hi_y {
        return None;
    }
    let d = (lo_x - x)
        .max(x - hi_x)
        .max(0.)
        .hypot((lo_y - y).max(y - hi_y).max(0.));
    let recorded = title["distance_to_grid_bounds_m"].as_f64()?;
    (d.is_finite() && (d - recorded).abs() <= 1e-6 + d * 1e-9).then_some(d)
}
fn strictly_closer(a: f64, b: f64) -> bool {
    b - a > 1e-6 + b.abs().max(a.abs()) * 1e-9
}

pub(crate) fn resolve_shared_title<'a>(
    matches: &[&'a Value],
    matches_title: impl Fn(&Value) -> bool,
) -> Option<&'a Value> {
    if matches.len() < 2 {
        return None;
    }
    // Each exact title occurrence votes independently. Repeated title-block
    // copies may agree on one frame; two true titles belonging to different
    // frames remain ambiguous.
    let mut votes: Vec<(_, Vec<(usize, f64)>)> = vec![];
    let mut ranked = Vec::new();
    for (index, &scope) in matches.iter().enumerate() {
        let mut local = None;
        for t in scope["title_candidates"]
            .as_array()?
            .iter()
            .filter(|t| matches_title(t))
        {
            let id = identity(t)?;
            let d = distance(scope, t)?;
            if let Some((_, rs)) = votes.iter_mut().find(|(old, _)| *old == id) {
                if let Some(row) = rs.iter_mut().find(|r| r.0 == index) {
                    row.1 = row.1.min(d);
                } else {
                    rs.push((index, d));
                }
            } else {
                votes.push((id, vec![(index, d)]));
            }
            local = Some(local.map_or(d, |v: f64| v.min(d)));
        }
        ranked.push((local?, scope));
    }
    let mut common_winner = None;
    for (_, rows) in &mut votes {
        rows.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (index, d) = *rows.first()?;
        if rows.get(1).is_some_and(|r| !strictly_closer(d, r.1))
            || common_winner.is_some_and(|i| i != index)
        {
            return None;
        }
        common_winner = Some(index);
    }
    let index = common_winner?;
    let winner = matches[index];
    ranked.swap(0, index);
    // A winner must have no competing equally near/nearer actual title; a
    // losing scope must have its own distinct closer title. Merely choosing
    // the nearest of two unrelated grids is not a sufficient association.
    for (i, (d, scope)) in ranked.iter().enumerate() {
        let mut distinct_nearer = false;
        for t in scope["title_candidates"].as_array()? {
            if matches_title(t) {
                continue;
            }
            identity(t)?;
            let other = distance(scope, t)?;
            if i == 0 && !strictly_closer(*d, other) {
                return None;
            }
            if i > 0 && strictly_closer(other, *d) {
                distinct_nearer = true;
            }
        }
        if i > 0 && !distinct_nearer {
            return None;
        }
    }
    Some(winner)
}
/// Autonomous scope interpretation only for different overlapping source-grid
/// extents of one actual title and the same proven nominal frame. Unlike the
/// strict rule, the losing extent need not carry another title. This is a
/// nominal selection assumption, never a new coordinate transformation.
pub(crate) fn infer_same_title_same_nominal_frame<'a>(
    matches: &[&'a Value],
    matches_title: impl Fn(&Value) -> bool,
) -> Option<(&'a Value, Value)> {
    if matches.len() < 2 {
        return None;
    }
    let first = matches[0];
    let fm = &first["nominal_mapping"];
    let mut rank = Vec::new();
    let mut shared_identity = None;
    let first_bounds = first["grid_bounds_xy_m"].as_array()?;
    for &s in matches {
        let m = &s["nominal_mapping"];
        if !matches!(
            m["state"].as_str(),
            Some(
                "nominal_matching_authored_axis_labels"
                    | "nominal_intersection_of_opposed_labelled_source_axis_stubs"
                    | "explicit_origin_and_axis_spans_unique_nominal_mapping"
            )
        ) || !m["linear_matrix"].is_array()
            || !m["translation_m"].is_array()
            || !m["source_anchor_xy_m"].is_array()
            || ["linear_matrix", "translation_m", "source_anchor_xy_m"]
                .iter()
                .any(|k| m[*k] != fm[*k])
        {
            return None;
        }
        let b = s["grid_bounds_xy_m"].as_array()?;
        if b.len() != 4
            || first_bounds.len() != 4
            || !(0..2).all(|i| {
                b[i].as_f64()
                    .zip(first_bounds[i].as_f64())
                    .zip(b[i + 2].as_f64().zip(first_bounds[i + 2].as_f64()))
                    .is_some_and(|((a, c), (h, j))| a.max(c) < h.min(j))
            })
        {
            return None;
        }
        let refs = s["actual_axis_references"].as_array()?;
        if refs.is_empty()
            || refs.iter().any(|r| {
                !r["native_curve_receipt_sha256"]
                    .as_str()
                    .is_some_and(|x| x.len() == 64)
            })
        {
            return None;
        }
        let mut titles = s["title_candidates"]
            .as_array()?
            .iter()
            .filter(|t| matches_title(t));
        let title = titles.next()?;
        if titles.next().is_some() {
            return None;
        }
        let id = identity(title)?;
        if shared_identity.is_some_and(|old| old != id) {
            return None;
        }
        shared_identity = Some(id);
        let d = distance(s, title)?;
        rank.push((d, s, title));
    }
    rank.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (d, winner, title) = *rank.first()?;
    if rank.get(1).is_some_and(|r| !strictly_closer(d, r.0)) {
        return None;
    }
    // Do not steal the actual label from a different, nearer named role.
    for t in winner["title_candidates"]
        .as_array()?
        .iter()
        .filter(|t| !matches_title(t))
    {
        identity(t)?;
        if !strictly_closer(d, distance(winner, t)?) {
            return None;
        }
    }
    Some((
        winner,
        serde_json::json!({"basis":"same_actual_title_same_proven_nominal_frame_unique_nearest_scope","selected_title":title,"same_nominal_mapping":fm,"candidates":rank.iter().map(|(d,s,t)|serde_json::json!({"scope_id":s["sheet_grid_candidate_id"],"actual_title":t,"distance_to_grid_bounds_m":d,"grid_bounds_xy_m":s["grid_bounds_xy_m"],"nominal_mapping_state":s["nominal_mapping"]["state"],"actual_axis_references":s["actual_axis_references"]})).collect::<Vec<_>>() ,"identity_verified":false,"measurement_verified":false}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn title(raw: &str, handle: &str, anchor: [f64; 2], distance: f64) -> Value {
        json!({"raw_text":raw,"source":{"handle":handle,"line":1},"occurrence_path":[],"native_label_receipt_sha256":"0".repeat(64),"anchor_xy_m":anchor,"distance_to_grid_bounds_m":distance})
    }
    #[test]
    fn actual_occurrence_overlap_is_not_independent_title() {
        let a = json!({"grid_bounds_xy_m":[0.,0.,2.,2.],"title_candidates":[title("plan","a",[1.,-1.],1.)]});
        let b = json!({"grid_bounds_xy_m":[3.,0.,5.,2.],"title_candidates":[title("roof","b",[4.,-1.],1.),title("plan","a",[1.,-1.],5f64.sqrt())]});
        let matches = |v: &Value| v["raw_text"] == "plan";
        assert_eq!(resolve_shared_title(&[&a, &b], matches), Some(&a));
        let distinct = json!({"grid_bounds_xy_m":[3.,0.,5.,2.],"title_candidates":[title("plan","c",[4.,-1.],1.)]});
        assert!(resolve_shared_title(&[&a, &distinct], matches).is_none());
        let tied = a.clone();
        assert!(resolve_shared_title(&[&a, &tied], matches).is_none());
        let unrelated = json!({"grid_bounds_xy_m":[3.,0.,5.,2.],"title_candidates":[title("plan","a",[1.,-1.],5f64.sqrt())]});
        assert!(resolve_shared_title(&[&a, &unrelated], matches).is_none());
    }
    #[test]
    fn autonomous_shared_title_same_frame_is_not_unrelated_nearest() {
        let scope = |id: &str, b: Value, d: f64| json!({"sheet_grid_candidate_id":id,"grid_bounds_xy_m":b,"title_candidates":[title("plan","actual",[1.,-1.],d)],"nominal_mapping":{"state":"nominal_matching_authored_axis_labels","linear_matrix":[[1.,0.],[0.,1.]],"translation_m":[0.,0.],"source_anchor_xy_m":[0.,0.]},"actual_axis_references":[{"native_curve_receipt_sha256":"a".repeat(64)}]});
        let close = scope("close", json!([0., 0., 3., 3.]), 1.);
        let farther = scope("far", json!([0., 1., 3., 5.]), 2.);
        let f = |t: &Value| t["raw_text"] == "plan";
        assert!(resolve_shared_title(&[&farther, &close], f).is_none());
        assert_eq!(
            infer_same_title_same_nominal_frame(&[&farther, &close], f)
                .unwrap()
                .0,
            &close
        );
        let mut different = farther.clone();
        different["nominal_mapping"]["translation_m"] = json!([1., 0.]);
        assert!(infer_same_title_same_nominal_frame(&[&different, &close], f).is_none());
        let mut different_title = farther.clone();
        different_title["title_candidates"][0]["source"]["handle"] = json!("different");
        assert!(infer_same_title_same_nominal_frame(&[&different_title, &close], f).is_none());
        assert!(infer_same_title_same_nominal_frame(&[&close, &close], f).is_none());
    }
}
