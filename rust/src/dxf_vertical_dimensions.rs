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
    world_axis: Option<usize>,
    in_place_annotation: bool,
    assigned_beam: Option<String>,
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
    let structural_plan = scope["title_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|t| {
            let raw = t["raw_text"].as_str().unwrap_or("");
            let l = raw.to_ascii_lowercase();
            (raw.contains("\u{7ed3}\u{6784}")
                || raw.contains("\u{6881}")
                || l.contains("structur")
                || l.contains("beam"))
                && (raw.contains("\u{5e73}\u{9762}") || l.contains("plan"))
                && !raw.contains("\u{539f}\u{70b9}")
                && !l.contains("origin")
                && !l.contains("detail")
                && !l.contains("section")
                && !raw.contains("\u{5256}\u{9762}")
        });
    // Standard explicit beam designation with section dimensions, also when
    // the author uses a shared annotation layer rather than a beam-only layer.
    let beam_mark=Regex::new(r"(?i)^\s*(?:W?KL|LL|XL|JL|DL|GL|TL|L|BEAM)\s*[-_]?\s*[0-9]+[a-z0-9-]*\s+(?:[0-9]{2,4})\s*[x\u{00d7}]\s*(?:[0-9]{2,4})(?:\s|$)").unwrap();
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
        let explicit_shared_beam_mark = structural_plan
            && beam_mark.is_match(text)
            && (inventory["units"]["metres_per_source_unit"].as_f64() == Some(0.001)
                || text.to_ascii_lowercase().contains("mm"));
        let parsed = if layer.contains("梁") || upper.contains("BEAM") || explicit_shared_beam_mark
        {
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
        let world_axis = serde_json::from_value::<[f64; 3]>(
            actual["direction_evidence"]["world_text_or_baseline_direction"].clone(),
        )
        .ok()
        .and_then(|d| {
            let v = [
                m[0][0] * d[0] + m[0][1] * d[1],
                m[1][0] * d[0] + m[1][1] * d[1],
            ];
            if v[0].abs() > 0.999999 && v[1].abs() < 1e-6 {
                Some(0)
            } else if v[1].abs() > 0.999999 && v[0].abs() < 1e-6 {
                Some(1)
            } else {
                None
            }
        });
        let in_place_annotation = layer.contains("原位")
            || upper.contains("IN-PLACE")
            || upper.contains("IN_PLACE")
            || (upper.contains("BEAM") && upper.contains("DIM") && upper.contains("LOCAL"));
        out.push(Dimension{class,width_mm:width,height_mm:height,anchor_world_mm:p,world_axis,in_place_annotation,assigned_beam:None,evidence:json!({"basis":"actual_native_source_dimension_text_candidate","source_id":inventory["source_id"],"source_sha256":inventory["source_sha256"],"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"native_label_receipt_sha256":row["native_label_receipt_sha256"],"raw_text":text,"layer":layer,"source":actual["source"],"occurrence_path":actual["occurrence_path"],"world_anchor_nominal_mm":p,"width_mm":width,"height_mm":height,"actual_source_text_direction":actual["direction_evidence"],"nominal_registered_axis":world_axis,"actual_structural_plan_explicit_beam_mark":explicit_shared_beam_mark,"in_place_annotation":in_place_annotation})});
    }
    out
}
pub(super) fn choose(
    class: &str,
    rect: [[i64; 2]; 2],
    candidates: &[Dimension],
    candidate_id: &str,
) -> Option<(i64, Value)> {
    if class == "foundation" {
        let rows = candidates
            .iter()
            .filter(|d| d.class == "foundation")
            .collect::<Vec<_>>();
        let first = rows.first()?;
        if rows.iter().all(|r| r.height_mm == first.height_mm) {
            return Some((first.height_mm, first.evidence.clone()));
        }
        return None;
    }
    let width = (rect[1][0] - rect[0][0]).min(rect[1][1] - rect[0][1]);
    let mut matches = candidates
        .iter()
        .filter_map(|d| {
            if d.class != class || d.width_mm.is_some_and(|w| (w - width).abs() > 1) {
                return None;
            }
            if class == "beam" && d.world_axis.is_some() {
                if d.assigned_beam.as_deref() != Some(candidate_id) {
                    return None;
                }
                return Some((
                    d,
                    d.evidence["nominal_association_distance_mm"]
                        .as_f64()
                        .unwrap_or(0.),
                ));
            }
            if d.class != class {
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
    if matches
        .iter()
        .any(|(d, _)| d.in_place_annotation && d.assigned_beam.is_some())
    {
        matches.retain(|(d, _)| d.in_place_annotation && d.assigned_beam.is_some());
    }
    matches.sort_by(|a, b| a.1.total_cmp(&b.1));
    let (d, dist) = *matches.first()?;
    if matches.iter().skip(1).any(|(other, distance)| {
        other.height_mm != d.height_mm
            && (d.in_place_annotation && other.in_place_annotation && d.assigned_beam.is_some()
                || (*distance - dist).abs() <= 50.)
    }) {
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

/// Bind each authored oriented structural section label to at most one actual
/// matching-width span. The local observed row spacing permits off-axis annotation
/// without treating every nearby perpendicular beam as a match.
pub(super) fn bind_oriented_beam_annotations(
    labels: &mut [Dimension],
    beams: &[(String, [[i64; 2]; 2])],
) {
    for d in labels
        .iter_mut()
        .filter(|d| d.class == "beam" && d.world_axis.is_some())
    {
        let axis = d.world_axis.unwrap();
        let cross = 1 - axis;
        let Some(width) = d.width_mm else {
            continue;
        };
        let mut candidates = Vec::new();
        for (id, rect) in beams {
            if (rect[1][cross] - rect[0][cross] - width).abs() > 1
                || rect[1][axis] - rect[0][axis] <= width
            {
                continue;
            }
            let along = (rect[0][axis] as f64 - d.anchor_world_mm[axis])
                .max(0.)
                .max(d.anchor_world_mm[axis] - rect[1][axis] as f64);
            if along > width as f64 {
                continue;
            }
            let across = (rect[0][cross] as f64 - d.anchor_world_mm[cross])
                .max(0.)
                .max(d.anchor_world_mm[cross] - rect[1][cross] as f64);
            let centre = (rect[0][cross] + rect[1][cross]) as f64 * 0.5;
            candidates.push((across + 2. * along, across, along, centre, id));
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some((cost, across, along, centre, id)) = candidates.first().copied() else {
            continue;
        };
        if candidates.get(1).is_some_and(|c| c.0 - cost <= 1.) {
            continue;
        }
        let pitch = candidates
            .iter()
            .map(|c| (c.3 - centre).abs())
            .filter(|p| *p > 1.)
            .min_by(f64::total_cmp);
        let allowed = (2. * width as f64).max(pitch.map_or(0., |p| p * 0.5));
        if across > allowed {
            continue;
        }
        d.assigned_beam = Some(id.clone());
        d.evidence["nominal_association_distance_mm"] = json!(across.hypot(along));
        d.evidence["nominal_transverse_distance_mm"] = json!(across);
        d.evidence["nominal_longitudinal_distance_mm"] = json!(along);
        d.evidence["actual_competing_beam_count"] = json!(candidates.len().saturating_sub(1));
        d.evidence["nominal_adjacent_compatible_beam_pitch_mm"] = json!(pitch);
        d.evidence["association_basis"] =
            json!("actual_text_baseline_axis_width_and_unique_local_source_span");
    }
}

/// Explicit raft default note near the actual foundation sheet title.
pub(super) fn foundation_notes(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
) -> Vec<Dimension> {
    let re = Regex::new(r"(?i)(?:筏板厚度为|筏板厚度|raft thickness(?: is| =)?\s*)(\d{2,5})\s*mm")
        .unwrap();
    let Some(title) = scope["title_candidates"].as_array().and_then(|r| {
        r.iter().find(|r| {
            r["raw_text"].as_str().is_some_and(|s| {
                s.contains("基础") || s.to_ascii_lowercase().contains("foundation")
            })
        })
    }) else {
        return vec![];
    };
    let Some(anchor) = serde_json::from_value::<[f64; 2]>(title["anchor_xy_m"].clone()).ok() else {
        return vec![];
    };
    let Some(bounds) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()).ok()
    else {
        return vec![];
    };
    let span = (bounds[2] - bounds[0]).min(bounds[3] - bounds[1]);
    let Some(m) = serde_json::from_value::<[[f64; 2]; 2]>(mapping["linear_matrix"].clone()).ok()
    else {
        return vec![];
    };
    let Some(t) = serde_json::from_value::<[f64; 2]>(mapping["translation_m"].clone()).ok() else {
        return vec![];
    };
    inventory["native_label_evidence"]["labels"].as_array().into_iter().flatten().filter_map(|r|{let a=&r["native_row"];let text=a["display_text"].as_str()?;let c=re.captures(text)?;let h=c.get(1)?.as_str().parse::<i64>().ok()?;let p=serde_json::from_value::<[f64;3]>(a["nominal_world_anchor_metres"].clone()).ok()?;if (p[0]-anchor[0]).hypot(p[1]-anchor[1])>span*0.5{return None;}
        let pos=[1000.*(m[0][0]*p[0]+m[0][1]*p[1]+t[0]),1000.*(m[1][0]*p[0]+m[1][1]*p[1]+t[1])];Some(Dimension{class:"foundation",width_mm:None,height_mm:h,anchor_world_mm:pos,world_axis:None,in_place_annotation:false,assigned_beam:None,evidence:json!({"basis":"actual_raft_foundation_sheet_default_thickness_note","source_id":inventory["source_id"],"source_sha256":inventory["source_sha256"],"actual_note":r,"actual_sheet_title":title,"height_mm":h,"measurement_verified":false})})}).collect()
}

#[cfg(test)]
mod actual_shared_beam_mark_tests {
    use super::*;
    #[test]
    fn shared_annotation_requires_structural_plan_and_matching_closed_span() {
        let row = json!({"native_label_receipt_sha256":"source-page","native_row":{"source":{"handle":"generic-1"},"display_text":"KL-7 240×480","effective_layer":"general-annotations","nominal_world_anchor_metres":[1.0,0.1,0.0],"direction_evidence":{"world_text_or_baseline_direction":[1.0,0.0,0.0]}}});
        let inventory = json!({"units":{"metres_per_source_unit":0.001},"native_label_evidence":{"labels":[row]}});
        let scope = json!({"grid_bounds_xy_m":[0,0,3,2],"title_candidates":[{"raw_text":"SECOND FLOOR STRUCTURAL PLAN"}]});
        let map = json!({"linear_matrix":[[1.,0.],[0.,1.]],"translation_m":[0.,0.]});
        let mut dims = candidates(&inventory, &scope, &map);
        assert_eq!(dims.len(), 1);
        let rect = [[0, 0], [2000, 240]];
        bind_oriented_beam_annotations(&mut dims, &[("actual-closed-loop".into(), rect)]);
        assert_eq!(
            choose("beam", rect, &dims, "actual-closed-loop").unwrap().0,
            480
        );
        assert!(choose("beam", rect, &dims, "unrelated").is_none());
        assert!(candidates(
            &inventory,
            &json!({"grid_bounds_xy_m":[0,0,3,2],"title_candidates":[{"raw_text":"PLAN ORIGIN"}]}),
            &map
        )
        .is_empty());
    }
}
