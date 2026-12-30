//! Read opening schedule dimensions and merged actual type cells. The symbol
//! code is an identifier, not a fabricated width/height encoding.
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone)]
struct Row<'a> {
    text: &'a str,
    xy: [f64; 2],
    evidence: &'a Value,
}
fn text(v: &Value) -> Option<&str> {
    v["native_row"]["display_text"].as_str().map(str::trim)
}
fn code_header(s: &str) -> bool {
    let l = s.to_lowercase();
    matches!(
        l.as_str(),
        "设计编号" | "门窗编号" | "编号" | "mark" | "type mark" | "opening number" | "opening id"
    )
}
fn size_header(s: &str) -> bool {
    s.contains("洞口尺寸")
        || s.to_lowercase().contains("opening size")
        || s.to_lowercase().contains("rough opening")
}
fn type_header(s: &str) -> bool {
    matches!(s.to_lowercase().as_str(), "类型" | "type" | "category")
}
fn unit_mm(s: &str) -> bool {
    let l = s
        .to_lowercase()
        .replace('（', "(")
        .replace('）', ")")
        .replace(' ', "");
    l == "(mm)" || l == "mm" || l.contains("(mm)") || s.contains("毫米")
}
fn class(s: &str) -> Option<&'static str> {
    let l = s.to_lowercase();
    if s.contains("幕墙") || l.contains("curtain wall") {
        Some("curtain_wall")
    } else if s.contains('窗') || l.contains("window") {
        Some("window")
    } else if s.contains('门') || l.contains("door") {
        Some("door")
    } else if s.contains("洞口") || l == "opening" {
        Some("unfilled_opening")
    } else {
        None
    }
}
fn point(v: &Value) -> Option<[f64; 2]> {
    let p = serde_json::from_value::<[f64; 3]>(v.clone()).ok()?;
    p.iter().all(|x| x.is_finite()).then_some([p[0], p[1]])
}
fn line(v: &Value) -> Option<[[f64; 2]; 2]> {
    if v["kind"] != "line" {
        return None;
    }
    Some([
        [v["start"]["x"].as_f64()?, v["start"]["y"].as_f64()?],
        [v["end"]["x"].as_f64()?, v["end"]["y"].as_f64()?],
    ])
}
fn project(p: [f64; 2], o: [f64; 2], u: [f64; 2]) -> [f64; 2] {
    let x = p[0] - o[0];
    let y = p[1] - o[1];
    [x * u[0] + y * u[1], -x * u[1] + y * u[0]]
}
pub(super) fn schedule_layers(labels: &Value) -> BTreeSet<String> {
    labels["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            text(r)
                .is_some_and(|s| code_header(s) || size_header(s) || split_header_role(s).is_some())
        })
        .filter_map(|r| {
            r["native_row"]["effective_layer"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}
fn label_rows(inventory: &Value) -> Vec<Row<'_>> {
    inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| {
            Some(Row {
                text: text(x)?,
                xy: point(&x["native_row"]["nominal_world_anchor_metres"])?,
                evidence: x,
            })
        })
        .collect()
}
// Separate dimension columns are common in ordinary CAD schedules. Retain the
// actual header, grid and numeric locators; never infer a dimension from a code.
fn split_header_role(s: &str) -> Option<&'static str> {
    let l = s.to_lowercase();
    if !unit_mm(s) {
        return None;
    }
    if l.contains("窗台高") || l.contains("sill height") {
        Some("sill")
    } else if l.contains("洞口宽") || l.contains("opening width") {
        Some("width")
    } else if l.contains("洞口高") || l.contains("opening height") {
        Some("height")
    } else {
        None
    }
}
fn split_schedule_rows(inventory: &Value, labels: &[Row<'_>], code: &Regex) -> Vec<Value> {
    let mut out = Vec::new();
    for header in labels.iter().filter(|r| code_header(r.text)) {
        let layer = &header.evidence["native_row"]["effective_layer"];
        let path = &header.evidence["native_row"]["occurrence_path"];
        let local = labels
            .iter()
            .filter(|r| {
                r.evidence["native_row"]["effective_layer"] == *layer
                    && r.evidence["native_row"]["occurrence_path"] == *path
            })
            .collect::<Vec<_>>();
        let Some(width) = local
            .iter()
            .filter(|r| split_header_role(r.text) == Some("width"))
            .min_by(|a, b| {
                (a.xy[0] - header.xy[0])
                    .hypot(a.xy[1] - header.xy[1])
                    .total_cmp(&(b.xy[0] - header.xy[0]).hypot(b.xy[1] - header.xy[1]))
            })
            .copied()
        else {
            continue;
        };
        let d = (width.xy[0] - header.xy[0]).hypot(width.xy[1] - header.xy[1]);
        if d <= 1e-6 {
            continue;
        }
        let u = [
            (width.xy[0] - header.xy[0]) / d,
            (width.xy[1] - header.xy[1]) / d,
        ];
        let proj = |r: &Row<'_>| project(r.xy, header.xy, u);
        let aligned = |r: &&Row<'_>| proj(r)[1].abs() <= d * 0.08;
        let unique = |role: &str| {
            let v = local
                .iter()
                .copied()
                .filter(aligned)
                .filter(|r| split_header_role(r.text) == Some(role))
                .collect::<Vec<_>>();
            if v.len() == 1 {
                Some(v[0])
            } else {
                None
            }
        };
        let (Some(h), Some(sill_h)) = (unique("height"), unique("sill")) else {
            continue;
        };
        let types = local
            .iter()
            .copied()
            .filter(aligned)
            .filter(|r| {
                type_header(r.text)
                    || r.text.contains("备注")
                    || r.text.to_lowercase().contains("remark")
            })
            .collect::<Vec<_>>();
        if types.len() != 1 {
            continue;
        };
        let ty = types[0];
        let cols = [0., d, proj(h)[0], proj(sill_h)[0], proj(ty)[0]];
        if cols
            .iter()
            .enumerate()
            .any(|(i, x)| cols[..i].iter().any(|y| (x - y).abs() < d * 0.12))
        {
            continue;
        }
        let xmin = cols.iter().copied().fold(f64::INFINITY, f64::min);
        let xmax = cols.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut horizontal = Vec::new();
        let mut vertical = Vec::new();
        for r in inventory["semantic_records"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["source_record_reference"]["layer"] == *layer)
        {
            for q in r["actual_native_segments"].as_array().into_iter().flatten() {
                let Some([a, b]) = line(&q["curve"]) else {
                    continue;
                };
                let (a, b) = (project(a, header.xy, u), project(b, header.xy, u));
                let mut reference = r["source_record_reference"].clone();
                reference["segment"] = q["segment"].clone();
                reference["native_curve_receipt_sha256"] = q["native_curve_receipt_sha256"].clone();
                if (a[1] - b[1]).abs() <= d * 0.005
                    && a[0].min(b[0]) < xmin
                    && a[0].max(b[0]) > xmax
                {
                    horizontal.push(((a[1] + b[1]) * 0.5, reference));
                } else if (a[0] - b[0]).abs() <= d * 0.005
                    && a[1].min(b[1]) < 0.
                    && a[1].max(b[1]) > 0.
                {
                    vertical.push((
                        (a[0] + b[0]) * 0.5,
                        a[1].min(b[1]),
                        a[1].max(b[1]),
                        reference,
                    ));
                }
            }
        }
        horizontal.sort_by(|a, b| a.0.total_cmp(&b.0));
        horizontal.dedup_by(|a, b| (a.0 - b.0).abs() < d * 0.005);
        vertical.sort_by(|a, b| a.0.total_cmp(&b.0));
        let cells = cols
            .iter()
            .map(|x| vertical.windows(2).find(|v| v[0].0 < *x && *x < v[1].0))
            .collect::<Option<Vec<_>>>();
        let Some(cells) = cells else {
            continue;
        };
        if cells.iter().enumerate().any(|(i, c)| {
            cells[..i]
                .iter()
                .any(|o| o[0].0 == c[0].0 && o[1].0 == c[1].0)
        }) {
            continue;
        }
        for row in horizontal.windows(2).filter(|r| r[0].0 > 0. || r[1].0 < 0.) {
            let y0 = row[0].0;
            let y1 = row[1].0;
            if cells.iter().any(|c| {
                c.iter()
                    .any(|v| v.1 > y0 + d * 0.005 || v.2 < y1 - d * 0.005)
            }) {
                continue;
            }
            let field = |i: usize| {
                let v = local
                    .iter()
                    .copied()
                    .filter(|r| {
                        let q = proj(r);
                        cells[i][0].0 < q[0] && q[0] < cells[i][1].0 && y0 < q[1] && q[1] < y1
                    })
                    .collect::<Vec<_>>();
                if v.len() == 1 {
                    Some(v[0])
                } else {
                    None
                }
            };
            let (Some(mark), Some(wr), Some(hr), Some(tr)) =
                (field(0), field(1), field(2), field(4))
            else {
                continue;
            };
            if !code.is_match(mark.text) {
                continue;
            };
            let Some(c) = class(tr.text) else {
                continue;
            };
            let (Ok(w), Ok(hh)) = (wr.text.parse::<i64>(), hr.text.parse::<i64>()) else {
                continue;
            };
            if w <= 0 || hh <= 0 {
                continue;
            }
            let sill = field(3).and_then(|r| {
                r.text
                    .parse::<i64>()
                    .ok()
                    .filter(|s| *s >= 0)
                    .map(|s| (s, r.evidence))
            });
            out.push(json!({"opening_code":mark.text,"class":c,"width_mm":w,"height_mm":hh,"sill_mm":sill.map(|s|s.0),"actual_sill_label":sill.map(|s|s.1),"actual_code_label":mark.evidence,"actual_width_label":wr.evidence,"actual_height_label":hr.evidence,"actual_type_label":tr.evidence,"actual_type_cell_boundaries":[row[0].1,row[1].1],"header_evidence":[header.evidence,width.evidence,h.evidence,sill_h.evidence,ty.evidence],"actual_column_boundaries":cells.iter().map(|c|[&c[0].3,&c[1].3]).collect::<Vec<_>>(),"measurement_verified":false}));
        }
    }
    out
}
pub(super) fn schedule(inventory: &Value) -> Value {
    let labels = label_rows(inventory);
    let mut collected = Vec::new();
    let code = Regex::new(r"^[\p{L}][\p{L}0-9._'’-]*[0-9][\p{L}0-9._'’-]*$").unwrap();
    let dim = Regex::new(r"(?i)^\s*(\d{2,5})\s*[x×*]\s*(\d{2,5})\s*$").unwrap();
    let rows = inventory["semantic_records"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    for header in labels.iter().filter(|r| code_header(r.text)) {
        let layer = &header.evidence["native_row"]["effective_layer"];
        let local = labels
            .iter()
            .filter(|r| {
                r.evidence["native_row"]["effective_layer"] == *layer
                    && r.evidence["native_row"]["occurrence_path"]
                        == header.evidence["native_row"]["occurrence_path"]
            })
            .collect::<Vec<_>>();
        let Some((dist, size)) = local
            .iter()
            .filter(|r| size_header(r.text))
            .map(|r| ((r.xy[0] - header.xy[0]).hypot(r.xy[1] - header.xy[1]), *r))
            .filter(|(d, _)| *d > 1e-6)
            .min_by(|a, b| a.0.total_cmp(&b.0))
        else {
            continue;
        };
        let u = [
            (size.xy[0] - header.xy[0]) / dist,
            (size.xy[1] - header.xy[1]) / dist,
        ];
        let tolerance = dist * 0.24;
        let Some(unit) = local.iter().find(|r| {
            let q = project(r.xy, header.xy, u);
            unit_mm(r.text) && q[1].abs() < dist * 0.12 && q[0] >= dist * 0.7 && q[0] <= dist * 1.9
        }) else {
            continue;
        };
        let Some(type_h) = local
            .iter()
            .filter(|r| {
                let q = project(r.xy, header.xy, u);
                type_header(r.text) && q[0] < 0. && q[1].abs() < dist * 0.12
            })
            .min_by(|a, b| {
                project(a.xy, header.xy, u)[0]
                    .abs()
                    .total_cmp(&project(b.xy, header.xy, u)[0].abs())
            })
        else {
            continue;
        };
        let tx = project(type_h.xy, header.xy, u)[0];
        // Source horizontal edges that actually span type and code columns bound
        // the merged group cells. No nearest-name heuristic across those cells.
        let mut separators = Vec::<(f64, Value)>::new();
        for r in rows
            .iter()
            .filter(|r| r["source_record_reference"]["layer"] == *layer)
        {
            for q in r["actual_native_segments"].as_array().into_iter().flatten() {
                let Some([a, b]) = line(&q["curve"]) else {
                    continue;
                };
                let (a, b) = (project(a, header.xy, u), project(b, header.xy, u));
                if (a[1] - b[1]).abs() <= dist * 0.005
                    && a[0].min(b[0]) < tx
                    && a[0].max(b[0]) > dist
                {
                    let mut reference = r["source_record_reference"].clone();
                    reference["segment"] = q["segment"].clone();
                    reference["native_curve_receipt_sha256"] =
                        q["native_curve_receipt_sha256"].clone();
                    separators.push(((a[1] + b[1]) * 0.5, reference));
                }
            }
        }
        separators.sort_by(|a, b| a.0.total_cmp(&b.0));
        separators.dedup_by(|a, b| (a.0 - b.0).abs() < dist * 0.005);
        let code_rows = local
            .iter()
            .filter(|r| {
                let q = project(r.xy, header.xy, u);
                code.is_match(r.text) && q[0].abs() <= tolerance && q[1].abs() > dist * 0.1
            })
            .collect::<Vec<_>>();
        for r in code_rows {
            let y = project(r.xy, header.xy, u)[1];
            let Some(cell) = separators.windows(2).find(|g| g[0].0 < y && y < g[1].0) else {
                continue;
            };
            let types = local
                .iter()
                .filter_map(|t| {
                    let c = class(t.text)?;
                    let q = project(t.xy, header.xy, u);
                    ((q[0] - tx).abs() <= tolerance && cell[0].0 < q[1] && q[1] < cell[1].0)
                        .then_some((c, *t))
                })
                .collect::<Vec<_>>();
            if types.len() != 1 {
                continue;
            }
            let sizes = local
                .iter()
                .filter_map(|s| {
                    let c = dim.captures(s.text)?;
                    let q = project(s.xy, header.xy, u);
                    ((q[0] - dist).abs() <= tolerance && (q[1] - y).abs() < dist * 0.08).then_some(
                        (
                            c.get(1)?.as_str().parse::<i64>().ok()?,
                            c.get(2)?.as_str().parse::<i64>().ok()?,
                            *s,
                        ),
                    )
                })
                .collect::<Vec<_>>();
            if sizes.len() != 1 {
                continue;
            }
            let (w, h, s) = sizes[0];
            if w <= 0 || h <= 0 {
                continue;
            }
            collected.push(json!({"opening_code":r.text,"class":types[0].0,"width_mm":w,"height_mm":h,"actual_code_label":r.evidence,"actual_size_label":s.evidence,"actual_type_label":types[0].1.evidence,"actual_type_cell_boundaries":[cell[0].1,cell[1].1],"header_evidence":[header.evidence,size.evidence,type_h.evidence,unit.evidence],"measurement_verified":false}));
        }
    }
    collected.extend(split_schedule_rows(inventory, &labels, &code));
    let mut by_code = BTreeMap::<String, Vec<Value>>::new();
    for r in collected {
        by_code
            .entry(r["opening_code"].as_str().unwrap().into())
            .or_default()
            .push(r);
    }
    let rows = by_code.into_iter().map(|(code,rows)| {
        let signature=json!([rows[0]["class"],rows[0]["width_mm"],rows[0]["height_mm"]]);
        let consistent=rows.iter().all(|r|json!([r["class"],r["width_mm"],r["height_mm"]])==signature);
        let sills=rows.iter().filter_map(|r|r["sill_mm"].as_i64()).collect::<BTreeSet<_>>();
        let sill=(sills.len()==1).then(||*sills.iter().next().unwrap());
        json!({"opening_code":code,"state":if consistent{"consistent_source_schedule"}else{"ambiguous_source_schedule"},"class":if consistent{rows[0]["class"].clone()}else{Value::Null},"width_mm":if consistent{rows[0]["width_mm"].clone()}else{Value::Null},"height_mm":if consistent{rows[0]["height_mm"].clone()}else{Value::Null},"sill_mm":if consistent{sill}else{None},"sill_conflicting":sills.len()>1,"actual_source_rows":rows})
    }).collect::<Vec<_>>();
    json!({"schema":"tomoai.dxf-opening-source-schedule/1","source_id":inventory["source_id"],"source_sha256":inventory["source_sha256"],"rows":rows,"geometry_written":false,"measurement_verified":false})
}

fn inside(p: [f64; 2], scope: [f64; 4]) -> bool {
    scope[0] <= p[0] && p[0] <= scope[2] && scope[1] <= p[1] && p[1] <= scope[3]
}
#[derive(Clone)]
struct Segment {
    a: [f64; 2],
    b: [f64; 2],
    reference: Value,
}
fn segments(records: &[&Value]) -> Vec<Segment> {
    records
        .iter()
        .flat_map(|r| {
            r["actual_native_segments"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    let [a, b] = line(&s["curve"])?;
                    let mut reference = r["source_record_reference"].clone();
                    reference["segment"] = s["segment"].clone();
                    reference["native_curve_receipt_sha256"] =
                        s["native_curve_receipt_sha256"].clone();
                    Some(Segment { a, b, reference })
                })
        })
        .collect()
}
fn rect_from_jambs(
    symbol: &[Segment],
    walls: &[Segment],
    width: f64,
    tol: f64,
) -> Option<([[f64; 2]; 2], Vec<Value>)> {
    let bounds: [[f64; 2]; 2] = [
        std::array::from_fn(|k| {
            symbol
                .iter()
                .flat_map(|s| [s.a[k], s.b[k]])
                .min_by(f64::total_cmp)
                .unwrap()
        }),
        std::array::from_fn(|k| {
            symbol
                .iter()
                .flat_map(|s| [s.a[k], s.b[k]])
                .max_by(f64::total_cmp)
                .unwrap()
        }),
    ];
    let mut matches = Vec::new();
    for axis in 0..2 {
        let trans = 1 - axis;
        let candidates = walls
            .iter()
            .filter(|s| {
                (s.a[axis] - s.b[axis]).abs() <= tol
                    && (s.a[trans] - s.b[trans]).abs() > tol
                    && s.a[trans].max(s.b[trans]) + tol >= bounds[0][trans]
                    && s.a[trans].min(s.b[trans]) - tol <= bounds[1][trans]
                    && (s.a[axis] >= bounds[0][axis] - width - tol
                        && s.a[axis] <= bounds[1][axis] + width + tol)
            })
            .collect::<Vec<_>>();
        for (i, a) in candidates.iter().enumerate() {
            for b in &candidates[i + 1..] {
                let x = (a.a[axis] + a.b[axis]) * 0.5;
                let y = (b.a[axis] + b.b[axis]) * 0.5;
                let (lo, hi) = (x.min(y), x.max(y));
                if (hi - lo - width).abs() > 2. * tol
                    || bounds[0][axis] < lo - tol
                    || bounds[1][axis] > hi + tol
                {
                    continue;
                }
                // Door leaf symbols occasionally omit hinge/jamb clearance; their
                // complete projected span must still explain a substantial opening.
                if bounds[1][axis] - bounds[0][axis] < width * 0.75 {
                    continue;
                }
                let t0 = a.a[trans].min(a.b[trans]).max(b.a[trans].min(b.b[trans]));
                let t1 = a.a[trans].max(a.b[trans]).min(b.a[trans].max(b.b[trans]));
                if t1 - t0 <= tol || t1 < bounds[0][trans] - tol || t0 > bounds[1][trans] + tol {
                    continue;
                }
                let mut result = [[0.; 2]; 2];
                result[0][axis] = lo;
                result[1][axis] = hi;
                result[0][trans] = t0;
                result[1][trans] = t1;
                matches.push((result, vec![a.reference.clone(), b.reference.clone()]));
            }
        }
    }
    let first = matches.first()?.clone();
    matches
        .iter()
        .all(|(b, _)| (0..2).all(|i| (0..2).all(|j| (b[i][j] - first.0[i][j]).abs() <= tol)))
        .then_some(first)
}
/// A directly authored opening mark need not be inside an INSERT. Match its
/// actual label anchor to exactly one pair of drawn jambs separated by the
/// independently read schedule width. Do not use a nearest-wall heuristic.
fn direct_mark_jambs(
    anchor: [f64; 2],
    walls: &[Segment],
    width: f64,
    tol: f64,
) -> Option<([[f64; 2]; 2], Vec<Value>)> {
    direct_mark_jamb_candidates(anchor, walls, width, tol, None)
}
fn direct_mark_jamb_candidates(
    anchor: [f64; 2],
    walls: &[Segment],
    width: f64,
    tol: f64,
    adjacent_walls: Option<&[Segment]>,
) -> Option<([[f64; 2]; 2], Vec<Value>)> {
    let mut matches = Vec::<([[f64; 2]; 2], Vec<Value>)>::new();
    for axis in 0..2 {
        let tr = 1 - axis;
        let near = walls
            .iter()
            .filter(|s| {
                (s.a[axis] - s.b[axis]).abs() <= tol
                    && (s.a[tr] - s.b[tr]).abs() > tol
                    && (s.a[axis] - anchor[axis]).abs() <= width * 1.5
                    && anchor[tr] >= s.a[tr].min(s.b[tr]) - width
                    && anchor[tr] <= s.a[tr].max(s.b[tr]) + width
            })
            .collect::<Vec<_>>();
        for (i, a) in near.iter().enumerate() {
            for b in &near[i + 1..] {
                let lo = a.a[axis].min(b.a[axis]);
                let hi = a.a[axis].max(b.a[axis]);
                let t0 = a.a[tr].min(a.b[tr]).max(b.a[tr].min(b.b[tr]));
                let t1 = a.a[tr].max(a.b[tr]).min(b.a[tr].max(b.b[tr]));
                if (hi - lo - width).abs() > 2. * tol
                    || t1 - t0 <= tol
                    || t1 - t0 > width * 0.5
                    || anchor[axis] < lo - width * 0.1
                    || anchor[axis] > hi + width * 0.1
                {
                    continue;
                }
                let d = (lo - anchor[axis])
                    .max(0.)
                    .max(anchor[axis] - hi)
                    .hypot((t0 - anchor[tr]).max(0.).max(anchor[tr] - t1));
                if d > width {
                    continue;
                }
                let mut r = [[0.; 2]; 2];
                r[0][axis] = lo;
                r[1][axis] = hi;
                r[0][tr] = t0;
                r[1][tr] = t1;
                // A jamb drawn on the opening/symbol layer is usable only when
                // both of its actual ends meet finite longitudinal wall edges.
                // This also excludes a same-width swung door leaf.
                if let Some(support) = adjacent_walls {
                    if ![lo, hi].iter().all(|end| {
                        [t0, t1].iter().all(|face| {
                            support.iter().any(|s| {
                                (s.a[tr] - face).abs() <= tol
                                    && (s.b[tr] - face).abs() <= tol
                                    && (s.a[axis] - s.b[axis]).abs() > tol
                                    && if *end == lo {
                                        (s.a[axis].max(s.b[axis]) - end).abs() <= tol
                                    } else {
                                        (s.a[axis].min(s.b[axis]) - end).abs() <= tol
                                    }
                            })
                        })
                    }) {
                        continue;
                    }
                }
                if !matches
                    .iter()
                    .any(|(v, _)| (0..2).all(|i| (0..2).all(|j| (v[i][j] - r[i][j]).abs() <= tol)))
                {
                    matches.push((r, vec![a.reference.clone(), b.reference.clone()]));
                }
            }
        }
    }
    if matches.len() == 1 {
        matches.pop()
    } else {
        None
    }
}
/// A real opening jamb can anchor short adjacent wall faces that a generic
/// length/width or connected-component grouping does not resolve. Carry only
/// the finite overlap of two actual wall lines, never extend a source edge.
pub(super) fn adjacent_wall_face_candidates(
    inventory: &Value,
    scope: [f64; 4],
    openings: &Value,
    tol: f64,
) -> Vec<Value> {
    let rows = inventory["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            r["semantic_candidates"] == json!(["wall"]) && r["native_disposition"] == "accepted"
        })
        .collect::<Vec<_>>();
    let walls = segments(&rows)
        .into_iter()
        .filter(|s| inside(s.a, scope) && inside(s.b, scope))
        .collect::<Vec<_>>();
    let role_rows = inventory["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            matches!(
                r["semantic_candidates"][0].as_str(),
                Some("door" | "window" | "curtain_wall")
            ) && r["semantic_candidates"]
                .as_array()
                .is_some_and(|a| a.len() == 1)
                && r["native_disposition"] == "accepted"
        })
        .collect::<Vec<_>>();
    let role_jambs = segments(&role_rows)
        .into_iter()
        .filter(|s| inside(s.a, scope) && inside(s.b, scope))
        .collect::<Vec<_>>();
    let mut out: Vec<Value> = Vec::new();
    for opening in openings["accepted_candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["actual_opening_footprint_basis"] == "actual_source_wall_jamb_pair")
    {
        let Ok(r) = serde_json::from_value::<[[f64; 2]; 2]>(
            opening["rough_opening_footprint_xy_m"].clone(),
        ) else {
            continue;
        };
        let axis = if r[1][0] - r[0][0] >= r[1][1] - r[0][1] {
            0
        } else {
            1
        };
        let tr = 1 - axis;
        let same_rect = |a: [[f64; 2]; 2], b: [[f64; 2]; 2]| {
            (0..2).all(|i| (0..2).all(|j| (a[i][j] - b[i][j]).abs() <= tol))
        };
        for end in 0..2 {
            let jamb = r[end][axis];
            let jamb_refs = opening["actual_wall_jamb_references"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|j| {
                    walls.iter().chain(role_jambs.iter()).any(|s| {
                        &s.reference == *j
                            && (s.a[axis] - jamb).abs() <= tol
                            && (s.b[axis] - jamb).abs() <= tol
                            && s.a[tr].min(s.b[tr]) <= r[0][tr] + tol
                            && s.a[tr].max(s.b[tr]) >= r[1][tr] - tol
                    })
                })
                .cloned()
                .collect::<Vec<_>>();
            if jamb_refs.len() != 1 {
                continue;
            }
            let face = |k: usize| {
                walls
                    .iter()
                    .filter(|s| {
                        (s.a[tr] - r[k][tr]).abs() <= tol
                            && (s.b[tr] - r[k][tr]).abs() <= tol
                            && (s.a[axis] - s.b[axis]).abs() > tol
                            && if end == 0 {
                                (s.a[axis].max(s.b[axis]) - jamb).abs() <= tol
                            } else {
                                (s.a[axis].min(s.b[axis]) - jamb).abs() <= tol
                            }
                    })
                    .collect::<Vec<_>>()
            };
            let lo_faces = face(0);
            let hi_faces = face(1);
            let mut matches: Vec<([[f64; 2]; 2], Vec<Value>)> = Vec::new();
            for a in &lo_faces {
                for b in &hi_faces {
                    let lo = a.a[axis].min(a.b[axis]).max(b.a[axis].min(b.b[axis]));
                    let hi = a.a[axis].max(a.b[axis]).min(b.a[axis].max(b.b[axis]));
                    if hi - lo <= tol {
                        continue;
                    }
                    let mut rect = [[0.; 2]; 2];
                    rect[0][axis] = lo;
                    rect[1][axis] = hi;
                    rect[0][tr] = a.a[tr].max(a.b[tr]);
                    rect[1][tr] = b.a[tr].min(b.b[tr]);
                    if rect[1][tr] - rect[0][tr] <= tol {
                        continue;
                    }
                    let refs = vec![
                        a.reference.clone(),
                        b.reference.clone(),
                        jamb_refs[0].clone(),
                    ];
                    if !matches.iter().any(|(x, _)| same_rect(*x, rect)) {
                        matches.push((rect, refs))
                    }
                }
            }
            let [(rect, refs)] = matches.as_slice() else {
                continue;
            };
            if let Some(existing) = out.iter_mut().find(|c| {
                serde_json::from_value::<[[f64; 2]; 2]>(c["nominal_overlap_bounds_xy_m"].clone())
                    .ok()
                    .is_some_and(|b| same_rect(b, *rect))
            }) {
                existing["actual_adjacent_opening_candidate_ids"]
                    .as_array_mut()
                    .unwrap()
                    .push(opening["component_candidate_id"].clone());
                let old = existing["source_segment_references"]
                    .as_array_mut()
                    .unwrap();
                for r in refs {
                    if !old.contains(r) {
                        old.push(r.clone())
                    }
                }
                continue;
            }
            let id = crate::agent_loop::hash(
                &serde_json::to_vec(&json!([
                    "actual_source_jamb_anchored_finite_wall_face_overlap",
                    inventory["source_sha256"],
                    refs,
                    rect
                ]))
                .unwrap(),
            );
            out.push(json!({"component_candidate_id":id,"semantic_candidates":["wall"],"geometry_basis":"actual_source_jamb_anchored_finite_wall_face_overlap",
                "nominal_overlap_bounds_xy_m":rect,"source_segment_references":refs,
                "actual_adjacent_opening_candidate_ids":[opening["component_candidate_id"]],"source_span_pair_unambiguous":true,"boundary_ends_verified":false,
                "candidate_only":true,"semantic_verified":false,"native_brep_generated":false,"measurement_verified":false}));
        }
    }
    out
}

