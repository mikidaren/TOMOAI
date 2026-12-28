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
    native: bool,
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
fn mapped_labels(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
    explicit_h_scope: bool,
) -> Vec<Mark> {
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
        Regex::new(r"(?i)(?:\bh\s*=|板厚\s*[:：=]?|slab\s*thickness\s*[:=]?)\s*(\d{1,4})").unwrap();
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
            let thickness = if explicit_h_scope
                && txt.trim_start().to_ascii_lowercase().starts_with("h=")
                || a["effective_layer"]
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
fn default_thickness(inventory: &Value, scope: &Value) -> Option<(i64, Value, bool)> {
    let explicit_h =
        Regex::new(r"(?i)(?:本图\s*h\s*表示结构板厚|h denotes (?:structural )?slab thickness)")
            .unwrap();
    let general = Regex::new(r"(?i)(?:未特殊注明的结构均为|未特殊注明板厚为|未注明板厚为|未注明的板厚(?:为)?|unless otherwise noted[, ]+slab thickness(?: is| =)?\s*)(\d{2,4})\s*mm").unwrap();
    let matches = inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let a = &r["native_row"];
            let text = a["display_text"].as_str()?;
            let xy: [f64; 3] =
                serde_json::from_value(a["nominal_world_anchor_metres"].clone()).ok()?;
            let h = explicit_h.is_match(text);
            let c = general.captures(text)?;
            // Do not apply a shaft, equipment or other local exception as a plan default.
            if (text.contains("管道井")
                || text.contains("设备")
                || text.contains("支座")
                || text.to_ascii_lowercase().contains("shaft"))
                && !h
            {
                return None;
            }
            let v = c.get(1)?.as_str().parse::<i64>().ok()?;
            if v <= 0 {
                return None;
            }
            let mut near = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    let b: [f64; 4] = serde_json::from_value(s["grid_bounds_xy_m"].clone()).ok()?;
                    Some((
                        (b[0] - xy[0])
                            .max(0.)
                            .max(xy[0] - b[2])
                            .hypot((b[1] - xy[1]).max(0.).max(xy[1] - b[3])),
                        s,
                    ))
                })
                .collect::<Vec<_>>();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let first = near.first()?;
            if first.1["sheet_grid_candidate_id"] != scope["sheet_grid_candidate_id"]
                || near.get(1).is_some_and(|s| s.0 - first.0 <= 1e-7)
            {
                return None;
            }
            Some((v, r, h))
        })
        .collect::<Vec<_>>();
    let value = matches.first()?.0;
    if !matches.iter().all(|m| m.0 == value) {
        return None;
    }
    Some((
        value,
        json!({"basis":"explicit_locally_bound_source_default_slab_thickness_note","actual_source_notes":matches.iter().map(|x|x.1).collect::<Vec<_>>(),"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"measurement_verified":false}),
        matches.iter().any(|x| x.2),
    ))
}
pub(super) fn derive(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
    reference_scopes: &[(Value, Value)],
    components: &[Value],
    target: i64,
    actual_source_footprints: &[(Rect, Value)],
) -> (Vec<Panel>, Vec<Value>) {
    let mut support = Vec::<Support>::new();
    for c in components {
        if !(c["class"] == "beam"
            && c["source_scope_id"] == scope["sheet_grid_candidate_id"]
            && c["nominal_world_bounds_mm"][1][2] == target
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
                native: true,
                refs: c["source_segment_references"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            });
        }
    }
    // Source-only footprints are finite actual paired edge overlaps or closed
    // source profiles. Their extent is not increased to bridge missing linework.
    // They are not evidence of a native beam or structural bearing capacity.
    for (rect, candidate) in actual_source_footprints {
        if support.iter().any(|s| s.rect == *rect) {
            continue;
        }
        support.push(Support {
            rect: *rect,
            id: candidate["component_candidate_id"]
                .as_str()
                .unwrap_or("")
                .to_owned(),
            refs: candidate["source_segment_references"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
            native: false,
        });
    }
    let rects = support.iter().map(|s| s.rect).collect::<Vec<_>>();
    let default = default_thickness(inventory, scope);
    let mut marks = mapped_labels(
        inventory,
        scope,
        mapping,
        default.as_ref().is_some_and(|d| d.2),
    );
    for (s, m) in reference_scopes {
        marks.extend(mapped_labels(inventory, s, m, false));
    }

    let mut panels = Vec::new();
    let mut pending = Vec::new();
    for cells in intervals(&rects) {
        let rim = support
            .iter()
            .filter(|s| cells.iter().any(|r| edge_contact(*r, s.rect)))
            .collect::<Vec<_>>();
        let ids = rim.iter().map(|s| s.id.clone()).collect::<BTreeSet<_>>();
        let native_ids = rim
            .iter()
            .filter(|s| s.native)
            .map(|s| s.id.clone())
            .collect::<BTreeSet<_>>();
        let footprint_ids = rim
            .iter()
            .filter(|s| !s.native)
            .map(|s| s.id.clone())
            .collect::<BTreeSet<_>>();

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
            pending.push(json!({"reason":if label_thick.len()>1{"conflicting_local_source_slab_thickness"}else{"enclosed_support_region_without_slab_field_evidence"},"nominal_source_panel_cells_mm":cells,"area_mm2":area.to_string(),"actual_support_component_ids":native_ids,"actual_source_2d_boundary_candidate_ids":footprint_ids,"source_slab_labels":nearby.iter().map(|m|&m.row).collect::<Vec<_>>() }));
            continue;
        }
        if label_thick.contains(&0) {
            pending.push(json!({"reason":"explicit_zero_source_slab_thickness_void_or_unresolved", "nominal_source_panel_cells_mm":cells,"actual_source_2d_boundary_candidate_ids":footprint_ids,"source_zero_thickness_markers":nearby.iter().filter(|m|m.thickness==Some(0)).map(|m|&m.row).collect::<Vec<_>>()}));
            continue;
        }
        let chosen = if let Some(t) = label_thick.first() {
            Some((
                *t,
                json!({"basis":"actual_local_source_slab_thickness_marker","actual_source_markers":nearby.iter().filter(|m|m.thickness.is_some()).map(|m|&m.row).collect::<Vec<_>>(),"measurement_verified":false}),
            ))
        } else {
            default
                .as_ref()
                .map(|(value, evidence, _)| (*value, evidence.clone()))
        };
        let Some((thick, ev)) = chosen else {
            pending.push(json!({"reason":"actual_slab_field_thickness_unresolved","nominal_source_panel_cells_mm":cells,"actual_support_component_ids":native_ids,"actual_source_2d_boundary_candidate_ids":footprint_ids}));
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
        panels.push(Panel{rects:cells.clone(),thickness:thick,candidate:json!({"component_candidate_id":id,"semantic_candidates":["slab"],"geometry_basis":if footprint_ids.is_empty(){"source_support_enclosed_panel_with_aligned_reinforcement_or_thickness_mark"}else{"source_2d_boundary_enclosed_panel_with_aligned_reinforcement_or_thickness_mark"},"source_segment_references":refs,"actual_support_component_ids":native_ids,"actual_source_2d_boundary_candidate_ids":footprint_ids,"actual_slab_field_labels":nearby.iter().map(|m|&m.row).collect::<Vec<_>>(),"nominal_panel_area_mm2":area.to_string(),"nominal_source_panel_cells_mm":cells,"unverified_hidden_opening_possible":true,"semantic_verified":false}),evidence:ev});
    }
    (panels, pending)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_h_definition_does_not_fill_zero_or_remote_scope() {
        let scope = json!({"sheet_grid_candidate_id":"a","grid_bounds_xy_m":[0.,0.,4.,4.],"title_candidates":[]});
        let other = json!({"sheet_grid_candidate_id":"b","grid_bounds_xy_m":[20.,0.,24.,4.]});
        let label = |text: &str, xy: [f64; 2]| json!({"native_row":{"display_text":text,"nominal_world_anchor_metres":[xy[0],xy[1],0.],"effective_layer":"DIM"}});
        let inv = json!({"source_sha256":"test","sheet_grid_scopes":{"sheet_grid_candidates":[scope.clone(),other]},"native_label_evidence":{"labels":[
            label("本图h表示结构板厚，未特殊注明的结构均为120mm厚",[4.5,2.]),
            label("本图h表示结构板厚，未特殊注明的结构均为150mm厚",[24.5,2.]),
            label("管道井未注明的板厚100mm",[3.,3.]),
            label("h=0",[1.,1.]),label("h=160",[3.,1.])] }});
        let (thick, _, h) = default_thickness(&inv, &scope).unwrap();
        assert_eq!(thick, 120);
        assert!(h);
        let map = json!({"linear_matrix":[[1.,0.],[0.,1.]],"translation_m":[0.,0.]});
        let ring = [
            [[0, 0], [100, 2000]],
            [[1900, 0], [2000, 2000]],
            [[100, 0], [1900, 100]],
            [[100, 1900], [1900, 2000]],
            [[2000, 0], [2100, 2000]],
            [[3900, 0], [4000, 2000]],
            [[2100, 0], [3900, 100]],
            [[2100, 1900], [3900, 2000]],
        ];
        let supports=ring.iter().enumerate().map(|(n,r)|(*r,json!({"component_candidate_id":format!("source-{n}"),"source_segment_references":[{"record":n}]}))).collect::<Vec<_>>();
        let (panels, pending) = derive(&inv, &scope, &map, &[], &[], 0, &supports);
        assert_eq!(panels.len(), 1);
        assert_eq!(panels[0].thickness, 160);
        assert!(panels[0].candidate["actual_support_component_ids"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(
            !panels[0].candidate["actual_source_2d_boundary_candidate_ids"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(pending
            .iter()
            .any(|row| row["reason"] == "explicit_zero_source_slab_thickness_void_or_unresolved"));
    }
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
