//! Source slab panels are enclosed by actual supporting footprints, and need
//! actual aligned slab drawing evidence. Outside or unmarked air stays unfilled.
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub(super) type Rect = [[i64; 2]; 2];
pub(super) struct Panel {
    pub rects: Vec<Rect>,
    pub thickness: i64,
    pub candidate: Value,
    pub evidence: Value,
}
#[derive(Clone)]
struct Support {
    rect: Rect,
    id: String,
    refs: Vec<Value>,
}
#[derive(Clone)]
struct Mark {
    xy: [f64; 2],
    row: Value,
    thickness: Option<i64>,
    reinforcement: bool,
}
fn in_rect(p: [f64; 2], r: Rect) -> bool {
    (0..2).all(|k| p[k] >= r[0][k] as f64 && p[k] <= r[1][k] as f64)
}
fn edge_contact(a: Rect, b: Rect) -> bool {
    (0..2).any(|k| {
        (a[1][k] == b[0][k] || b[1][k] == a[0][k])
            && a[0][1 - k].max(b[0][1 - k]) < a[1][1 - k].min(b[1][1 - k])
    })
}
fn intervals(rects: &[Rect]) -> Vec<Vec<Rect>> {
    let mut xs = rects
        .iter()
        .flat_map(|r| [r[0][0], r[1][0]])
        .collect::<Vec<_>>();
    xs.sort_unstable();
    xs.dedup();
    if xs.len() < 2 {
        return vec![];
    }
    let lo = rects.iter().map(|r| r[0][1]).min().unwrap() - 1;
    let hi = rects.iter().map(|r| r[1][1]).max().unwrap() + 1;
    xs.insert(0, xs[0] - 1);
    xs.push(xs[xs.len() - 1] + 1);
    let mut rect = Vec::<Rect>::new();
    let mut neighbors = Vec::<Vec<usize>>::new();
    let mut exterior = Vec::new();
    let mut prev = Vec::<usize>::new();
    for (xi, x) in xs.windows(2).enumerate() {
        let mut blocked = rects
            .iter()
            .filter(|r| r[0][0] <= x[0] && r[1][0] >= x[1])
            .map(|r| [r[0][1], r[1][1]])
            .collect::<Vec<_>>();
        blocked.sort_unstable();
        let mut free = Vec::new();
        let mut cursor = lo;
        for b in blocked {
            if b[0] > cursor {
                free.push([cursor, b[0]]);
            }
            cursor = cursor.max(b[1]);
        }
        if cursor < hi {
            free.push([cursor, hi]);
        }
        let mut cur = Vec::new();
        for y in free {
            let i = rect.len();
            rect.push([[x[0], y[0]], [x[1], y[1]]]);
            neighbors.push(vec![]);
            exterior.push(xi == 0 || xi + 2 == xs.len() || y[0] == lo || y[1] == hi);
            for &j in &prev {
                if rect[j][0][1].max(y[0]) < rect[j][1][1].min(y[1]) {
                    neighbors[i].push(j);
                    neighbors[j].push(i);
                }
            }
            cur.push(i);
        }
        prev = cur;
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for i in 0..rect.len() {
        if seen.contains(&i) {
            continue;
        }
        let mut stack = vec![i];
        let mut group = Vec::new();
        let mut out = false;
        while let Some(j) = stack.pop() {
            if !seen.insert(j) {
                continue;
            }
            out |= exterior[j];
            group.push(rect[j]);
            stack.extend(neighbors[j].iter().copied());
        }
        if out {
            continue;
        }
        group.sort_unstable();
        let mut merged = Vec::<Rect>::new();
        for r in group {
            if let Some(a) = merged
                .iter_mut()
                .find(|a| a[1][0] == r[0][0] && a[0][1] == r[0][1] && a[1][1] == r[1][1])
            {
                a[1][0] = r[1][0];
            } else {
                merged.push(r);
            }
        }
        result.push(merged);
    }
    result
}
fn mapped_labels(inventory: &Value, scope: &Value, mapping: &Value) -> Vec<Mark> {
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
    let is_slab_sheet = scope["title_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|r| {
            r["raw_text"].as_str().is_some_and(|s| {
                s.contains("板配筋") || s.to_ascii_lowercase().contains("slab reinforcement")
            })
        });
    let thick =
        Regex::new(r"(?i)(?:\bh\s*=|板厚\s*[:：=]?|slab\s*thickness\s*[:=]?)\s*(\d{2,4})").unwrap();
    let steel =
        Regex::new(r"(?:%%[0-9]{2,3}|[ΦφØ]|[TtRr][0-9]+).*@\s*[0-9]+|(?:附加|REBAR).*@\s*[0-9]+")
            .unwrap();
    let rows = inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            let a = &l["native_row"];
            let z = serde_json::from_value::<[f64; 3]>(a["nominal_world_anchor_metres"].clone())
                .ok()?;
            let txt = a["display_text"].as_str()?;
            if z[0] < bounds[0] || z[0] > bounds[2] || z[1] < bounds[1] || z[1] > bounds[3] {
                return None;
            }
            Some((l, a, txt, z))
        })
        .collect::<Vec<_>>();
    let steel_layers = rows
        .iter()
        .filter(|(_, _, s, _)| is_slab_sheet && steel.is_match(s))
        .filter_map(|(_, a, _, _)| a["effective_layer"].as_str())
        .collect::<BTreeSet<_>>();
    rows.into_iter()
        .filter_map(|(l, a, txt, z)| {
            let reinforcement = is_slab_sheet
                && a["effective_layer"]
                    .as_str()
                    .is_some_and(|l| steel_layers.contains(l))
                && (steel.is_match(txt) || txt.trim().parse::<u32>().is_ok());
            let thickness = if a["effective_layer"]
                .as_str()
                .is_some_and(|l| l.contains("板厚") || l.to_ascii_lowercase().contains("slab"))
            {
                thick
                    .captures(txt)
                    .and_then(|c| c.get(1)?.as_str().parse::<i64>().ok())
            } else {
                None
            };
            if !reinforcement && thickness.is_none() {
                return None;
            }
            Some(Mark {
                xy: [
                    1000. * (m[0][0] * z[0] + m[0][1] * z[1] + t[0]),
                    1000. * (m[1][0] * z[0] + m[1][1] * z[1] + t[1]),
                ],
                row: l.clone(),
                thickness,
                reinforcement,
            })
        })
        .collect()
}
fn default_thickness(inventory: &Value) -> Option<(i64, Value)> {
    let re=Regex::new(r"(?i)(?:未注明板厚均为|未注明板厚为|unless otherwise noted[, ]+slab thickness(?: is| =)?\s*)(\d{2,4})\s*mm").unwrap();
    let matches = inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let t = r["native_row"]["display_text"].as_str()?;
            let c = re.captures(t)?;
            Some((c.get(1)?.as_str().parse::<i64>().ok()?, r))
        })
        .collect::<Vec<_>>();
    let value = matches.first()?.0;
    if !matches.iter().all(|x| x.0 == value) {
        return None;
    }
    Some((
        value,
        json!({"basis":"explicit_repeated_source_default_slab_thickness_note","actual_source_notes":matches.iter().map(|x|x.1).collect::<Vec<_>>(),"measurement_verified":false}),
    ))
}
pub(super) fn derive(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
    reference_scopes: &[(Value, Value)],
    components: &[Value],
    target: i64,
) -> (Vec<Panel>, Vec<Value>) {
    let mut support = Vec::<Support>::new();
    for c in components {
        if !(c["class"] == "beam" && c["source_scope_id"] == scope["sheet_grid_candidate_id"]
            || c["class"] == "column" && c["nominal_world_bounds_mm"][1][2] == target)
        {
            continue;
        }
        for q in c["gross_source_profile_boxes_mm"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(b) = serde_json::from_value::<[[i64; 3]; 2]>(q.clone()).ok() else {
                continue;
            };
            support.push(Support {
                rect: [[b[0][0], b[0][1]], [b[1][0], b[1][1]]],
                id: c["component_id"].as_str().unwrap_or("").into(),
                refs: c["source_segment_references"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            });
        }
    }
    let rects = support.iter().map(|s| s.rect).collect::<Vec<_>>();
    let mut marks = mapped_labels(inventory, scope, mapping);
    for (s, m) in reference_scopes {
        marks.extend(mapped_labels(inventory, s, m));
    }
    let default = default_thickness(inventory);
    let mut panels = Vec::new();
    let mut pending = Vec::new();
    for cells in intervals(&rects) {
        let rim = support
            .iter()
            .filter(|s| cells.iter().any(|r| edge_contact(*r, s.rect)))
            .collect::<Vec<_>>();
        let ids = rim.iter().map(|s| s.id.clone()).collect::<BTreeSet<_>>();
        let nearby = marks
            .iter()
            .filter(|m| cells.iter().any(|r| in_rect(m.xy, *r)))
            .collect::<Vec<_>>();
        let label_thick = nearby
            .iter()
            .filter_map(|m| m.thickness)
            .collect::<BTreeSet<_>>();
        let area = cells
            .iter()
            .map(|r| i128::from(r[1][0] - r[0][0]) * i128::from(r[1][1] - r[0][1]))
            .sum::<i128>();
        if !nearby
            .iter()
            .any(|m| m.reinforcement || m.thickness.is_some())
            || label_thick.len() > 1
        {
            pending.push(json!({"reason":if label_thick.len()>1{"conflicting_local_source_slab_thickness"}else{"enclosed_support_region_without_slab_field_evidence"},"nominal_source_panel_cells_mm":cells,"area_mm2":area.to_string(),"actual_support_component_ids":ids,"source_slab_labels":nearby.iter().map(|m|&m.row).collect::<Vec<_>>() }));
            continue;
        }
        let chosen = if let Some(t) = label_thick.first() {
            Some((
                *t,
                json!({"basis":"actual_local_source_slab_thickness_marker","actual_source_markers":nearby.iter().filter(|m|m.thickness.is_some()).map(|m|&m.row).collect::<Vec<_>>(),"measurement_verified":false}),
            ))
        } else {
            default.clone()
        };
        let Some((thick, ev)) = chosen else {
            pending.push(json!({"reason":"actual_slab_field_thickness_unresolved","nominal_source_panel_cells_mm":cells,"actual_support_component_ids":ids}));
            continue;
        };
        let mut keys = BTreeSet::new();
        let refs = rim
            .iter()
            .flat_map(|s| &s.refs)
            .filter(|r| keys.insert(r.to_string()))
            .cloned()
            .collect::<Vec<_>>();
        let id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!([
                inventory["source_sha256"],
                scope["sheet_grid_candidate_id"],
                ids,
                cells
            ]))
            .unwrap(),
        );
        panels.push(Panel{rects:cells.clone(),thickness:thick,candidate:json!({"component_candidate_id":id,"semantic_candidates":["slab"],"geometry_basis":"source_support_enclosed_panel_with_aligned_reinforcement_or_thickness_mark","source_segment_references":refs,"actual_support_component_ids":ids,"actual_slab_field_labels":nearby.iter().map(|m|&m.row).collect::<Vec<_>>(),"nominal_panel_area_mm2":area.to_string(),"nominal_source_panel_cells_mm":cells,"unverified_hidden_opening_possible":true,"semantic_verified":false}),evidence:ev});
    }
    (panels, pending)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn support_ring_keeps_outside_air() {
        let rects = [
            [[0, 0], [100, 2000]],
            [[1900, 0], [2000, 2000]],
            [[100, 0], [1900, 100]],
            [[100, 1900], [1900, 2000]],
        ];
        assert_eq!(intervals(&rects), vec![vec![[[100, 100], [1900, 1900]]]]);
        assert!(intervals(&rects[..3]).is_empty());
    }
}