fn touches_rect(s: &Segment, r: [[f64; 2]; 2], tol: f64) -> bool {
    (0..2).all(|k| s.a[k].min(s.b[k]) <= r[1][k] + tol && s.a[k].max(s.b[k]) >= r[0][k] - tol)
}
fn thin_symbol_rect(
    symbol: &[Segment],
    width: f64,
    tol: f64,
    class: &str,
) -> Option<[[f64; 2]; 2]> {
    let bounds: [[f64; 2]; 2] = [
        std::array::from_fn(|k| {
            symbol
                .iter()
                .flat_map(|s| [s.a[k], s.b[k]])
                .min_by(f64::total_cmp)
                .unwrap()
        }),
        std::array::from_fn(|k| {
            symbol
                .iter()
                .flat_map(|s| [s.a[k], s.b[k]])
                .max_by(f64::total_cmp)
                .unwrap()
        }),
    ];
    let axes = (0..2)
        .filter(|k| (bounds[1][*k] - bounds[0][*k] - width).abs() <= 2. * tol)
        .collect::<Vec<_>>();
    if axes.len() != 1 {
        return None;
    }
    let k = axes[0];
    let o = 1 - k;
    let depth = bounds[1][o] - bounds[0][o];
    if depth <= tol || class == "door" && depth > width * 0.25 {
        return None;
    }
    // A window frame perimeter has actual long edges at each side. Sliding door
    // leaves form a thin witnessed footprint; never use a swing arc envelope.
    if class != "door"
        && [bounds[0][o], bounds[1][o]].iter().any(|y| {
            !symbol.iter().any(|s| {
                (s.a[o] - *y).abs() <= tol
                    && (s.b[o] - *y).abs() <= tol
                    && ((s.a[k] - s.b[k]).abs() - width).abs() <= 2. * tol
            })
        })
    {
        return None;
    }
    Some(bounds)
}
/// Actual simplified filling frame/panel distinct from the rough wall aperture.
fn actual_fill_rect(
    symbol: &[Segment],
    rough: [[f64; 2]; 2],
    width: f64,
    tol: f64,
    class: &str,
) -> Option<([[f64; 2]; 2], Value)> {
    let axis = (0..2).find(|k| (rough[1][*k] - rough[0][*k] - width).abs() <= 2. * tol)?;
    let cross = 1 - axis;
    let apply = |lo: f64, hi: f64| {
        let mut r = rough;
        r[0][cross] = lo;
        r[1][cross] = hi;
        r
    };
    if class != "door" {
        let mut rails = Vec::<(f64, Value)>::new();
        for seg in symbol {
            if (seg.a[cross] - seg.b[cross]).abs() > tol
                || (seg.a[axis].min(seg.b[axis]) - rough[0][axis]).abs() > tol
                || (seg.a[axis].max(seg.b[axis]) - rough[1][axis]).abs() > tol
            {
                continue;
            }
            let p = (seg.a[cross] + seg.b[cross]) * 0.5;
            if p >= rough[0][cross] - tol && p <= rough[1][cross] + tol {
                rails.push((p, seg.reference.clone()));
            }
        }
        rails.sort_by(|a, b| a.0.total_cmp(&b.0));
        rails.dedup_by(|a, b| (a.0 - b.0).abs() <= tol);
        let inner = rails
            .iter()
            .filter(|r| r.0 > rough[0][cross] + tol && r.0 < rough[1][cross] - tol)
            .collect::<Vec<_>>();
        if inner.len() >= 2 {
            return Some((
                apply(inner.first()?.0, inner.last()?.0),
                json!({"basis":"actual_interior_full_width_symbol_glazing_rails","source_rail_references":inner.iter().map(|x|&x.1).collect::<Vec<_>>(),"nominal_simplified_filling":true}),
            ));
        }
        if let Some(r) = thin_symbol_rect(symbol, width, tol, class).filter(|r| {
            r[0][cross] >= rough[0][cross] - tol && r[1][cross] <= rough[1][cross] + tol
        }) {
            return Some((
                r,
                json!({"basis":"actual_closed_thin_window_symbol_outline"}),
            ));
        }
    } else {
        if let Some(r) = thin_symbol_rect(symbol, width, tol, class).filter(|r| {
            r[0][cross] >= rough[0][cross] - tol && r[1][cross] <= rough[1][cross] + tol
        }) {
            return Some((
                r,
                json!({"basis":"actual_planar_door_leaf_or_sliding_panel_extent"}),
            ));
        }
        let mut hinge = Vec::<(f64, f64, Value)>::new();
        for seg in symbol {
            let thickness = (seg.a[axis] - seg.b[axis]).abs();
            let plane = (seg.a[cross] + seg.b[cross]) * 0.5;
            if (seg.a[cross] - seg.b[cross]).abs() > tol
                || thickness <= tol
                || thickness >= width * 0.25
                || plane < rough[0][cross] - tol
                || plane > rough[1][cross] + tol
            {
                continue;
            }
            // Witness the short hinge-side end and its two long leaf boundaries.
            let side = |p: [f64; 2]| {
                symbol.iter().any(|q| {
                    let mate = if (q.a[0] - p[0]).hypot(q.a[1] - p[1]) <= tol {
                        q.b
                    } else if (q.b[0] - p[0]).hypot(q.b[1] - p[1]) <= tol {
                        q.a
                    } else {
                        return false;
                    };
                    (mate[axis] - p[axis]).abs() <= tol
                        && (mate[cross] - p[cross]).abs() > thickness
                        && (mate[cross] < rough[0][cross] - tol
                            || mate[cross] > rough[1][cross] + tol)
                })
            };
            if side(seg.a) && side(seg.b) {
                hinge.push((plane, thickness, seg.reference.clone()));
            }
        }
        if let Some((plane, thick, _)) = hinge.first() {
            if hinge
                .iter()
                .all(|(p, t, _)| (p - plane).abs() <= tol && (t - thick).abs() <= tol)
                && plane - thick * 0.5 >= rough[0][cross] - tol
                && plane + thick * 0.5 <= rough[1][cross] + tol
            {
                return Some((
                    apply(plane - thick * 0.5, plane + thick * 0.5),
                    json!({"basis":"actual_hinge_end_plane_and_observed_swung_leaf_thickness_simplified_closed_panel","source_leaf_end_references":hinge.iter().map(|x|&x.2).collect::<Vec<_>>(),"nominal_simplified_filling":true}),
                ));
            }
        }
    }
    None
}
fn sill(code: &str, w: i64, h: i64, notes: &[&Row<'_>]) -> Option<(i64, Value)> {
    let (base, suffix) = code.rsplit_once('.')?;
    if suffix.len() != 2 || !suffix.bytes().all(|b| b.is_ascii_digit()) || base.len() < 4 {
        return None;
    }
    let digits = base.get(base.len() - 4..)?;
    let a = digits.get(..2)?.parse::<i64>().ok()?;
    let b = digits.get(2..)?.parse::<i64>().ok()?;
    if a * 100 != w || b * 100 != h {
        return None;
    }
    let value = suffix.parse::<i64>().ok()? * 100;
    Some((
        value,
        json!({"basis":"actual_source_note_width_height_sill_code_with_nominal_decimetre_suffix_assumption","nominal_sill_mm":value,"actual_source_note":notes.first()?.evidence,"measurement_verified":false}),
    ))
}
fn actual_mark_occurrence_ids(records: &[Value], label: &Value) -> Option<Vec<u64>> {
    let path = label["native_row"]["occurrence_path"].as_array()?;
    let mut ids = Vec::new();
    for item in path {
        let r = records.iter().find(|r| {
            r["source_record_reference"]["entity_kind"] == "INSERT"
                && r["source_record_reference"]["handle"] == item["handle"]
                && r["source_record_reference"]["occurrence_path"] == json!(ids)
        })?;
        ids.push(r["source_record_reference"]["record"].as_u64()?);
    }
    Some(ids)
}
fn actual_attribute_mark_without_admitted_geometry(records: &[Value], label: &Value) -> bool {
    let native = &label["native_row"];
    if native["kind"] != "ATTRIB"
        || native["attribute_binding"].is_null()
        || native["attribute_tag"].is_null()
    {
        return false;
    }
    let Some(ids) = actual_mark_occurrence_ids(records, label).filter(|v| !v.is_empty()) else {
        return false;
    };
    // The actual mark is independently authored. A missing native INSERT
    // descendant is not proof that the original symbol physically is empty.
    // Use the direct exact jamb route only when no descendant geometry was
    // admitted, not when a real native symbol can already be interpreted.
    !records.iter().any(|r| {
        r["source_record_reference"]["occurrence_path"]
            .as_array()
            .is_some_and(|p| {
                p.len() >= ids.len() && ids.iter().zip(p).all(|(a, b)| b.as_u64() == Some(*a))
            })
            && (r["native_disposition"] == "accepted"
                || r["actual_native_segments"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty()))
    })
}
/// Native frame evidence can recover mixed-layer source symbols. It is
/// not a wall thickness or a schedule. Bind the exact original authored
/// label and source row/page identities; only admit a unique real jamb
/// rectangle with the independently read rough width.
fn native_window_segments(
    inventory: &Value,
    report: &Value,
    index: usize,
    records: &BTreeMap<u64, &Value>,
    scope: [f64; 4],
) -> Option<Segment> {
    let line = report["lines"].as_array()?.get(index)?;
    let page = report["line_pages"].as_array()?.get(index)?;
    let row = records.get(&line["ordinal"].as_u64()?)?;
    let rf = &row["source_record_reference"];
    if row["native_disposition"] != "accepted"
        || rf["handle"] != line["handle"]
        || rf["physical_source_line"] != line["source_line"]
        || rf["occurrence_path"] != line["occurrence_path"]
        || rf["entity_kind"] != line["source_kind"]
    {
        return None;
    }
    let idx = page["curve_page"].as_u64()? as usize;
    let pp = inventory["source_pages"].as_array()?.get(idx)?;
    let source_pin = &pp["native_receipt_sha256"];
    if !row["actual_native_segment_receipt_sha256s"]
        .as_array()?
        .contains(source_pin)
    {
        return None;
    }
    let points = serde_json::from_value::<[[f64; 3]; 2]>(line["endpoints_m"].clone()).ok()?;
    let a = [points[0][0], points[0][1]];
    let b = [points[1][0], points[1][1]];
    if !inside(a, scope) || !inside(b, scope) {
        return None;
    }
    let mut reference = rf.clone();
    reference["segment"] = line["segment"].clone();
    reference["native_curve_receipt_sha256"] = source_pin.clone();
    Some(Segment { a, b, reference })
}
fn native_window_matches<'a>(
    inventory: &Value,
    report: &Value,
    labels: &'a [Row<'a>],
    by_code: &BTreeMap<String, &Value>,
    scope: [f64; 4],
    tol: f64,
) -> Vec<(&'a Row<'a>, [[f64; 2]; 2], Vec<Value>, Vec<Segment>, Value)> {
    let records = inventory["semantic_records"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| Some((r["source_record_reference"]["record"].as_u64()?, r)))
        .collect::<BTreeMap<_, _>>();
    // Index scoped scheduled marks once; the full native identity comparison
    // below still distinguishes repeated codes/occurrences.
    let mut marks_by_text = BTreeMap::<&str, Vec<(&Row<'_>, &Value)>>::new();
    for l in labels.iter().filter(|l| inside(l.xy, scope)) {
        let Some(r) = by_code.get(l.text) else {
            continue;
        };
        if matches!(r["class"].as_str(), Some("window" | "curtain_wall")) {
            if let Some(text) = l.evidence["native_row"]["display_text"].as_str() {
                marks_by_text.entry(text).or_default().push((l, *r));
            }
        }
    }
    let mut matches = Vec::new();
    for c in report["windows"].as_array().into_iter().flatten() {
        let Some((label, row)) = (|| {
            let mut marks: Vec<(&Row<'_>, &Value)> = Vec::new();
            for pair in c["labels"].as_array()? {
                let i = pair[0].as_u64()? as usize;
                let native = report["labels"].as_array()?.get(i)?;
                let Some(text) = native["display_text"].as_str() else {
                    continue;
                };
                for &(l, r) in marks_by_text.get(text).into_iter().flatten() {
                    let actual = &l.evidence["native_row"];
                    if actual["source"] == native["source"]
                        && actual["occurrence_path"] == native["occurrence_path"]
                        && actual["display_text"] == native["display_text"]
                        && !marks.iter().any(|(old, _)| std::ptr::eq(*old, l))
                    {
                        marks.push((l, r));
                    }
                }
            }
            let [(l, r)] = marks.as_slice() else {
                return None;
            };
            Some((*l, *r))
        })() else {
            continue;
        };
        let Some(width) = row["width_mm"].as_i64().map(|v| v as f64 * 0.001) else {
            continue;
        };
        if c["width_m"]
            .as_f64()
            .is_none_or(|w| (w - width).abs() > 2. * tol)
        {
            continue;
        }
        let get = |v: &Value| {
            native_window_segments(inventory, report, v.as_u64()? as usize, &records, scope)
        };
        let Some(symbol) = c["parallel_lines"]
            .as_array()
            .and_then(|v| v.iter().map(get).collect::<Option<Vec<_>>>())
        else {
            continue;
        };
        if symbol.len() < 2 {
            continue;
        }
        let Some(ends) = c["wall_end_lines"].as_array().filter(|v| v.len() == 2) else {
            continue;
        };
        let Some(left) = ends[0]
            .as_array()
            .and_then(|v| v.iter().map(get).collect::<Option<Vec<_>>>())
        else {
            continue;
        };
        let Some(right) = ends[1]
            .as_array()
            .and_then(|v| v.iter().map(get).collect::<Option<Vec<_>>>())
        else {
            continue;
        };
        if left.is_empty() || right.is_empty() {
            continue;
        }
        let all = left.iter().chain(&right).cloned().collect::<Vec<_>>();
        let Some((rect, jambs)) = rect_from_jambs(&symbol, &all, width, tol) else {
            continue;
        };
        if jambs.len() != 2
            || !((left.iter().any(|s| s.reference == jambs[0])
                && right.iter().any(|s| s.reference == jambs[1]))
                || (left.iter().any(|s| s.reference == jambs[1])
                    && right.iter().any(|s| s.reference == jambs[0])))
        {
            continue;
        }
        let witness = json!({"basis":"actual_native_parallel_window_with_independent_schedule_and_jambs",
            "report_sha256":inventory["native_building_evidence"]["report_sha256"],"actual_native_candidate":c,
            "measurement_verified":false,"construction_approved":false});
        matches.push((label, rect, jambs, symbol, witness));
    }
    // The same label or the same physical aperture must not be assigned twice.
    let mut unique = Vec::new();
    for (i, x) in matches.iter().enumerate() {
        if matches.iter().enumerate().any(|(j, y)| {
            i != j
                && (std::ptr::eq(x.0, y.0)
                    || (0..2).all(|k| (0..2).all(|a| (x.1[k][a] - y.1[k][a]).abs() <= tol)))
        }) {
            continue;
        }
        unique.push(x.clone());
    }
    unique
}
pub(super) fn opening_candidates(inventory: &Value, scope: [f64; 4], tol: f64) -> Value {
    let schedule = schedule(inventory);
    let labels = label_rows(inventory);
    let notes = labels
        .iter()
        .filter(|r| {
            r.text.contains("编号")
                && r.text.contains("窗台高度")
                && r.text.contains("宽度")
                && r.text.contains("高度")
        })
        .collect::<Vec<_>>();
    let mut by_code = BTreeMap::<String, &Value>::new();
    for row in schedule["rows"].as_array().into_iter().flatten() {
        if row["state"] == "consistent_source_schedule" {
            by_code.insert(row["opening_code"].as_str().unwrap().into(), row);
        }
    }
    let records = inventory["semantic_records"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let wall_rows = records
        .iter()
        .filter(|r| r["semantic_candidates"] == json!(["wall"]))
        .collect::<Vec<_>>();
    let walls = segments(&wall_rows)
        .into_iter()
        .filter(|s| inside(s.a, scope) && inside(s.b, scope))
        .collect::<Vec<_>>();
    let direct_symbols = |class: &str, rect: [[f64; 2]; 2]| {
        let source = records
            .iter()
            .filter(|r| r["semantic_candidates"] == json!([class]))
            .collect::<Vec<_>>();
        segments(&source)
            .into_iter()
            .filter(|s| touches_rect(s, rect, tol))
            .collect::<Vec<_>>()
    };
    let direct_labels = labels
        .iter()
        .filter(|l| {
            inside(l.xy, scope)
                && by_code.contains_key(l.text)
                && (l.evidence["native_row"]["occurrence_path"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
                    || actual_attribute_mark_without_admitted_geometry(records, &l.evidence))
        })
        .filter_map(|l| {
            let row = by_code[l.text];
            let w = row["width_mm"].as_i64()? as f64 * 0.001;
            let (rect, refs) = direct_mark_jambs(l.xy, &walls, w, tol).or_else(|| {
                let role = records
                    .iter()
                    .filter(|r| {
                        r["semantic_candidates"] == json!([row["class"]])
                            && r["native_disposition"] == "accepted"
                    })
                    .collect::<Vec<_>>();
                let symbol_lines = segments(&role)
                    .into_iter()
                    .filter(|s| inside(s.a, scope) && inside(s.b, scope))
                    .collect::<Vec<_>>();
                direct_mark_jamb_candidates(l.xy, &symbol_lines, w, tol, Some(&walls))
            })?;
            Some((l, rect, refs))
        })
        .collect::<Vec<_>>();
    let native_result = crate::dxf_building_evidence::load_from_inventory(inventory);
    let native_windows = native_result
        .as_ref()
        .ok()
        .and_then(|r| r.as_ref())
        .map(|report| native_window_matches(inventory, report, &labels, &by_code, scope, tol))
        .unwrap_or_default();
    let mut accepted = Vec::new();
    let mut unresolved = Vec::new();
    let mut seen = BTreeSet::new();
    for label in labels
        .iter()
        .filter(|r| inside(r.xy, scope) && by_code.contains_key(r.text))
    {
        let row = by_code[label.text];
        let class = row["class"].as_str().unwrap();
        let w = row["width_mm"].as_i64().unwrap();
        let h = row["height_mm"].as_i64().unwrap();
        let path = label.evidence["native_row"]["occurrence_path"].as_array();
        let ids = actual_mark_occurrence_ids(records, &label.evidence).unwrap_or_default();
        let attribute_direct =
            actual_attribute_mark_without_admitted_geometry(records, &label.evidence);
        let pending = |why: &str| json!({"opening_code":label.text,"class":class,"reason":why,"actual_instance_label":label.evidence,"source_schedule":row});
        let direct = if (ids.is_empty() && path.is_some_and(Vec::is_empty)) || attribute_direct {
            direct_labels
                .iter()
                .find(|(l, _, _)| std::ptr::eq(*l, label))
                .and_then(|(_, r, refs)| {
                    let count = direct_labels
                        .iter()
                        .filter(|(_, v, _)| {
                            (0..2).all(|i| (0..2).all(|j| (v[i][j] - r[i][j]).abs() <= tol))
                        })
                        .count();
                    (count == 1).then_some((*r, refs.clone()))
                })
        } else {
            None
        };
        let native_window = if direct.is_none() && (ids.is_empty() || attribute_direct) {
            native_windows
                .iter()
                .find(|(l, _, _, _, _)| std::ptr::eq(*l, label))
        } else {
            None
        };
        let direct =
            direct.or_else(|| native_window.map(|(_, rect, jambs, _, _)| (*rect, jambs.clone())));
        let symbol = if let Some((_, _, _, native_symbol, _)) = native_window {
            native_symbol.clone()
        } else if let Some((rect, _)) = direct.as_ref() {
            direct_symbols(class, *rect)
        } else {
            if ids.is_empty() {
                unresolved.push(pending(
                    "requires_native_symbol_occurrence_or_unique_wall_gap",
                ));
                continue;
            }
            if !seen.insert(ids.clone()) {
                continue;
            }
            let descendants = records
                .iter()
                .filter(|r| {
                    r["source_record_reference"]["occurrence_path"]
                        .as_array()
                        .is_some_and(|p| {
                            p.len() >= ids.len()
                                && ids.iter().zip(p).all(|(a, b)| b.as_u64() == Some(*a))
                        })
                })
                .collect::<Vec<_>>();
            let symbol = segments(&descendants);
            if symbol.is_empty() {
                unresolved.push(pending("actual_native_symbol_lines_unavailable"));
                continue;
            }
            symbol
        };
        if class == "unfilled_opening" {
            unresolved.push(pending("unfilled_opening_requires_wall_host_relation"));
            continue;
        }
        let geometry = direct
            .as_ref()
            .map(|(r, refs)| (*r, refs.clone(), "actual_source_wall_jamb_pair"))
            .or_else(|| {
                rect_from_jambs(&symbol, &walls, w as f64 * 0.001, tol)
                    .map(|(r, refs)| (r, refs, "actual_source_wall_jamb_pair"))
                    .or_else(|| {
                        thin_symbol_rect(&symbol, w as f64 * 0.001, tol, class)
                            .map(|r| (r, vec![], "actual_thin_symbol_span_and_schedule_width"))
                    })
            });
        let Some((rect, jambs, basis)) = geometry else {
            unresolved.push(pending("symbol_span_or_actual_wall_jambs_unresolved"));
            continue;
        };
        let (filling, mut fill_evidence) = (!symbol.is_empty()).then(|| actual_fill_rect(
            &symbol,
            rect,
            w as f64 * 0.001,
            tol,
            class,
        )).flatten()
        .unwrap_or((
            rect,
            json!({"basis":"nominal_simplified_full_opening_filling_thickness","adjustable":true}),
        ));
        if let Some((_, _, _, _, witness)) = native_window {
            fill_evidence["actual_native_parallel_window_evidence"] = witness.clone();
        }
        if attribute_direct && direct.is_some() {
            fill_evidence["actual_source_marker_fallback"] = json!({"basis":"actual_attribute_mark_and_independent_unique_finite_source_jambs","native_symbol_geometry_admitted":false,"original_symbol_geometry_unresolved":true,"actual_marker_occurrence_path":label.evidence["native_row"]["occurrence_path"],"actual_marker_source":label.evidence["native_row"]["source"],"measurement_verified":false});
        }
        let mut refs = symbol
            .iter()
            .map(|s| s.reference.clone())
            .collect::<Vec<_>>();
        if direct.is_some() {
            refs.extend(jambs.clone());
        }
        let Some((base_mm, vertical)) = (if class == "door" {
            Some((
                0,
                json!({"basis":"door_opening_bottom_at_owner_nominal_finished_floor","adjustable":true}),
            ))
        } else if let Some(value) = row["sill_mm"].as_i64() {
            Some((
                value,
                json!({"basis":"actual_source_schedule_explicit_sill_height_above_finished_floor","nominal_sill_mm":value,"actual_source_rows":row["actual_source_rows"],"measurement_verified":false}),
            ))
        } else if row["sill_conflicting"] == true {
            None
        } else {
            sill(label.text, w, h, &notes)
        }) else {
            let mut p = pending("window_sill_not_resolved_from_source_note_and_code");
            p["actual_opening_footprint_basis"] = json!(basis);
            p["rough_opening_footprint_xy_m"] = json!(rect);
            p["nominal_exact_cardinal_rectangle_xy_m"] = json!(filling);
            p["actual_filling_footprint_evidence"] = fill_evidence;
            p["actual_wall_jamb_references"] = json!(jambs);
            p["source_segment_references"] = json!(refs);
            p["direct_source_mark_unique_jamb_pair"] = json!(direct.is_some());
            if attribute_direct && direct.is_some() {
                p["actual_attribute_marker_without_admitted_symbol_geometry"] = json!(true);
            }
            unresolved.push(p);
            continue;
        };
        let identity = json!([
            inventory["source_sha256"],
            label.evidence["native_row"]["source"],
            label.evidence["native_row"]["occurrence_path"],
            class
        ]);
        let id = crate::agent_loop::hash(serde_json::to_vec(&identity).unwrap().as_slice());
        let mut admitted = json!({"component_candidate_id":id,"semantic_candidates":[class],"geometry_basis":"schedule_and_native_opening_symbol","actual_opening_footprint_basis":basis,"direct_source_mark_unique_jamb_pair":direct.is_some(),"nominal_exact_cardinal_rectangle_xy_m":filling,"rough_opening_footprint_xy_m":rect,"actual_filling_footprint_evidence":fill_evidence,"source_segment_references":refs,"actual_wall_jamb_references":jambs,"opening_schedule":row,"actual_instance_label":label.evidence,"opening_vertical_evidence":vertical,"opening_sill_offset_mm":base_mm,"opening_height_mm":h,"source_host_relationship_verified":false,"semantic_verified":false,"measurement_verified":false});
        if attribute_direct && direct.is_some() {
            admitted["actual_attribute_marker_without_admitted_symbol_geometry"] = json!(true);
        }
        accepted.push(admitted);
    }
    // A fallback marker must not claim a gap already described by another
    // actual mark/symbol (including an unresolved source sill candidate).
    let fallback = |r: &Value| {
        r["actual_attribute_marker_without_admitted_symbol_geometry"] == true
            || r["actual_filling_footprint_evidence"]["actual_native_parallel_window_evidence"]
                .is_object()
    };
    let fallback_reason = |r: &Value| {
        if r["actual_attribute_marker_without_admitted_symbol_geometry"] == true {
            "actual_attribute_mark_competes_for_same_source_opening"
        } else {
            "actual_native_window_mark_competes_for_same_source_opening"
        }
    };
    let ambiguous = |row: &Value| {
        if !fallback(row) {
            return false;
        }
        let Some(a) =
            serde_json::from_value::<[[f64; 2]; 2]>(row["rough_opening_footprint_xy_m"].clone())
                .ok()
        else {
            return false;
        };
        accepted.iter().chain(unresolved.iter()).any(|other| {
            other["actual_instance_label"] != row["actual_instance_label"]
                && serde_json::from_value::<[[f64; 2]; 2]>(
                    other["rough_opening_footprint_xy_m"].clone(),
                )
                .ok()
                .is_some_and(|b| (0..2).all(|i| (0..2).all(|j| (a[i][j] - b[i][j]).abs() <= tol)))
        })
    };
    let conflicts = accepted
        .iter()
        .chain(unresolved.iter())
        .filter(|r| ambiguous(r))
        .map(|r| r["actual_instance_label"].clone())
        .collect::<Vec<_>>();
    let mut withheld = vec![];
    accepted.retain(|r|{
        if fallback(r)&&conflicts.contains(&r["actual_instance_label"]){
            withheld.push(json!({"opening_code":r["opening_schedule"]["opening_code"],"class":r["semantic_candidates"][0],"reason":fallback_reason(r),"actual_instance_label":r["actual_instance_label"],"source_schedule":r["opening_schedule"]}));
            false
        }else{true}
    });
    for r in &mut unresolved {
        if fallback(r) && conflicts.contains(&r["actual_instance_label"]) {
            r["reason"] = json!(fallback_reason(r));
        }
    }
    unresolved.extend(withheld);
    let mut result = json!({"schema":"tomoai.dxf-source-opening-candidates/1","source_schedule":schedule,"accepted_candidates":accepted,"unresolved_candidates":unresolved,"geometry_written":false});
    if let Err(f) = native_result {
        result["native_building_evidence_fault"] = json!(f);
    }
    result
}

#[cfg(test)]
mod direct_mark_tests {
    use super::*;
    #[test]
    fn split_schedule_and_symbol_layer_jambs_require_actual_wall_edges() {
        let label = |id: usize, text: &str, x: f64, y: f64| json!({"native_label_receipt_sha256":"generic-label-page","native_row":{"source":{"handle":id.to_string()},"display_text":text,"effective_layer":"ANNOTATION","occurrence_path":[],"nominal_world_anchor_metres":[x,y,0.]}});
        let mut labels = Vec::new();
        for (i, t) in [
            "Mark",
            "Opening width (mm)",
            "Opening height (mm)",
            "Sill height (mm)",
            "Remarks",
        ]
        .iter()
        .enumerate()
        {
            labels.push(label(i, t, 10. + 2. * i as f64, 12.5));
        }
        for (i, t) in ["W7", "1000", "1200", "750", "glass window"]
            .iter()
            .enumerate()
        {
            labels.push(label(i + 5, t, 10. + 2. * i as f64, 11.5));
        }
        labels.push(label(10, "W7", 0.5, 0.35));
        let line_row = |id: usize, layer: &str, role: Option<&str>, a: [f64; 2], b: [f64; 2]| json!({"semantic_candidates":role.into_iter().collect::<Vec<_>>(),"native_disposition":"accepted","source_record_reference":{"record":id,"layer":layer,"handle":id.to_string()},"actual_native_segments":[{"segment":0,"native_curve_receipt_sha256":"generic-curves","curve":{"kind":"line","start":{"x":a[0],"y":a[1]},"end":{"x":b[0],"y":b[1]}}}]});
        let mut rows = Vec::new();
        for (i, y) in [11., 12., 13.].iter().enumerate() {
            rows.push(line_row(i, "ANNOTATION", None, [9., *y], [19., *y]));
        }
        for (i, x) in [9., 11., 13., 15., 17., 19.].iter().enumerate() {
            rows.push(line_row(10 + i, "ANNOTATION", None, [*x, 11.], [*x, 13.]));
        }
        for (i, (a, b)) in [
            ([0., 0.], [0., 0.2]),
            ([1., 0.], [1., 0.2]),
            ([0., 0.6], [0., 0.8]),
            ([1., 0.6], [1., 0.8]),
        ]
        .iter()
        .enumerate()
        {
            rows.push(line_row(30 + i, "OPENING", Some("window"), *a, *b));
        }
        for (i, (a, b)) in [
            ([-1., 0.], [0., 0.]),
            ([-1., 0.2], [0., 0.2]),
            ([1., 0.], [2., 0.]),
            ([1., 0.2], [2., 0.2]),
        ]
        .iter()
        .enumerate()
        {
            rows.push(line_row(40 + i, "WALL", Some("wall"), *a, *b));
        }
        let mut inventory = json!({"source_sha256":"generic","native_label_evidence":{"labels":labels},"semantic_records":rows});
        let actual = opening_candidates(&inventory, [-2., -2., 3., 3.], 0.001);
        assert_eq!(
            actual["source_schedule"]["rows"].as_array().unwrap().len(),
            1
        );
        assert_eq!(actual["accepted_candidates"].as_array().unwrap().len(), 1);
        let o = &actual["accepted_candidates"][0];
        assert_eq!(o["opening_sill_offset_mm"], 750);
        assert_eq!(o["opening_height_mm"], 1200);
        assert_eq!(
            o["rough_opening_footprint_xy_m"],
            json!([[0., 0.], [1., 0.2]])
        );
        assert_eq!(
            adjacent_wall_face_candidates(&inventory, [-2., -2., 3., 3.], &actual, 0.001).len(),
            2
        );
        inventory["semantic_records"].as_array_mut().unwrap().pop();
        assert!(
            opening_candidates(&inventory, [-2., -2., 3., 3.], 0.001)["accepted_candidates"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    #[ignore = "explicit retained native source inventory, never reparse the drawing"]
    fn actual_retained_split_opening_schedule() {
        let path = std::env::var("TOMOAI_OPENING_INVENTORY").unwrap();
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(
            crate::agent_loop::hash(&bytes),
            std::env::var("TOMOAI_OPENING_INVENTORY_SHA").unwrap()
        );
        let inventory: Value = serde_json::from_slice(&bytes).unwrap();
        let ids = std::env::var("TOMOAI_OPENING_SCOPE_IDS").unwrap();
        let mut accepted = 0;
        let mut source_rows = 0;
        let mut receipts = Vec::new();
        for id in ids.split(',') {
            let s = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["sheet_grid_candidate_id"] == id)
                .unwrap();
            let bounds = serde_json::from_value::<[f64; 4]>(s["grid_bounds_xy_m"].clone()).unwrap();
            let actual = opening_candidates(&inventory, bounds, 0.001);
            source_rows = actual["source_schedule"]["rows"].as_array().unwrap().len();
            accepted += actual["accepted_candidates"].as_array().unwrap().len();
            receipts.push(actual);
        }
        assert_eq!(
            source_rows,
            std::env::var("TOMOAI_OPENING_EXPECT_SCHEDULE")
                .unwrap()
                .parse::<usize>()
                .unwrap()
        );
        assert_eq!(
            accepted,
            std::env::var("TOMOAI_OPENING_EXPECT_COUNT")
                .unwrap()
                .parse::<usize>()
                .unwrap()
        );
        std::fs::write(
            std::env::var("TOMOAI_OPENING_OUT").unwrap(),
            serde_json::to_vec_pretty(&receipts).unwrap(),
        )
        .unwrap();
    }
    #[test]
    #[ignore = "explicit retained source requests and prior native structural stage"]
    fn actual_retained_openings_native_hosts_ifc() {
        use std::{
            fs,
            path::{Path, PathBuf},
        };
        let hash = |p: &Path| crate::reference_runner::digest_file(p, u64::MAX).unwrap();
        let out = PathBuf::from(std::env::var_os("TOMOAI_OPENING_NATIVE_OUT").unwrap());
        fs::create_dir(&out).unwrap();
        let prior = PathBuf::from(std::env::var_os("TOMOAI_OPENING_PRIOR_RECEIPT").unwrap());
        let prior_sha = hash(&prior);
        assert_eq!(
            prior_sha,
            std::env::var("TOMOAI_OPENING_PRIOR_SHA").unwrap()
        );
        let prior_json: Value = serde_json::from_slice(&fs::read(&prior).unwrap()).unwrap();
        let old_cp = PathBuf::from(prior_json["native_checkpoint_path"].as_str().unwrap());
        let old_sha = hash(&old_cp);
        let requests = std::env::var("TOMOAI_OPENING_DRAFT_REQUESTS").unwrap();
        let mut stages = Vec::new();
        let mut carrier = Value::Null;
        let mut carrier_pin = Value::Null;
        let mut fills = 0;
        for (i, r) in requests.split(';').enumerate() {
            let p = Path::new(r);
            let original = hash(p);
            let mut req: Value = serde_json::from_slice(&fs::read(p).unwrap()).unwrap();
            if i == 0 {
                carrier = req["native"].clone();
                carrier_pin = req["native_sha256"].clone();
            } else {
                assert_eq!(carrier, req["native"]);
                assert_eq!(carrier_pin, req["native_sha256"]);
            }
            let stage = out.join(format!("floor-{i}"));
            req["out"] = json!(stage);
            let actual =
                crate::dxf_component_draft::run_draft_request(&serde_json::to_vec(&req).unwrap())
                    .unwrap();
            assert_eq!(actual["native_geometry_written"], true);
            fills += actual["accepted_component_candidates"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| matches!(c["class"].as_str(), Some("door" | "window")))
                .count();
            let draft = stage.join("component-draft.json");
            let cp = stage.join("native/document/master.checkpoint.json");
            stages.push(json!({"component_draft_path":draft,"component_draft_sha256":hash(&draft),"checkpoint_path":cp,"checkpoint_sha256":hash(&cp)}));
            assert_eq!(hash(p), original);
        }
        println!("actual opening fillings {fills}");
        assert!(fills > 0);
        let accumulated = out.join("accumulated");
        let a=crate::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":carrier,"native_sha256":carrier_pin,"out":accumulated,"stages":stages,"prior":{"receipt_path":prior,"receipt_sha256":prior_sha}})).unwrap()).unwrap();
        assert_eq!(a["native_graph_verified"], true);
        let acc_receipt = accumulated.join("progressive-component-draft.json");
        let host_dir = out.join("hosts");
        let host=crate::dxf_source_wall_hosts::run_wall_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-source-wall-hosts-request/1","prior_receipt":acc_receipt,"prior_receipt_sha256":hash(&acc_receipt),"native":carrier,"native_sha256":carrier_pin,"out":host_dir})).unwrap()).unwrap();
        let links = host["accepted_opening_bindings"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        println!("actual native host bindings {links}");
        assert!(links > 0);
        assert_eq!(host["native_geometry_written"], true);
        let draft = host_dir.join("component-draft.json");
        let cp = host_dir.join("native/document/master.checkpoint.json");
        let final_dir = out.join("hosted");
        let final_result=crate::dxf_progressive_append::run_append_request(&serde_json::to_vec(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":carrier,"native_sha256":carrier_pin,"out":final_dir,"stages":[{"component_draft_path":draft,"component_draft_sha256":hash(&draft),"checkpoint_path":cp,"checkpoint_sha256":hash(&cp)}],"prior":{"receipt_path":acc_receipt,"receipt_sha256":hash(&acc_receipt)}})).unwrap()).unwrap();
        let final_receipt = final_dir.join("progressive-component-draft.json");
        let final_cp = Path::new(final_result["native_checkpoint_path"].as_str().unwrap());
        let ifc_native = std::env::var("TOMOAI_OPENING_IFC_NATIVE")
            .unwrap_or_else(|_| carrier.as_str().unwrap().into());
        let ifc_pin = std::env::var("TOMOAI_OPENING_IFC_NATIVE_PIN")
            .unwrap_or_else(|_| carrier_pin.as_str().unwrap().into());
        crate::cad2bim_ifc_progressive_mapping::export_cad2bim_ifc_progressive(
            &final_receipt,
            final_cp,
            Path::new(&ifc_native),
            &ifc_pin,
            &out.join("ifc"),
        )
        .unwrap();
        assert_eq!(hash(&prior), prior_sha);
        assert_eq!(hash(&old_cp), old_sha);
    }
    #[test]
    fn standalone_code_requires_unique_drawn_schedule_width_jamb_pair() {
        let seg = |x: f64, y: f64| Segment {
            a: [x, y],
            b: [x, y + 0.2],
            reference: json!({"physical_source":x,"y":y}),
        };
        let walls = vec![seg(0., 0.), seg(1., 0.)];
        let (r, refs) = direct_mark_jambs([0.5, 0.5], &walls, 1., 0.001).unwrap();
        assert_eq!(r, [[0., 0.], [1., 0.2]]);
        assert_eq!(refs.len(), 2);
        assert!(direct_mark_jambs([0.5, 0.5], &walls, 1.2, 0.001).is_none());
        let mut competing = walls;
        competing.extend([seg(0., 0.7), seg(1., 0.7)]);
        assert!(direct_mark_jambs([0.5, 0.5], &competing, 1., 0.001).is_none());
    }
    #[test]
    fn actual_jamb_short_side_uses_finite_face_overlap_only() {
        let row = |id: usize, a: [f64; 2], b: [f64; 2]| {
            json!({
                "semantic_candidates":["wall"],"native_disposition":"accepted",
                "source_record_reference":{"record":id},
                "actual_native_segments":[{"segment":0,"native_curve_receipt_sha256":"generic",
                    "curve":{"kind":"line","start":{"x":a[0],"y":a[1]},"end":{"x":b[0],"y":b[1]}}}]
            })
        };
        let inv = json!({"source_sha256":"generic","semantic_records":[
            row(1,[0.,0.],[0.,0.25]),row(2,[1.,0.],[1.,0.25]),
            row(3,[-0.1,0.],[0.,0.]),row(4,[-0.2,0.25],[0.,0.25]),
            row(5,[1.,0.],[1.3,0.]),row(6,[1.,0.25],[1.4,0.25])
        ]});
        let jamb = |id| json!({"record":id,"segment":0,"native_curve_receipt_sha256":"generic"});
        let opening = json!({"accepted_candidates":[{"component_candidate_id":"door","actual_opening_footprint_basis":"actual_source_wall_jamb_pair",
             "rough_opening_footprint_xy_m":[[0.,0.],[1.,0.25]],"actual_wall_jamb_references":[jamb(1),jamb(2)]}]});
        let actual = adjacent_wall_face_candidates(&inv, [-1., -1., 2., 2.], &opening, 0.0005);
        assert_eq!(actual.len(), 2);
        assert_eq!(
            actual[0]["nominal_overlap_bounds_xy_m"],
            json!([[-0.1, 0.], [0., 0.25]])
        );
        assert_eq!(
            actual[1]["nominal_overlap_bounds_xy_m"],
            json!([[1., 0.], [1.3, 0.25]])
        );
        assert_eq!(
            actual[0]["source_segment_references"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(actual[0]["boundary_ends_verified"], false);
        // Two real neighboring apertures can share one finite pier. Keep one
        // material candidate and both aperture/jamb source relationships.
        let mut shared = inv.clone();
        shared["semantic_records"][5] = row(6, [1., 0.25], [1.3, 0.25]);
        shared["semantic_records"].as_array_mut().unwrap().extend([
            row(7, [1.3, 0.], [1.3, 0.25]),
            row(8, [2.3, 0.], [2.3, 0.25]),
        ]);
        let mut neighboring = opening.clone();
        neighboring["accepted_candidates"].as_array_mut().unwrap().push(json!({"component_candidate_id":"next-door","actual_opening_footprint_basis":"actual_source_wall_jamb_pair","rough_opening_footprint_xy_m":[[1.3,0.],[2.3,0.25]],"actual_wall_jamb_references":[jamb(7),jamb(8)]}));
        let shared_piers =
            adjacent_wall_face_candidates(&shared, [-1., -1., 3., 2.], &neighboring, 0.0005);
        assert_eq!(shared_piers.len(), 2);
        let pier = shared_piers
            .iter()
            .find(|r| r["nominal_overlap_bounds_xy_m"] == json!([[1., 0.], [1.3, 0.25]]))
            .unwrap();
        assert_eq!(
            pier["actual_adjacent_opening_candidate_ids"],
            json!(["door", "next-door"])
        );
        assert_eq!(
            pier["source_segment_references"].as_array().unwrap().len(),
            4
        );
        // Competing finite lengths on the same real face are not arbitrarily
        // extended or selected; preserve the independent opposite patch.
        let mut ambiguous = inv.clone();
        ambiguous["semantic_records"]
            .as_array_mut()
            .unwrap()
            .push(row(9, [-0.05, 0.], [0., 0.]));
        let remaining =
            adjacent_wall_face_candidates(&ambiguous, [-1., -1., 2., 2.], &opening, 0.0005);
        assert_eq!(remaining.len(), 1);
        assert_eq!(
            remaining[0]["nominal_overlap_bounds_xy_m"],
            json!([[1., 0.], [1.3, 0.25]])
        );
        let mut unbound = opening.clone();
        unbound["accepted_candidates"][0]["actual_wall_jamb_references"] = json!([jamb(2)]);
        assert_eq!(
            adjacent_wall_face_candidates(&inv, [-1., -1., 2., 2.], &unbound, 0.0005).len(),
            1
        );
    }
}

#[cfg(test)]
mod retained_attribute_marker_tests {
    use super::*;
    #[test]
    #[ignore = "retained actual source semantic inventory and mapped plan scopes; no raw reparse"]
    fn actual_retained_attribute_marker_direct_jambs() {
        let root =
            std::path::PathBuf::from(std::env::var("TOMOAI_ACTUAL_ATTRIBUTE_MARK_CASE").unwrap());
        let source: Value =
            serde_json::from_slice(&std::fs::read(root.join("sources/result.json")).unwrap())
                .unwrap();
        let arch = source["inventory_pins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["source_id"] == "architectural")
            .unwrap();
        let inventory = std::path::PathBuf::from(arch["inventory"].as_str().unwrap());
        assert_eq!(
            crate::reference_runner::digest_file(&inventory, u64::MAX).unwrap(),
            arch["inventory_sha256"].as_str().unwrap()
        );
        let inv: Value = serde_json::from_slice(&std::fs::read(inventory).unwrap()).unwrap();
        let reg_path = root
            .join("sources")
            .join(source["registration_leaf"].as_str().unwrap());
        assert_eq!(
            crate::reference_runner::digest_file(&reg_path, u64::MAX).unwrap(),
            source["registration_sha256"].as_str().unwrap()
        );
        let reg: Value = serde_json::from_slice(&std::fs::read(reg_path).unwrap()).unwrap();
        let plan: Value = serde_json::from_slice(
            &std::fs::read(root.join("envelope-plan/envelope-plan.json")).unwrap(),
        )
        .unwrap();
        let mut count = 0;
        for r in plan["actual_source_level_selections"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["state"] == "source_envelope_selection_ready")
        {
            let scope = reg["source_sheet_comparisons"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| {
                    s["sheet_grid_candidate_id"] == r["actual_scope"]["sheet_grid_candidate_id"]
                })
                .unwrap();
            let bounds =
                serde_json::from_value::<[f64; 4]>(scope["grid_bounds_xy_m"].clone()).unwrap();
            let got = opening_candidates(&inv, bounds, 0.0005);
            for x in got["accepted_candidates"]
                .as_array()
                .unwrap()
                .iter()
                .chain(got["unresolved_candidates"].as_array().unwrap())
                .filter(|x| {
                    x["actual_attribute_marker_without_admitted_symbol_geometry"] == true
                        && x["reason"] != "actual_attribute_mark_competes_for_same_source_opening"
                })
            {
                assert_eq!(
                    x["actual_wall_jamb_references"].as_array().unwrap().len(),
                    2
                );
                assert_eq!(x["actual_instance_label"]["native_row"]["kind"], "ATTRIB");
                assert!(
                    x["actual_filling_footprint_evidence"]["actual_source_marker_fallback"]
                        .is_object()
                );
                count += 1;
            }
        }
        eprintln!("actual attributed source markers with unique independent jambs: {count}");
        assert!(count > 0);
    }
}
