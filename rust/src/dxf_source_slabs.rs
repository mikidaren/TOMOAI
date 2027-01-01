//! Source slab panels are enclosed by actual supporting footprints, and need
//! actual aligned slab drawing evidence. Outside or unmarked air stays unfilled.
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub(super) type Rect = [[i64; 2]; 2];
pub(super) struct Panel {
    pub rects: Vec<Rect>,
    pub thickness: i64,
    pub top_drop_mm: i64,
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
    inferred_role_marker: bool,
    local_exception: bool,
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
    autonomous_field: bool,
    nominal_top_mm: i64,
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
    let is_slab_sheet = explicit_h_scope
        || slab_title(scope)
        || scope["title_candidates"]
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
    let local_top =
        Regex::new(r"(?i)^\s*H\s*[=\u{ff1d}]\s*([+-]?[0-9]+(?:\.[0-9]+)?)\s*(mm|m)?\s*$").unwrap();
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
                && a["effective_layer"].as_str().is_some_and(|l| {
                    steel_layers.contains(l)
                        && !l.to_ascii_lowercase().contains("beam")
                        && !l.contains("\u{6881}")
                })
                && (steel.is_match(txt) || txt.trim().parse::<u32>().is_ok());
            let layer = a["effective_layer"].as_str().unwrap_or("");
            let lower = layer.to_ascii_lowercase();
            // A numeric mark on an explicitly slab-reinforcement annotation
            // layer represents rebar extent, NOT slab thickness or a generic
            // numerical dimension. Its located anchor corroborates slab field.
            let inferred_role_marker = autonomous_field
                && is_slab_sheet
                && txt.trim().parse::<u32>().is_ok_and(|n| n > 0)
                && ((layer.contains("\u{677f}")
                    && layer.contains("\u{7b4b}")
                    && layer.contains("\u{6807}\u{6ce8}"))
                    || (lower.contains("slab")
                        && (lower.contains("rebar") || lower.contains("reinforcement"))
                        && (lower.contains("text") || lower.contains("annot"))));
            let different_actual_top = local_top
                .captures(txt)
                .and_then(|c| {
                    let scale = if c
                        .get(2)
                        .is_some_and(|v| v.as_str().eq_ignore_ascii_case("mm"))
                    {
                        1.
                    } else {
                        1000.
                    };
                    Some(c[1].parse::<f64>().ok()? * scale)
                })
                .is_some_and(|z| z.is_finite() && (z - nominal_top_mm as f64).abs() > 0.5);
            let local_exception = autonomous_field
                && is_slab_sheet
                && (different_actual_top
                    || [
                        "\u{697c}\u{68af}\u{95f4}",
                        "\u{4e95}",
                        "\u{6d1e}",
                        "\u{65e0}\u{677f}",
                        "\u{7a7a}\u{8c03}\u{677f}",
                        "\u{62d6}\u{5e03}\u{6c60}",
                        "stairwell",
                        "shaft",
                        "void",
                        "opening",
                        "no slab",
                    ]
                    .iter()
                    .any(|k| txt.to_ascii_lowercase().contains(*k)));
            let thickness = if explicit_h_scope && thick.is_match(txt)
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
            if !reinforcement && !inferred_role_marker && !local_exception && thickness.is_none() {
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
                inferred_role_marker,
                local_exception,
            })
        })
        .collect()
}
fn slab_title(scope: &Value) -> bool {
    scope["title_candidates"]
        .get(0)
        .and_then(|t| t["raw_text"].as_str())
        .is_some_and(|t| {
            (t.contains("\u{677f}")
                && (t.contains("\u{5e73}\u{9762}\u{56fe}") || t.contains("\u{914d}\u{7b4b}")))
                || t.to_ascii_lowercase().contains("slab")
        })
}
/// A distinct authored same-baseline value belongs to the closest structural sheet note,
/// not to the nearest numeric dimension elsewhere in the drawing.
fn fragmented_slab_note(
    inventory: &Value,
    scope: &Value,
    needle: &regex::Regex,
) -> Option<(i64, Value)> {
    if !slab_title(scope) {
        return None;
    }
    let labels = inventory["native_label_evidence"]["labels"].as_array()?;
    let title = scope["title_candidates"].get(0)?;
    let title_xy: [f64; 2] = serde_json::from_value(title["anchor_xy_m"].clone()).ok()?;
    let b: [f64; 4] = serde_json::from_value(scope["grid_bounds_xy_m"].clone()).ok()?;
    let radius = (b[2] - b[0]).hypot(b[3] - b[1]) / 2.;
    let val = Regex::new(r"(?i)^\s*(\d{1,4})\s*mm\s*$").unwrap();
    let mut matches = Vec::new();
    for note in labels {
        let n = &note["native_row"];
        let Some(txt) = n["display_text"].as_str() else {
            continue;
        };
        if !needle.is_match(txt) {
            continue;
        }
        let Some(p) =
            serde_json::from_value::<[f64; 3]>(n["nominal_world_anchor_metres"].clone()).ok()
        else {
            continue;
        };
        let d = (p[0] - title_xy[0]).hypot(p[1] - title_xy[1]);
        if d > radius {
            continue;
        }
        if inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["sheet_grid_candidate_id"] != scope["sheet_grid_candidate_id"])
            .filter_map(|s| s["title_candidates"].get(0))
            .filter(|t| {
                t["layer"] == title["layer"]
                    && t["occurrence_path"] == title["occurrence_path"]
                    && t["source"] != title["source"]
            })
            .any(|t| {
                serde_json::from_value::<[f64; 2]>(t["anchor_xy_m"].clone())
                    .ok()
                    .is_some_and(|a| (p[0] - a[0]).hypot(p[1] - a[1]) <= d + 1e-7)
            })
        {
            continue;
        }
        let Some(dir) = serde_json::from_value::<[f64; 3]>(
            n["direction_evidence"]["world_text_or_baseline_direction"].clone(),
        )
        .ok() else {
            continue;
        };
        let mut nearest = Vec::new();
        for l in labels {
            let a = &l["native_row"];
            if a["effective_layer"] != n["effective_layer"]
                || a["occurrence_path"] != n["occurrence_path"]
                || a["direction_evidence"]["world_text_or_baseline_direction"]
                    != n["direction_evidence"]["world_text_or_baseline_direction"]
            {
                continue;
            }
            let Some(t) = a["display_text"].as_str().filter(|t| !t.trim().is_empty()) else {
                continue;
            };
            let Some(q) =
                serde_json::from_value::<[f64; 3]>(a["nominal_world_anchor_metres"].clone()).ok()
            else {
                continue;
            };
            let x = q[0] - p[0];
            let y = q[1] - p[1];
            let along = x * dir[0] + y * dir[1];
            if along > 0.
                && along <= radius
                && (x * dir[1] - y * dir[0]).abs() <= 1e-7
                && p[2] == q[2]
            {
                nearest.push((along, t, l));
            }
        }
        nearest.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some((distance, t, l)) = nearest.first() else {
            continue;
        };
        if nearest
            .get(1)
            .is_some_and(|v| (v.0 - distance).abs() < 1e-7)
        {
            continue;
        }
        let Some(c) = val.captures(t) else {
            continue;
        };
        let Ok(v) = c[1].parse::<i64>() else {
            continue;
        };
        if v <= 0 {
            continue;
        }
        matches.push((v,json!({"actual_note":note,"actual_numeric_fragment":l,"actual_sheet_title":title,"same_baseline_distance_m":distance,"measurement_verified":false})));
    }
    let first = matches.first()?.0;
    if matches.iter().any(|m| m.0 != first) {
        return None;
    }
    Some((
        first,
        json!({"basis":"actual_same_baseline_split_slab_note","actual_source_notes":matches.iter().map(|m|&m.1).collect::<Vec<_>>(),"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"measurement_verified":false}),
    ))
}
fn exclusion_regions(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
    include_hatch: bool,
) -> Vec<(Rect, Value)> {
    let Some(b) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()).ok() else {
        return vec![];
    };
    let Some(m) = serde_json::from_value::<[[f64; 2]; 2]>(mapping["linear_matrix"].clone()).ok()
    else {
        return vec![];
    };
    let Some(t) = serde_json::from_value::<[f64; 2]>(mapping["translation_m"].clone()).ok() else {
        return vec![];
    };
    inventory["semantic_records"].as_array().into_iter().flatten().filter_map(|r|{
 let sr=&r["source_record_reference"];let layer=sr["layer"].as_str()?.to_ascii_uppercase();let hole=layer.split(|c:char|!c.is_alphanumeric()).any(|x|x=="HOLE"||x=="OPENING"||x=="VOID");let shaded=include_hatch&&sr["entity_kind"]=="HATCH";
 if (!hole&&!shaded)||r["native_disposition"]!="accepted"||r["all_record_segments_seen"]!=true{return None;}
 let mut lo=[f64::INFINITY;2];let mut hi=[f64::NEG_INFINITY;2];let mut refs=Vec::new();let mut edges=Vec::new();let mut points=BTreeSet::new();let mut residual:f64=0.;
 for seg in r["actual_native_segments"].as_array()?{let c=&seg["curve"];if c["kind"]!="line"{return None;}let mut pp=[[0i64;2];2];for (j,v) in [&c["start"],&c["end"]].into_iter().enumerate(){let p=[v["x"].as_f64()?,v["y"].as_f64()?];if p[0]<b[0]||p[0]>b[2]||p[1]<b[1]||p[1]>b[3]{return None;}for i in 0..2{let q=(m[i][0]*p[0]+m[i][1]*p[1]+t[i])*1000.;lo[i]=lo[i].min(q);hi[i]=hi[i].max(q);pp[j][i]=q.round() as i64;residual=residual.max((q-q.round()).abs());}}points.extend(pp);edges.push(pp);let mut rr=sr.clone();rr["segment"]=seg["segment"].clone();rr["native_curve_receipt_sha256"]=seg["native_curve_receipt_sha256"].clone();refs.push(rr);}
 if refs.is_empty(){return None;}let nominal=[[lo[0].round() as i64,lo[1].round() as i64],[hi[0].round() as i64,hi[1].round() as i64]];let (a,z)=(nominal[0],nominal[1]);let exact=r["geometry_basis"]=="closed_planar_native_line_profile"&&edges.len()==4&&a[0]<z[0]&&a[1]<z[1]&&points==BTreeSet::from([a,[a[0],z[1]],[z[0],a[1]],z])&&edges.iter().all(|e|e[0]!=e[1]&&(e[0][0]==e[1][0]||e[0][1]==e[1][1]))&&points.iter().all(|p|edges.iter().filter(|e|e.contains(p)).count()==2)&&residual<=0.5;
 Some(([[lo[0].floor() as i64,lo[1].floor() as i64],[hi[0].ceil() as i64,hi[1].ceil() as i64]],json!({"kind":if hole{"actual_source_hole_outline"}else{"actual_source_hatch_potential_lowered_slab"},"actual_source_segment_references":refs,"source_scope_id":scope["sheet_grid_candidate_id"],"bounds_are_conservative_not_exact_void":true,"exact_nominal_rectangle_mm":if exact {Some(nominal)}else{None},"actual_nominal_coordinate_roundoff_residual_mm":residual}))) }).collect()
}
fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let c = [
        [a[0][0].max(b[0][0]), a[0][1].max(b[0][1])],
        [a[1][0].min(b[1][0]), a[1][1].min(b[1][1])],
    ];
    (0..2).all(|i| c[0][i] < c[1][i]).then_some(c)
}
fn rect_difference(a: Rect, b: Rect) -> Vec<Rect> {
    let Some(c) = intersection(a, b) else {
        return vec![a];
    };
    let rows = [
        [[a[0][0], a[0][1]], [c[0][0], a[1][1]]],
        [[c[1][0], a[0][1]], a[1]],
        [[c[0][0], a[0][1]], [c[1][0], c[0][1]]],
        [[c[0][0], c[1][1]], [c[1][0], a[1][1]]],
    ];
    rows.into_iter()
        .filter(|r| (0..2).all(|i| r[0][i] < r[1][i]))
        .collect()
}
fn default_thickness(inventory: &Value, scope: &Value) -> Option<(i64, Value, bool)> {
    let explicit_h =
        Regex::new(r"(?i)(?:本图\s*h\s*表示结构板厚|h denotes (?:structural )?slab thickness)")
            .unwrap();
    let general = Regex::new(r"(?i)(?:未特殊注明的结构均为|未特殊注明板厚为|未注明板厚为|未注明的板厚(?:为)?|unless otherwise noted[, ]+slab thickness(?: is| =)?\s*)(\d{2,4})\s*mm").unwrap();
    let dimension_mm = Regex::new(r"(?i)(?:\u{5c3a}\u{5bf8}.*\u{6beb}\u{7c73}\u{4e3a}\u{5355}\u{4f4d}|dimensions.*(?:in millimetres|in millimeters|in mm))").unwrap();
    let source_unit_rows = inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            r["native_row"]["display_text"]
                .as_str()
                .is_some_and(|t| dimension_mm.is_match(t))
        })
        .collect::<Vec<_>>();
    let cast_slab_default = Regex::new(r"(?i)(?:\u{73b0}\u{6d47}\u{677f}\u{539a}\u{9664}\u{6807}\u{6ce8}\u{5916}\u{5747}\u{4e3a}|cast.in.place slab thickness unless otherwise noted(?: is| =)?\s*)(\d{2,4})(?:\s*mm)?").unwrap();
    let matches = inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let a = &r["native_row"];
            let text = a["display_text"].as_str()?;
            let xy: [f64; 3] =
                serde_json::from_value(a["nominal_world_anchor_metres"].clone()).ok()?;
            let conventional_note =
                !source_unit_rows.is_empty() && cast_slab_default.is_match(text);
            let h = explicit_h.is_match(text) || conventional_note;
            let c = general.captures(text).or_else(|| {
                conventional_note
                    .then(|| cast_slab_default.captures(text))
                    .flatten()
            })?;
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
    if matches.is_empty() {
        let note=Regex::new(r"(?i)(?:\u{697c}\u{677f}\u{539a}\u{5ea6}\u{5747}\u{4e3a}|\u{5c4b}\u{9762}\u{677f}\u{539a}\u{5ea6}\u{5747}\u{4e3a}|slab thickness (?:is|=))").unwrap();
        return fragmented_slab_note(inventory, scope, &note).map(|(v, e)| (v, e, true));
    }
    let value = matches.first()?.0;
    if !matches.iter().all(|m| m.0 == value) {
        return None;
    }
    let mut evidence = json!({"basis":"explicit_locally_bound_source_default_slab_thickness_note","actual_source_notes":matches.iter().map(|x|x.1).collect::<Vec<_>>(),"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"measurement_verified":false});
    if matches.iter().any(|x| {
        x.1["native_row"]["display_text"]
            .as_str()
            .is_some_and(|t| cast_slab_default.is_match(t))
    }) {
        evidence["explicit_source_dimension_unit_notes"] = json!(source_unit_rows);
    }
    Some((value, evidence, matches.iter().any(|x| x.2)))
}
/// Existing strict defaults stay unchanged. Autonomous drafts may also
/// consume the explicit source drafting syntax "unspecified slab thickness
/// is h=N mm", bound to the same actual slab scope.
fn structural_layout_title(scope: &Value) -> bool {
    scope["title_candidates"][0]["raw_text"]
        .as_str()
        .is_some_and(|t| {
            let lower = t.to_ascii_lowercase();
            let p = t.strip_suffix("\u{7ed3}\u{6784}\u{5e73}\u{9762}\u{5e03}\u{7f6e}\u{56fe}");
            p.is_some_and(|p| !p.contains("\u{5899}") && !p.contains("\u{67f1}"))
                || (lower.ends_with("structural layout plan")
                    && !lower.contains("column")
                    && !lower.contains("wall"))
        })
}
pub(crate) fn source_default(
    inventory: &Value,
    scope: &Value,
    autonomous: bool,
) -> Option<(i64, Value, bool)> {
    let existing = default_thickness(inventory, scope);
    if !autonomous || !(slab_title(scope) || structural_layout_title(scope)) {
        return existing;
    }
    // A partial grid fragment may be closer to an external notes column
    // than its full plan. Associate by genuine slab-role title anchor,
    // de-duplicating the same authored title attached to several fragments.
    let genuine_title = |v: &Value| {
        (slab_title(v) || structural_layout_title(v))
            && v["title_candidates"][0]["raw_text"]
                .as_str()
                .is_some_and(|t| {
                    t.chars().count() <= 80
                        && !t.contains(['\u{3002}', '\u{ff0c}', '\u{ff1b}', ';'])
                })
    };
    if !genuine_title(scope) {
        return existing;
    }
    let title = &scope["title_candidates"][0];
    let same_title = |t: &Value| {
        t["source"] == title["source"]
            && t["occurrence_path"] == title["occurrence_path"]
            && t["raw_text"] == title["raw_text"]
    };
    let Ok(anchor) = serde_json::from_value::<[f64; 2]>(title["anchor_xy_m"].clone()) else {
        return existing;
    };
    let Ok(bounds) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()) else {
        return existing;
    };
    let extent = (bounds[2] - bounds[0]).hypot(bounds[3] - bounds[1]);
    let pattern=Regex::new(r"(?i)(?:\u{672a}(?:\u{7279}\u{6b8a})?\u{6ce8}\u{660e}\s*\u{677f}\u{539a}\s*(?:\u{5747})?\u{4e3a}\s*(?:h\s*=\s*)?|unless otherwise noted[, ]+slab thickness\s*(?:is\s*)?(?:h\s*=\s*)?)(\d{2,4})\s*mm").unwrap();
    let global_top=Regex::new(r"(?i)^\s*(?:\d+[.\u{3001}]\s*)?(?:\u{9664}(?:\u{7279}\u{6b8a})?(?:\u{6ce8}\u{660e}|\u{6807}\u{6ce8})\u{5916}[\u{ff0c},\u{ff1a}:\s]*\u{677f}\u{9762}\u{6807}\u{9ad8}\u{5747}\u{4e3a}(?:\u{7ed3}\u{6784})?\u{57fa}\u{51c6}(?:\u{697c}\u{9762})?\u{6807}\u{9ad8}|unless (?:otherwise )?noted[, :]+slab (?:top|surface) (?:datum|elevation)(?: is)?\s*)\s*H(?:\s*[=\u{ff1d}]\s*[+-]?[0-9]+(?:\.[0-9]+)?\s*(?:mm|m)?)?\s*[\u{3002}.]?\s*$").unwrap();
    let named_top=Regex::new(r"(?i)^\s*(?:\d+[.\u{3001}]\s*)?\u{9664}(?:\u{7279}\u{6b8a})?(?:\u{6ce8}\u{660e}|\u{6807}\u{6ce8})\u{5916}[\u{ff0c},\s]*\u{677f}\u{9762}\u{6807}\u{9ad8}\u{5747}\u{4e3a}(?:\u{7ed3}\u{6784})?\u{57fa}\u{51c6}(?:\u{697c}\u{9762})?\u{6807}\u{9ad8}Hs[\u{ff0c},\s]+Hs\u{8be6}(?:\u{89c1})?\u{5c42}\u{9ad8}\u{8868}").unwrap();
    let mut matches = Vec::new();
    let mut global_top_notes = Vec::new();
    for row in inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let a = &row["native_row"];
        let Some(text) = a["display_text"].as_str() else {
            continue;
        };
        let value = pattern
            .captures(text)
            .and_then(|c| c.get(1)?.as_str().parse::<i64>().ok())
            .filter(|v| *v > 0);
        if value.is_none() && !global_top.is_match(text) && !named_top.is_match(text) {
            continue;
        }
        let Ok(p) = serde_json::from_value::<[f64; 3]>(a["nominal_world_anchor_metres"].clone())
        else {
            continue;
        };
        let d = (p[0] - anchor[0]).hypot(p[1] - anchor[1]);
        if d > extent
            || inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| genuine_title(s))
                .map(|s| &s["title_candidates"][0])
                .filter(|t| !same_title(t))
                .any(|t| {
                    serde_json::from_value::<[f64; 2]>(t["anchor_xy_m"].clone())
                        .ok()
                        .is_some_and(|q| (q[0] - p[0]).hypot(q[1] - p[1]) <= d + 1e-7)
                })
        {
            continue;
        }
        if let Some(value) = value {
            matches.push((value, row.clone()));
        } else {
            global_top_notes.push(row.clone());
        }
    }
    if matches.is_empty() || (!slab_title(scope) && global_top_notes.is_empty()) {
        return existing;
    }
    let value = matches[0].0;
    if matches.iter().any(|x| x.0 != value) || existing.as_ref().is_some_and(|x| x.0 != value) {
        return None;
    }
    Some((
        value,
        json!({"basis":"actual_locally_bound_source_default_slab_h_note","actual_source_notes":matches.into_iter().map(|x|x.1).collect::<Vec<_>>(),"sheet_grid_candidate_id":scope["sheet_grid_candidate_id"],"actual_plan_title":title,"actual_source_global_default_top_notes":global_top_notes,"measurement_verified":false}),
        true,
    ))
}
/// Actual closed node/column-plan outlines can close a 2D boundary only at existing
/// finite beam strips. They are not admitted as native material or bearing proof.
fn closed_source_node_boundaries(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
    support: &[Support],
) -> Vec<Support> {
    let Some(b) = serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()).ok() else {
        return vec![];
    };
    let Some(m) = serde_json::from_value::<[[f64; 2]; 2]>(mapping["linear_matrix"].clone()).ok()
    else {
        return vec![];
    };
    let Some(t) = serde_json::from_value::<[f64; 2]>(mapping["translation_m"].clone()).ok() else {
        return vec![];
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for r in inventory["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let sr = &r["source_record_reference"];
        let layer = sr["layer"].as_str().unwrap_or("").to_ascii_uppercase();
        if !layer
            .split(|c: char| !c.is_alphanumeric())
            .any(|x| x == "CL" || x == "COLUMN" || x == "COLU" || x == "COLUMNSECTION")
            || r["native_disposition"] != "accepted"
            || r["all_record_segments_seen"] != true
            || r["geometry_basis"] != "closed_planar_native_line_profile"
        {
            continue;
        }
        let Some(segs) = r["actual_native_segments"]
            .as_array()
            .filter(|a| a.len() == 4)
        else {
            continue;
        };
        let mut corners = BTreeSet::new();
        let mut edges = Vec::new();
        let mut refs = Vec::new();
        let mut valid = true;
        for seg in segs {
            let c = &seg["curve"];
            if c["kind"] != "line" {
                valid = false;
                break;
            }
            let mut pp = [[0i64; 2]; 2];
            for (j, v) in [&c["start"], &c["end"]].into_iter().enumerate() {
                let (Some(x), Some(y)) = (v["x"].as_f64(), v["y"].as_f64()) else {
                    valid = false;
                    break;
                };
                if x < b[0] || x > b[2] || y < b[1] || y > b[3] {
                    valid = false;
                    break;
                }
                for i in 0..2 {
                    let q = (m[i][0] * x + m[i][1] * y + t[i]) * 1000.;
                    if !q.is_finite() || (q - q.round()).abs() > 0.5 {
                        valid = false;
                        break;
                    }
                    pp[j][i] = q.round() as i64;
                }
            }
            if !valid || pp[0] == pp[1] || !(pp[0][0] == pp[1][0] || pp[0][1] == pp[1][1]) {
                valid = false;
                break;
            }
            corners.extend(pp);
            edges.push(pp);
            let mut rr = sr.clone();
            rr["segment"] = seg["segment"].clone();
            rr["native_curve_receipt_sha256"] = seg["native_curve_receipt_sha256"].clone();
            refs.push(rr);
        }
        if !valid || corners.len() != 4 {
            continue;
        }
        let lo = [
            corners.iter().map(|p| p[0]).min().unwrap(),
            corners.iter().map(|p| p[1]).min().unwrap(),
        ];
        let hi = [
            corners.iter().map(|p| p[0]).max().unwrap(),
            corners.iter().map(|p| p[1]).max().unwrap(),
        ];
        let rect = [lo, hi];
        if lo[0] >= hi[0]
            || lo[1] >= hi[1]
            || corners != BTreeSet::from([lo, [lo[0], hi[1]], [hi[0], lo[1]], hi])
            || corners
                .iter()
                .any(|p| edges.iter().filter(|e| e.contains(p)).count() != 2)
        {
            continue;
        }
        let contacts = support
            .iter()
            .filter(|s| {
                edge_contact(rect, s.rect)
                    || (0..2).all(|i| rect[0][i].max(s.rect[0][i]) < rect[1][i].min(s.rect[1][i]))
            })
            .collect::<Vec<_>>();
        if contacts.len() < 2 || !seen.insert(rect) || support.iter().any(|x| x.rect == rect) {
            continue;
        }
        let id = crate::agent_loop::hash(
            &serde_json::to_vec(&json!(["actual_closed_plan_node_source_boundary", refs])).unwrap(),
        );
        out.push(Support {
            rect,
            id,
            refs,
            native: false,
        });
    }
    out
}
pub(super) fn derive(
    inventory: &Value,
    scope: &Value,
    mapping: &Value,
    reference_scopes: &[(Value, Value)],
    components: &[Value],
    target: i64,
    actual_source_footprints: &[(Rect, Value)],
    mode: crate::source_resolution_policy::SourceResolutionMode,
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
    let source_nodes = closed_source_node_boundaries(inventory, scope, mapping, &support);
    support.extend(source_nodes);
    let rects = support.iter().map(|s| s.rect).collect::<Vec<_>>();
    let autonomous = mode.permits_autonomous_draft();
    let slab_ref = reference_scopes
        .iter()
        .filter(|(s, _)| slab_title(s) || source_default(inventory, s, autonomous).is_some())
        .collect::<Vec<_>>();
    let default = source_default(inventory, scope, autonomous).or_else(|| {
        let [(s, _)] = slab_ref.as_slice() else {
            return None;
        };
        source_default(inventory, s, autonomous)
    });
    let drop = Regex::new(
        r"(?i)(?:\u{9634}\u{5f71}.*\u{677f}\u{6807}\u{9ad8}\u{964d}|shaded.*slab.*lower)",
    )
    .unwrap();
    let mut exclusions = Vec::new();
    for (s, m) in reference_scopes
        .iter()
        .map(|(s, m)| (s, m))
        .chain(autonomous.then_some((scope, mapping)))
        .filter(|(s, _)| {
            slab_title(s) || (autonomous && source_default(inventory, s, true).is_some())
        })
    {
        let drop_note = fragmented_slab_note(inventory, s, &drop);
        exclusions.extend(
            exclusion_regions(inventory, s, m, drop_note.is_some())
                .into_iter()
                .map(|(b, mut e)| {
                    e["actual_drop_note"] = json!(drop_note);
                    (b, e)
                }),
        );
    }
    let mut marks = mapped_labels(
        inventory,
        scope,
        mapping,
        source_default(inventory, scope, autonomous)
            .as_ref()
            .is_some_and(|d| d.2),
        autonomous && default.is_some(),
        target,
    );
    for (s, m) in reference_scopes {
        marks.extend(mapped_labels(
            inventory,
            s,
            m,
            source_default(inventory, s, autonomous)
                .as_ref()
                .is_some_and(|x| x.2),
            autonomous && default.is_some(),
            target,
        ));
    }

    let mut panels = Vec::new();
    let mut pending = Vec::new();
    for original_cells in intervals(&rects) {
        let blocked = exclusions
            .iter()
            .filter(|(b, _)| {
                original_cells
                    .iter()
                    .any(|c| intersection(*c, *b).is_some())
            })
            .map(|(_, e)| e)
            .collect::<Vec<_>>();
        let mut cells = original_cells.clone();
        let mut top_drop_mm = 0;
        let mut shade_evidence = None;
        if !blocked.is_empty() {
            if let [shade] = blocked.as_slice() {
                if shade["kind"] == "actual_source_hatch_potential_lowered_slab" {
                    if let (Ok(rect), Some(drop)) = (
                        serde_json::from_value::<Rect>(shade["exact_nominal_rectangle_mm"].clone()),
                        shade["actual_drop_note"][0].as_i64().filter(|d| *d > 0),
                    ) {
                        cells = original_cells
                            .iter()
                            .filter_map(|r| intersection(*r, rect))
                            .collect();
                        let uncertain = original_cells
                            .iter()
                            .flat_map(|r| rect_difference(*r, rect))
                            .collect::<Vec<_>>();
                        if !uncertain.is_empty() {
                            pending.push(json!({"reason":"source_enclosed_panel_remainder_outside_exact_shaded_rectangle","nominal_source_panel_cells_mm":uncertain,"actual_shade_source_evidence":shade,"measurement_verified":false}));
                        }
                        top_drop_mm = drop;
                        shade_evidence = Some(
                            json!({"basis":"actual_enclosed_source_domain_intersected_with_closed_shaded_source_rectangle","original_enclosed_source_panel_cells_mm":original_cells,"actual_shade_source_evidence":shade,"actual_nominal_top_drop_mm":drop,"measurement_verified":false}),
                        );
                    }
                }
            }
            if shade_evidence.is_none() || cells.is_empty() {
                pending.push(json!({"reason":"source_hole_or_lowered_hatch_requires_local_boundary_and_datum_review","nominal_source_panel_cells_mm":original_cells,"actual_source_exclusions":blocked}));
                continue;
            }
        }
        let rim = support
            .iter()
            .filter(|s| original_cells.iter().any(|r| edge_contact(*r, s.rect)))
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
        if autonomous && nearby.iter().any(|m| m.local_exception) {
            pending.push(json!({"reason":"actual_located_source_slab_exception_requires_local_profile","nominal_source_panel_cells_mm":cells,"actual_local_source_exception_labels":nearby.iter().filter(|m|m.local_exception).map(|m|&m.row).collect::<Vec<_>>(),"measurement_verified":false}));
            continue;
        }
        let role_marker_only = !nearby
            .iter()
            .any(|m| m.reinforcement || m.thickness.is_some())
            && nearby.iter().any(|m| m.inferred_role_marker);
        let label_thick = nearby
            .iter()
            .filter_map(|m| m.thickness)
            .collect::<BTreeSet<_>>();
        let area = cells
            .iter()
            .map(|r| i128::from(r[1][0] - r[0][0]) * i128::from(r[1][1] - r[0][1]))
            .sum::<i128>();
        let has_local_field = nearby
            .iter()
            .any(|m| m.reinforcement || m.thickness.is_some() || m.inferred_role_marker);
        // A true enclosed domain on an ordinary explicitly titled slab plan
        // can use the actual drawing-wide baseline without a local rebar tag.
        // Known exclusions and conflicting local marks have already won.
        // Unresolved multi-level roof regions still require local field evidence.
        let global_default_only = !has_local_field
            && autonomous
            && !rim.is_empty()
            && default.as_ref().is_some_and(|(_, e, _)| {
                e["basis"] == "actual_locally_bound_source_default_slab_h_note"
                    && e["actual_source_global_default_top_notes"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
                    && e["actual_plan_title"]["raw_text"]
                        .as_str()
                        .is_some_and(|t| {
                            let lower = t.to_ascii_lowercase();
                            !t.contains("\u{5c4b}\u{9762}")
                                && !t.contains("\u{5c4b}\u{9876}")
                                && !lower.contains("roof")
                                && !lower.contains("attic")
                        })
            });
        if (!has_local_field && !global_default_only) || label_thick.len() > 1 {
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
        let Some((thick, mut ev)) = chosen else {
            pending.push(json!({"reason":"actual_slab_field_thickness_unresolved","nominal_source_panel_cells_mm":cells,"actual_support_component_ids":native_ids,"actual_source_2d_boundary_candidate_ids":footprint_ids}));
            continue;
        };
        if global_default_only {
            let refs = vec![
                ev.clone(),
                json!({"actual_source_2d_boundary_candidate_ids":footprint_ids,"actual_support_component_ids":native_ids}),
            ];
            ev["source_assumption"]=json!(crate::source_resolution_policy::SourceAssumption::new(mode,
                crate::source_resolution_policy::SourceAssumptionBasis::SourceSupportedInference,refs,
                "An actual enclosed structural source domain lies within the registered ordinary slab plan. Its drawing explicitly states slab top and thickness defaults except noted. Apply those defaults for an editable initial design; local voids, offsets or undocumented openings are not measured or structurally certified.".into()));
            ev["actual_global_slab_defaults_without_local_mark_inferred"] = json!(true);
        }
        if role_marker_only {
            let refs = nearby
                .iter()
                .filter(|m| m.inferred_role_marker)
                .map(|m| m.row.clone())
                .chain([ev.clone()])
                .collect();
            ev["source_assumption"]=json!(crate::source_resolution_policy::SourceAssumption::new(mode,
                crate::source_resolution_policy::SourceAssumptionBasis::SourceSupportedInference,refs,
                "A true enclosed structural source domain contains a located slab-rebar annotation; its bare number is reinforcement extent, not thickness. Use only the actual same-plan default slab thickness; other local openings or height exceptions remain unverified.".into()));
            ev["actual_numeric_slab_role_field_inferred"] = json!(true);
        }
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
        panels.push(Panel{rects:cells.clone(),thickness:thick,top_drop_mm,candidate:json!({"component_candidate_id":id,"semantic_candidates":["slab"],"geometry_basis":if footprint_ids.is_empty(){"source_support_enclosed_panel_with_aligned_reinforcement_or_thickness_mark"}else{"source_2d_boundary_enclosed_panel_with_aligned_reinforcement_or_thickness_mark"},"source_segment_references":refs,"actual_support_component_ids":native_ids,"actual_source_2d_boundary_candidate_ids":footprint_ids,"actual_slab_field_labels":nearby.iter().map(|m|&m.row).collect::<Vec<_>>(),"nominal_panel_area_mm2":area.to_string(),"nominal_source_panel_cells_mm":cells,"actual_local_shaded_top_evidence":shade_evidence,"nominal_top_drop_mm":top_drop_mm,"unverified_hidden_opening_possible":true,"semantic_verified":false}),evidence:ev});
    }
    // These finite source beam bands partition the planar slab search even
    // when their beam depth has not yet been resolved into native material.
    // A cast-in-place slab does not stop at such a bookkeeping boundary:
    // retain its evidenced thickness across the shared length of two actual
    // same-top panels. Do not infer the missing beam depth here.
    if autonomous {
        if let Some((thickness, default_evidence, _)) = &default {
            let original = panels
                .iter()
                .enumerate()
                .filter(|(_, p)| p.top_drop_mm == 0 && p.thickness == *thickness)
                .flat_map(|(i, p)| p.rects.iter().map(move |r| (i, *r)))
                .collect::<Vec<_>>();
            let mut occupied = panels
                .iter()
                .flat_map(|p| p.rects.iter())
                .copied()
                .collect::<Vec<_>>();
            // Only actual full-depth top material is a reason to leave this
            // part of the slab surface to the previously created component.
            for c in components {
                if c["class"] != "beam" && c["class"] != "column" {
                    continue;
                }
                for q in c["actual_material_boxes_mm"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let Ok(b) = serde_json::from_value::<[[i64; 3]; 2]>(q.clone()) {
                        if b[0][2] <= target - thickness && b[1][2] >= target {
                            occupied.push([[b[0][0], b[0][1]], [b[1][0], b[1][1]]]);
                        }
                    }
                }
            }
            for (band, source) in actual_source_footprints {
                if source["semantic_candidates"] != json!(["beam"])
                    || source["source_span_pair_unambiguous"] != true
                    || source["geometry_basis"] != "observed_width_parallel_source_edges"
                {
                    continue;
                }
                let widths = [band[1][0] - band[0][0], band[1][1] - band[0][1]];
                if widths[0] == widths[1] {
                    continue;
                }
                let k = usize::from(widths[1] < widths[0]);
                let l = 1 - k;
                for &(owner, a) in original.iter().filter(|(_, a)| a[1][k] == band[0][k]) {
                    for &(other, b) in original.iter().filter(|(_, b)| b[0][k] == band[1][k]) {
                        if owner == other {
                            continue;
                        }
                        let mut strip = *band;
                        strip[0][l] = strip[0][l].max(a[0][l]).max(b[0][l]);
                        strip[1][l] = strip[1][l].min(a[1][l]).min(b[1][l]);
                        if strip[0][l] >= strip[1][l]
                            || marks.iter().any(|m| {
                                in_rect(m.xy, strip)
                                    && (m.local_exception
                                        || m.thickness.is_some_and(|h| h != *thickness))
                            })
                        {
                            continue;
                        }
                        let pieces = occupied
                            .iter()
                            .copied()
                            .chain(exclusions.iter().map(|(r, _)| *r))
                            .fold(vec![strip], |parts, cut| {
                                parts
                                    .into_iter()
                                    .flat_map(|p| rect_difference(p, cut))
                                    .collect::<Vec<_>>()
                            });
                        if pieces.is_empty() {
                            continue;
                        }
                        let source_witness = json!({
                            "actual_source_beam_boundary":source,
                            "actual_adjacent_slab_candidate_ids":[panels[owner].candidate["component_candidate_id"],panels[other].candidate["component_candidate_id"]],
                            "actual_default_slab":default_evidence,
                            "nominal_continuous_top_cells_mm":pieces,
                            "unresolved_beam_depth_not_inferred":true
                        });
                        let p = &mut panels[owner];
                        p.rects.extend(pieces.iter().copied());
                        occupied.extend(pieces);
                        p.candidate["nominal_source_panel_cells_mm"] = json!(p.rects);
                        let area = p
                            .rects
                            .iter()
                            .map(|r| i128::from(r[1][0] - r[0][0]) * i128::from(r[1][1] - r[0][1]))
                            .sum::<i128>();
                        p.candidate["nominal_panel_area_mm2"] = json!(area.to_string());
                        if !p.candidate["actual_continuous_slab_source_junctions"].is_array() {
                            p.candidate["actual_continuous_slab_source_junctions"] = json!([]);
                        }
                        p.candidate["actual_continuous_slab_source_junctions"]
                            .as_array_mut()
                            .unwrap()
                            .push(source_witness.clone());
                        if !p.evidence["actual_continuous_slab_source_junctions"].is_array() {
                            p.evidence["actual_continuous_slab_source_junctions"] = json!([]);
                        }
                        p.evidence["actual_continuous_slab_source_junctions"]
                            .as_array_mut()
                            .unwrap()
                            .push(source_witness);
                        if let Some(refs) = p.candidate["source_segment_references"].as_array_mut()
                        {
                            for r in source["source_segment_references"]
                                .as_array()
                                .into_iter()
                                .flatten()
                            {
                                if !refs.contains(r) {
                                    refs.push(r.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    (panels, pending)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn autonomous_true_slab_role_extent_uses_default_not_numeric_thickness() {
        use crate::source_resolution_policy::SourceResolutionMode;
        let scope = json!({"sheet_grid_candidate_id":"a","grid_bounds_xy_m":[0.,0.,4.,4.],"title_candidates":[{"source":{"handle":"title"},"raw_text":"second floor slab reinforcement plan","occurrence_path":[],"anchor_xy_m":[2.,-0.2]}]});
        let label = |text: &str, layer: &str, x: f64, y: f64| json!({"native_row":{"display_text":text,"effective_layer":layer,"nominal_world_anchor_metres":[x,y,0.]}});
        let mut inv = json!({"source_sha256":"generic","sheet_grid_scopes":{"sheet_grid_candidates":[scope.clone()]},"native_label_evidence":{"labels":[
            label("unless otherwise noted, slab thickness is h=125mm","NOTES",4.2,2.),
            label("680","SLAB-REBAR-ANNOT",1.,1.),
            label("900","DIM",3.,1.)]}});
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
        let (strict, _) = derive(
            &inv,
            &scope,
            &map,
            &[],
            &[],
            0,
            &supports,
            SourceResolutionMode::StrictReview,
        );
        assert!(strict.is_empty());
        let (auto, _) = derive(
            &inv,
            &scope,
            &map,
            &[],
            &[],
            0,
            &supports,
            SourceResolutionMode::AutonomousComplete,
        );
        assert_eq!(auto.len(), 1);
        assert_eq!(auto[0].thickness, 125);
        // The same actual source geometry, with its documented global top
        // and a single finite internal beam band, must not leave a slit in
        // the cast slab merely because no native beam has been built yet.
        let mut connected_inv = inv.clone();
        connected_inv["native_label_evidence"]["labels"]
            .as_array_mut()
            .unwrap()
            .push(label(
                "Unless otherwise noted, slab top elevation H=0m",
                "NOTES",
                4.2,
                1.7,
            ));
        let mut connected = supports.clone();
        connected.retain(|(r, _)| *r != ring[1] && *r != ring[4]);
        let band = [[1900, 0], [2100, 2000]];
        connected.push((band, json!({"component_candidate_id":"internal-band","semantic_candidates":["beam"],"source_span_pair_unambiguous":true,"geometry_basis":"observed_width_parallel_source_edges","source_segment_references":[{"record":1},{"record":4}]})));
        let (continuous, _) = derive(
            &connected_inv,
            &scope,
            &map,
            &[],
            &[],
            0,
            &connected,
            SourceResolutionMode::AutonomousComplete,
        );
        assert_eq!(continuous.len(), 2);
        assert!(continuous
            .iter()
            .any(|p| p.rects.iter().any(|r| in_rect([2000., 1000.], *r))));
        assert!(continuous.iter().all(|p| p.thickness == 125));
        assert_eq!(
            auto[0].evidence["source_assumption"]["measurement_verified"],
            false
        );
        inv["native_label_evidence"]["labels"]
            .as_array_mut()
            .unwrap()
            .push(label("stairwell", "NOTES", 1.2, 1.));
        let (blocked, pending) = derive(
            &inv,
            &scope,
            &map,
            &[],
            &[],
            0,
            &supports,
            SourceResolutionMode::AutonomousComplete,
        );
        assert!(blocked.is_empty());
        assert!(pending
            .iter()
            .any(|r| r["reason"] == "actual_located_source_slab_exception_requires_local_profile"));
        inv["native_label_evidence"]["labels"]
            .as_array_mut()
            .unwrap()
            .push(label(
                "Unless otherwise noted, slab top elevation H=0m",
                "NOTES",
                4.2,
                1.7,
            ));
        let (global, pending) = derive(
            &inv,
            &scope,
            &map,
            &[],
            &[],
            0,
            &supports,
            SourceResolutionMode::AutonomousComplete,
        );
        assert_eq!(global.len(), 1);
        assert_eq!(
            global[0].evidence["actual_global_slab_defaults_without_local_mark_inferred"],
            true
        );
        assert_eq!(global[0].thickness, 125);
        assert!(pending
            .iter()
            .any(|r| r["reason"] == "actual_located_source_slab_exception_requires_local_profile"));
        inv["native_label_evidence"]["labels"]
            .as_array_mut()
            .unwrap()
            .push(label("H=0.30m", "NOTES", 3., 1.2));
        assert!(derive(
            &inv,
            &scope,
            &map,
            &[],
            &[],
            0,
            &supports,
            SourceResolutionMode::AutonomousComplete
        )
        .0
        .is_empty());
    }
    #[test]
    #[ignore = "actual retained global structural plan slab defaults; no geometry write"]
    fn actual_retained_structural_layout_slab_defaults() {
        let root =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_SLAB_FIELD_CASE").unwrap());
        let inv_path = root.join("sources/structural-inventory/semantic-inventory.json");
        let pin = crate::reference_runner::digest_file(&inv_path, u64::MAX).unwrap();
        let inventory: Value = serde_json::from_slice(&std::fs::read(&inv_path).unwrap()).unwrap();
        let collection: Value = serde_json::from_slice(
            &std::fs::read(root.join("slab-native/collection/collection.json")).unwrap(),
        )
        .unwrap();
        let mut count = 0;
        for s in collection["selected_actual_scopes"].as_array().unwrap() {
            let scope = &s["actual_scope_candidate"];
            if !structural_layout_title(scope) {
                continue;
            }
            let (h, e, _) = source_default(&inventory, scope, true)
                .expect("actual authored primary plan defaults");
            assert!(
                h > 0
                    && e["actual_source_notes"]
                        .as_array()
                        .is_some_and(|v| !v.is_empty())
            );
            assert!(e["actual_source_global_default_top_notes"]
                .as_array()
                .is_some_and(|v| !v.is_empty()));
            count += 1;
            eprintln!(
                "actual {} default thickness {}",
                s["scope"]["logical_level_instance"], h
            );
        }
        assert!(count > 0);
        assert_eq!(
            crate::reference_runner::digest_file(&inv_path, u64::MAX).unwrap(),
            pin
        );
    }
    #[test]
    #[ignore = "actual retained source and native support receipts; no native writes or source parse"]
    fn actual_retained_slab_role_field_candidates() {
        use crate::source_resolution_policy::SourceResolutionMode;
        let root =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_SLAB_FIELD_CASE").unwrap());
        let read = |path: &std::path::Path| -> Value {
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
        };
        let inv_path = root.join("sources/structural-inventory/semantic-inventory.json");
        let pin = crate::reference_runner::digest_file(&inv_path, u64::MAX).unwrap();
        let inventory = read(&inv_path);
        let beam = read(&root.join("beam-native/component-draft.json"));
        let column = read(&root.join("vertical-native/component-draft.json"));
        let components = beam["accepted_component_candidates"]
            .as_array()
            .unwrap()
            .iter()
            .chain(column["accepted_component_candidates"].as_array().unwrap())
            .cloned()
            .collect::<Vec<_>>();
        let collection = read(&root.join("slab-native/collection/collection.json"));
        let beam_request = read(&root.join("horizontal-plan/beam-request.json"));
        let reg = read(&root.join("sources/registration/sheet-registration.json"));
        let mut admitted = 0;
        for (ix, row) in collection["selected_actual_scopes"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let scope = &row["actual_scope_candidate"];
            let mapping = &row["nominal_mapping"];
            let selected = &row["scope"];
            let top = (selected["owner_nominal_level_m"].as_f64().unwrap() * 1000.).round() as i64;
            let source = json!({"registration_state":"nominal_automatic_candidate","nominal_transform_to_reference_m":mapping});
            let cand = read(&root.join(format!("beam-native/scope-{:03}-candidate.json", ix + 1)));
            let footprints = cand["parallel_band_candidates"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|v| {
                    v["semantic_candidates"] == json!(["beam"])
                        && v["geometry_basis"] == "observed_width_parallel_source_edges"
                        && v["source_span_pair_unambiguous"] == true
                })
                .filter_map(|v| {
                    super::super::map_rectangle(&v["nominal_overlap_bounds_xy_m"], &source, 0.5)
                        .map(|(r, _)| (r, v.clone()))
                })
                .collect::<Vec<_>>();
            let selection = beam_request["scoped_registration"]["selections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["logical_level_instance"] == selected["logical_level_instance"])
                .unwrap();
            let refs = selection["dimension_evidence_scope_ids"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|id| {
                    let s = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                        .as_array()?
                        .iter()
                        .find(|q| q["sheet_grid_candidate_id"] == *id)?;
                    let r = reg["source_sheet_comparisons"]
                        .as_array()?
                        .iter()
                        .find(|q| {
                            q["source_id"] == "structural"
                                && q["sheet_grid_candidate_id"] == *id
                                && q["comparison"]["nominal_mapping"].is_object()
                        })?;
                    Some((s.clone(), r["comparison"]["nominal_mapping"].clone()))
                })
                .collect::<Vec<_>>();
            let (strict, _) = derive(
                &inventory,
                scope,
                mapping,
                &refs,
                &components,
                top,
                &footprints,
                SourceResolutionMode::StrictReview,
            );
            let (auto, pending) = derive(
                &inventory,
                scope,
                mapping,
                &refs,
                &components,
                top,
                &footprints,
                SourceResolutionMode::AutonomousComplete,
            );
            let inferred = auto
                .iter()
                .filter(|p| p.evidence["actual_numeric_slab_role_field_inferred"] == true)
                .count();
            let global = auto
                .iter()
                .filter(|p| {
                    p.evidence["actual_global_slab_defaults_without_local_mark_inferred"] == true
                })
                .count();
            eprintln!("actual source scope {}: {} width bands; strict={} auto={} inferred={} global_default={} unresolved={}",scope["sheet_grid_candidate_id"],footprints.len(),strict.len(),auto.len(),inferred,global,pending.len());
            assert!(
                auto.len() >= strict.len()
                    || pending.iter().any(|p| p["reason"]
                        == "actual_located_source_slab_exception_requires_local_profile")
            );
            admitted += inferred;
        }
        assert!(admitted > 0);
        assert_eq!(
            crate::reference_runner::digest_file(&inv_path, u64::MAX).unwrap(),
            pin
        );
    }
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
        let (panels, pending) = derive(
            &inv,
            &scope,
            &map,
            &[],
            &[],
            0,
            &supports,
            crate::source_resolution_policy::SourceResolutionMode::StrictReview,
        );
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
