//! Actual localized source label dimension candidates. A text alone is not
//! a proven element relationship; preserve the original native receipt.
use regex::Regex;
use serde_json::{json, Value};
#[derive(Clone)]
pub(super) struct Dimension {
    class: &'static str,
    width_mm: Option<i64>,
    height_mm: i64,
    anchor_world_mm: [f64; 2],
    evidence: Value,
}
pub(super) fn candidates(inventory: &Value, scope: &Value, mapping: &Value) -> Vec<Dimension> {
    let Some(bounds) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()).ok()
    else {
        return vec![];
    };
    let Some(m) = serde_json::from_value::<[[f64; 2]; 2]>(mapping["linear_matrix"].clone()).ok()
    else {
        return vec![];
    };
    let Some(t) = serde_json::from_value::<[f64; 2]>(mapping["translation_m"].clone()).ok() else {
        return vec![];
    };
    let section = Regex::new(r"(?i)\b([0-9]{2,4})\s*[x×]\s*([0-9]{2,4})\b").expect("static regex");
    let thickness =
        Regex::new(r"(?i)(?:\bh\s*=|板厚\s*[:：=]?|slab\s*thickness\s*[:=]?)\s*([0-9]{2,4})")
            .expect("static regex");
    let mut out = Vec::new();
    for row in inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let actual = &row["native_row"];
        let Some(text) = actual["display_text"].as_str() else {
            continue;
        };
        let layer = actual["effective_layer"].as_str().unwrap_or("");
        let upper = layer.to_uppercase();
        let Some(a) =
            serde_json::from_value::<[f64; 3]>(actual["nominal_world_anchor_metres"].clone()).ok()
        else {
            continue;
        };
        if a[0] < bounds[0] || a[0] > bounds[2] || a[1] < bounds[1] || a[1] > bounds[3] {
            continue;
        }
        let parsed = if layer.contains("梁") || upper.contains("BEAM") {
            section.captures(text).and_then(|c| {
                Some((
                    "beam",
                    Some(c.get(1)?.as_str().parse::<i64>().ok()?),
                    c.get(2)?.as_str().parse::<i64>().ok()?,
                ))
            })
        } else if layer.contains("板厚") || upper.contains("SLAB") || text.contains("板厚") {
            thickness
                .captures(text)
                .and_then(|c| Some(("slab", None, c.get(1)?.as_str().parse::<i64>().ok()?)))
        } else {
            None
        };
        let Some((class, width, height)) =
            parsed.filter(|(_, w, h)| *h > 0 && w.map_or(true, |w| w > 0))
        else {
            continue;
        };
        let p = [
            (m[0][0] * a[0] + m[0][1] * a[1] + t[0]) * 1000.,
            (m[1][0] * a[0] + m[1][1] * a[1] + t[1]) * 1000.,
        ];
        out.push(Dimension{class,width_mm:width,height_mm:height,anchor_world_mm:p,evidence:json!({"basis":"actual_native_source_dimension_text_candidate","source_id":inventory["source_id"],"source_sha256":inventory["source_sha256"],"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"native_label_receipt_sha256":row["native_label_receipt_sha256"],"raw_text":text,"layer":layer,"source":actual["source"],"occurrence_path":actual["occurrence_path"],"world_anchor_nominal_mm":p,"width_mm":width,"height_mm":height})});
    }
    out
}
pub(super) fn choose(
    class: &str,
    rect: [[i64; 2]; 2],
    candidates: &[Dimension],
) -> Option<(i64, Value)> {
    let width = (rect[1][0] - rect[0][0]).min(rect[1][1] - rect[0][1]);
    let mut matches = candidates
        .iter()
        .filter_map(|d| {
            if d.class != class || d.width_mm.is_some_and(|w| (w - width).abs() > 1) {
                return None;
            }
            let dx = (rect[0][0] as f64 - d.anchor_world_mm[0])
                .max(0.)
                .max(d.anchor_world_mm[0] - rect[1][0] as f64);
            let dy = (rect[0][1] as f64 - d.anchor_world_mm[1])
                .max(0.)
                .max(d.anchor_world_mm[1] - rect[1][1] as f64);
            let distance = dx.hypot(dy);
            // Keep nominal localized dimensions when in the outline or near an
            // observed matching-width beam. Unrelated labels are not propagated.
            let limit = if class == "slab" {
                1.
            } else {
                (width as f64 * 2.).max(100.)
            };
            (distance <= limit).then_some((d, distance))
        })
        .collect::<Vec<_>>();
    matches.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (d, dist) = *matches.first()?;
    if matches
        .iter()
        .skip(1)
        .any(|(other, distance)| other.height_mm != d.height_mm && (*distance - dist).abs() <= 50.)
    {
        return None;
    }
    let mut evidence = d.evidence.clone();
    evidence["nominal_distance_to_candidate_mm"] = json!(dist);
    evidence["relationship_verified"] = json!(false);
    Some((d.height_mm, evidence))
}

pub(super) fn beam_width_evidence(
    candidates: &[Dimension],
) -> std::collections::BTreeMap<i64, Value> {
    let mut by_width = std::collections::BTreeMap::<i64, Vec<Value>>::new();
    for d in candidates {
        if d.class == "beam" {
            if let Some(w) = d.width_mm {
                by_width.entry(w).or_default().push(d.evidence.clone());
            }
        }
    }
    by_width.into_iter().map(|(w,v)|(w,json!({"width_mm":w,"actual_label_count":v.len(),"representative_actual_label":v[0],"localized_to_this_member_verified":false}))).collect()
}
