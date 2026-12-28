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
}
