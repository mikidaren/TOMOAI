//! Read-only spatial navigation candidates using retained native source segments.
//! No sheet identification, extrapolated axes, registration, or modeling.
use crate::{
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::PathBuf,
};

type Point = [f64; 2];
type Cell = [i64; 2];
type Bounds = [f64; 4];
#[derive(Clone)]
struct Segment {
    start: Point,
    end: Point,
    reference: Value,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn xy(v: &Value) -> Option<Point> {
    let p = [v["x"].as_f64()?, v["y"].as_f64()?];
    p.iter().all(|n| n.is_finite()).then_some(p)
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn segment_distance(p: Point, s: &Segment) -> f64 {
    let d = [s.end[0] - s.start[0], s.end[1] - s.start[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = (((p[0] - s.start[0]) * d[0] + (p[1] - s.start[1]) * d[1]) / len2).clamp(0., 1.);
    distance(p, [s.start[0] + t * d[0], s.start[1] + t * d[1]])
}
fn grid_layer(s: &str) -> bool {
    s.to_uppercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|t| matches!(t, "GRID" | "AXIS" | "AXES" | "AXISLINE"))
        || s.contains("轴线")
        || s.contains("轴网")
}
fn title_hint(text: &str, layer: &str) -> bool {
    let upper = text.to_uppercase();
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
    .any(|w| text.contains(w))
        || ["FLOOR PLAN", "PLAN", "SECTION", "ELEVATION", "FOUNDATION"]
            .iter()
            .any(|w| upper.contains(w));
    role && (l.contains("SHEET")
        || l.contains("SHET")
        || l.contains("TITLE")
        || l.contains("TEXT")
        || l.contains("ANNO")
        || layer.contains("文字")
        || layer.contains("标题")
        || text.chars().count() < 40)
}
fn bounds(ids: &[usize], rows: &[Segment]) -> Bounds {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for i in ids {
        for p in [rows[*i].start, rows[*i].end] {
            for a in 0..2 {
                b[a] = b[a].min(p[a]);
                b[a + 2] = b[a + 2].max(p[a]);
            }
        }
    }
    b
}
struct Cluster {
    members: Vec<usize>,
    cells: usize,
}
fn clusters(rows: &[Segment], scale: f64) -> Result<Vec<Cluster>> {
    let mut occupied = BTreeMap::<Cell, Vec<usize>>::new();
    for (i, s) in rows.iter().enumerate() {
        let mid = [
            s.start[0] * 0.5 + s.end[0] * 0.5,
            s.start[1] * 0.5 + s.end[1] * 0.5,
        ];
        let q = mid.map(|n| (n / scale).floor());
        if q.iter()
            .any(|n| !n.is_finite() || n.abs() > i64::MAX as f64 / 2.)
        {
            return Err(bad("source coordinate exceeds spatial cell representation"));
        }
        occupied.entry(q.map(|n| n as i64)).or_default().push(i);
    }
    let mut groups = Vec::new();
    while let Some((key, ids)) = occupied.pop_first() {
        let mut members = ids;
        let mut cells = 1;
        let mut queue = VecDeque::from([key]);
        while let Some(c) = queue.pop_front() {
            for x in -1..=1 {
                for y in -1..=1 {
                    if x == 0 && y == 0 {
                        continue;
                    }
                    let next = [c[0] + x, c[1] + y];
                    if let Some(ids) = occupied.remove(&next) {
                        members.extend(ids);
                        cells += 1;
                        queue.push_back(next);
                    }
                }
            }
        }
        members.sort_unstable();
        groups.push(Cluster { members, cells });
    }
    Ok(groups)
}
/// Spatial chart hypotheses from all retained semantic/axis strokes, using
/// actual owner or native station spacings rather than a fixed line count.
/// Multiple titles in a connected region remain explicit competing locators.
/// No additional native scan, geometry extension, or product receipt.
pub(crate) fn adaptive_title_regions(
    records: &[Value],
    labels: &Value,
    scales: &[f64],
) -> Vec<Value> {
    let mut rows = Vec::new();
    for row in records {
        let r = &row["source_record_reference"];
        let semantic = row["semantic_candidates"]
            .as_array()
            .is_some_and(|v| !v.is_empty());
        if !semantic
            && !grid_layer(r["layer"].as_str().unwrap_or(""))
            && row["native_axis_chain_labels"].is_null()
            && row["native_unlabeled_terminal_witnesses"].is_null()
        {
            continue;
        }
        for curve in row["actual_native_segments"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if curve["curve"]["kind"] != "line" {
                continue;
            }
            let Some((a, b)) = xy(&curve["curve"]["start"]).zip(xy(&curve["curve"]["end"])) else {
                continue;
            };
            if distance(a, b) > 0. {
                rows.push(Segment {
                    start: a,
                    end: b,
                    reference: Value::Null,
                });
            }
        }
    }
    let titles=labels["labels"].as_array().into_iter().flatten().filter_map(|l|{
        let r=&l["native_row"];let text=r["display_text"].as_str()?;
        if !title_hint(text,r["effective_layer"].as_str().unwrap_or("")){return None;}
        let p=&r["nominal_world_anchor_metres"];let anchor=[p[0].as_f64()?,p[1].as_f64()?];
        Some((anchor,json!({"raw_text":text,"anchor_xy_m":anchor,"source":r["source"],"occurrence_path":r["occurrence_path"],"native_label_receipt_sha256":l["native_label_receipt_sha256"],"layer":r["effective_layer"]})))
    }).collect::<Vec<_>>();
    if rows.is_empty() || titles.is_empty() {
        return vec![];
    }
    let bbox_gap = |p: Point, b: Bounds| {
        ((b[0] - p[0]).max(0.).max(p[0] - b[2])).hypot((b[1] - p[1]).max(0.).max(p[1] - b[3]))
    };
    let mut result = Vec::new();
    let mut scales = scales
        .iter()
        .copied()
        .filter(|x| x.is_finite() && *x > 0.)
        .collect::<Vec<_>>();
    scales.sort_by(f64::total_cmp);
    scales.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    for scale in scales {
        let Ok(groups) = clusters(&rows, scale) else {
            continue;
        };
        let b = groups
            .iter()
            .map(|g| bounds(&g.members, &rows))
            .collect::<Vec<_>>();
        let mut associated = BTreeMap::<usize, Vec<Value>>::new();
        for (anchor, title) in &titles {
            let best = b
                .iter()
                .map(|bounds| bbox_gap(*anchor, *bounds))
                .fold(f64::INFINITY, f64::min);
            for (i, bb) in b.iter().enumerate() {
                let gap = bbox_gap(*anchor, *bb);
                if (gap - best).abs() > 1e-7 {
                    continue;
                }
                let mut title = title.clone();
                title["distance_to_grid_bounds_m"] = json!(gap);
                associated.entry(i).or_default().push(title);
            }
        }
        for (i, titles) in associated {
            result.push(json!({"bounds_xy_m":b[i],"actual_segment_count":groups[i].members.len(),"cell_scale_m":scale,"title_candidates":titles,"title_identity_verified":false,"sheet_extent_verified":false}));
        }
    }
    result
}
pub fn build_candidates(inventory: &Value) -> Result<Value> {
    if inventory["schema"] != "tomoai.dxf-semantic-inventory/1"
        || inventory["geometry_written"] != false
    {
        return Err(bad("actual read-only DXF semantic inventory required"));
    }
    let source = inventory["source_sha256"]
        .as_str()
        .ok_or_else(|| bad("source inventory pin"))?;
    let records = inventory["semantic_records"]
        .as_array()
        .ok_or_else(|| bad("retained semantic records required"))?;
    let mut rows = Vec::<Segment>::new();
    for r in records {
        let reference = &r["source_record_reference"];
        let semantic = r["semantic_candidates"]
            .as_array()
            .is_some_and(|c| !c.is_empty());
        let grid = grid_layer(reference["layer"].as_str().unwrap_or(""));
        if (!semantic && !grid) || reference["source_sha256"] != source {
            continue;
        }
        for s in r["actual_native_segments"].as_array().into_iter().flatten() {
            if s["curve"]["kind"] != "line" {
                continue;
            }
            let Some((a, b)) = xy(&s["curve"]["start"]).zip(xy(&s["curve"]["end"])) else {
                continue;
            };
            let len = distance(a, b);
            if !len.is_finite() || len <= 0. {
                continue;
            }
            rows.push(Segment{start:a,end:b,reference:json!({"source_record_reference":reference,
                "segment":s["segment"],"native_curve_receipt_sha256":s["native_curve_receipt_sha256"],
                "basis":if semantic{"retained_semantic_candidate_line"}else{"axis_layer_navigation_line"},
                "semantic_candidates":r["semantic_candidates"]})});
        }
    }
    if rows.is_empty() {
        return Ok(
            json!({"schema":"tomoai.dxf-spatial-roi-candidates/1","source_sha256":source,
            "state":"no_eligible_retained_lines","eligible_segment_count":0,"levels":[],"title_rois":[],
            "sheet_identity_verified":false,"physical_registration_verified":false,"measurement_verified":false}),
        );
    }
    let mut lengths = rows
        .iter()
        .map(|s| distance(s.start, s.end))
        .collect::<Vec<_>>();
    lengths.sort_by(f64::total_cmp);
    let median = lengths[lengths.len() / 2];
    let scales = [median, median * 2., median * 4.];
    let groups = scales
        .iter()
        .map(|s| clusters(&rows, *s))
        .collect::<Result<Vec<_>>>()?;
    let mut assignment = vec![vec![0usize; rows.len()]; groups.len()];
    for (level, gs) in groups.iter().enumerate() {
        for (i, g) in gs.iter().enumerate() {
            for m in &g.members {
                assignment[level][*m] = i;
            }
        }
    }
    let id = |level: usize, i: usize| format!("s{}-{}", level + 1, i + 1);
    let mut levels = Vec::new();
    for (level, gs) in groups.iter().enumerate() {
        let candidates=gs.iter().enumerate().map(|(i,g)|{
            let mut parents=BTreeMap::<usize,usize>::new();
            if level+1<groups.len(){for m in &g.members{*parents.entry(assignment[level+1][*m]).or_default()+=1;}}
            let parent_refs=parents.into_iter().map(|(p,n)|json!({"candidate_id":id(level+1,p),"shared_segment_count":n})).collect::<Vec<_>>();
            json!({"candidate_id":id(level,i),"bounds_xy_m":bounds(&g.members,&rows),
                "member_segment_indices":g.members,"member_segment_count":g.members.len(),"occupied_midpoint_cells":g.cells,
                "coarser_candidates":parent_refs,"sheet_identity_verified":false,"registration_verified":false})
        }).collect::<Vec<_>>();
        levels.push(
            json!({"cell_size_nominal_m":scales[level],"candidate_count":candidates.len(),
            "assigned_eligible_segment_count":gs.iter().map(|g|g.members.len()).sum::<usize>(),
            "candidates":candidates}),
        );
    }
    let mut title_rois = Vec::new();
    let mut seen = BTreeSet::new();
    for l in inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let row = &l["native_row"];
        let text = row["display_text"].as_str().unwrap_or("").trim();
        let layer = row["effective_layer"].as_str().unwrap_or("");
        if !title_hint(text, layer) {
            continue;
        }
        let p = &row["nominal_world_anchor_metres"];
        let Some(anchor) = p[0]
            .as_f64()
            .zip(p[1].as_f64())
            .map(|(a, b)| [a, b])
            .filter(|p| p.iter().all(|x| x.is_finite()))
        else {
            continue;
        };
        let key = json!([row["source"], row["occurrence_path"], anchor, text]).to_string();
        if !seen.insert(key) {
            continue;
        }
        let mut nearby = rows
            .iter()
            .enumerate()
            .map(|(i, s)| (segment_distance(anchor, s), i))
            .collect::<Vec<_>>();
        nearby.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let neighborhoods=[16usize,64].iter().map(|n|{
            let nearest=nearby.iter().take(*n).map(|(_,i)|*i).collect::<Vec<_>>();
            let mut b=bounds(&nearest,&rows);
            for a in 0..2{b[a]=b[a].min(anchor[a]);b[a+2]=b[a+2].max(anchor[a]);}
            let candidate_ids=nearest.iter().map(|i|id(0,assignment[0][*i])).collect::<BTreeSet<_>>();
            json!({"member_segment_indices":nearest,"bounds_xy_m":b,
                "nearest_line_distance_m":nearby[0].0,"furthest_selected_line_distance_m":nearby[nearest.len()-1].0,
                "overlapping_fine_candidates":candidate_ids,"association_verified":false})
        }).collect::<Vec<_>>();
        title_rois.push(json!({"raw_title":text,"raw_anchor_xy_m":anchor,
            "source_label_reference":{"source":row["source"],"occurrence_path":row["occurrence_path"],
                "native_label_receipt_sha256":l["native_label_receipt_sha256"],"layer":layer},
            "neighborhood_candidates":neighborhoods,"title_identity_verified":false}));
    }
    Ok(
        json!({"schema":"tomoai.dxf-spatial-roi-candidates/1","source_sha256":source,
        "state":"advisory_navigation_candidates","source_all_native_pages_read":inventory["all_native_pages_read"],
        "eligible_segment_count":rows.len(),"source_record_count":records.len(),
        "segment_inventory":rows.iter().map(|s|json!({"start_xy_m":s.start,"end_xy_m":s.end,"reference":s.reference})).collect::<Vec<_>>(),
        "levels":levels,"title_rois":title_rois,"median_eligible_line_length_m":median,
        "method":"sparse occupied midpoint neighborhoods at median line length times 1,2,4; retained segment bounds; nearest actual line title ROI",
        "scope":"spatial proximity navigation only: not exact connectivity, sheet extent, clipping, title identity or layer identity",
        "sheet_identity_verified":false,"physical_registration_verified":false,"measurement_verified":false,
        "axes_extended":false,"geometry_written":false,"provider_calls":0}),
    )
}
/// Inspect existing evidence before constructing optional navigation candidates.
fn grid_association(inventory: &Value) -> (Value, BTreeSet<String>) {
    let scopes = inventory["sheet_grid_scopes"]["sheet_grid_candidates"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut associated = BTreeSet::new();
    for scope in scopes {
        for t in scope["title_candidates"].as_array().into_iter().flatten() {
            associated.insert(
                json!([
                    t["source"],
                    t["occurrence_path"],
                    t["anchor_xy_m"],
                    t["raw_text"].as_str().unwrap_or("").trim()
                ])
                .to_string(),
            );
        }
    }
    let mut located = BTreeSet::new();
    for l in inventory["native_label_evidence"]["labels"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let row = &l["native_row"];
        let text = row["display_text"].as_str().unwrap_or("").trim();
        let layer = row["effective_layer"].as_str().unwrap_or("");
        let p = &row["nominal_world_anchor_metres"];
        if !title_hint(text, layer) {
            continue;
        }
        let Some(anchor) = p[0]
            .as_f64()
            .zip(p[1].as_f64())
            .map(|(x, y)| [x, y])
            .filter(|p| p.iter().all(|x| x.is_finite()))
        else {
            continue;
        };
        located.insert(json!([row["source"], row["occurrence_path"], anchor, text]).to_string());
    }
    let unmatched = located.difference(&associated).count();
    let mut reasons = Vec::new();
    if scopes.is_empty() {
        reasons.push("no_existing_grid_scopes");
    }
    if unmatched > 0 {
        reasons.push("unassociated_located_title_candidates");
    }
    (
        json!({"needed":!reasons.is_empty(),"reasons":reasons,"existing_grid_scope_count":scopes.len(),
        "located_title_candidate_count":located.len(),"existing_title_association_count":located.len()-unmatched,
        "unassociated_title_candidate_count":unmatched,"existing_grid_preserved":true}),
        associated,
    )
}

/// The case pipeline already owns the actual inventory Value. Avoid re-reading
/// a large JSON or issuing any new native query simply to create advice.
pub fn publish_fallback(
    inventory: &Value,
    inventory_sha256: &str,
    out: &std::path::Path,
) -> Result<Value> {
    let (decision, associated) = grid_association(inventory);
    if decision["needed"] != true {
        return Ok(
            json!({"schema":"tomoai.dxf-spatial-roi-result/1","state":"not_needed",
            "inventory_sha256":inventory_sha256,"source_sha256":inventory["source_sha256"],"decision":decision,
            "geometry_written":false,"provider_calls":0,"physical_registration_verified":false}),
        );
    }
    let mut candidates = build_candidates(inventory)?;
    candidates["fallback_decision"] = decision.clone();
    if let Some(titles) = candidates["title_rois"].as_array_mut() {
        for t in titles.iter_mut() {
            let r = &t["source_label_reference"];
            let key = json!([
                r["source"],
                r["occurrence_path"],
                t["raw_anchor_xy_m"],
                t["raw_title"]
            ])
            .to_string();
            t["existing_grid_association_candidate"] = json!(associated.contains(&key));
        }
    }
    let mut result = publish_candidates(candidates, inventory_sha256, out)?;
    result["decision"] = decision;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    inventory: PathBuf,
    inventory_sha256: String,
    out: PathBuf,
    #[serde(default)]
    fallback_only: bool,
}
pub fn run_request(raw: &[u8]) -> Result<Value> {
    let req: Request = serde_json::from_value(
        crate::request::strict_json(raw).map_err(|_| bad("ROI request JSON"))?,
    )
    .map_err(|_| bad("ROI request fields"))?;
    if !req.inventory.is_absolute()
        || !req.out.is_absolute()
        || req.out.exists()
        || digest_file(&req.inventory, u64::MAX)? != req.inventory_sha256
    {
        return Err(bad("pinned actual inventory and fresh ROI output required"));
    }
    let inv: Value = serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(&req.inventory).map_err(|_| bad("source inventory unreadable"))?,
    ))
    .map_err(|_| bad("source inventory JSON"))?;
    if req.fallback_only {
        return publish_fallback(&inv, &req.inventory_sha256, &req.out);
    }
    let candidates = build_candidates(&inv)?;
    publish_candidates(candidates, &req.inventory_sha256, &req.out)
}
fn publish_candidates(
    candidates: Value,
    inventory_sha256: &str,
    out: &std::path::Path,
) -> Result<Value> {
    fs::create_dir(out).map_err(|_| bad("fresh spatial ROI output unavailable"))?;
    let leaf = out.join("spatial-roi-candidates.json");
    let mut writer =
        std::io::BufWriter::new(fs::File::create(&leaf).map_err(|_| bad("ROI receipt create"))?);
    serde_json::to_writer(&mut writer, &candidates).map_err(|_| bad("ROI receipt publication"))?;
    std::io::Write::flush(&mut writer).map_err(|_| bad("ROI receipt publication"))?;
    // The compact parent view is an index; the immutable local receipt retains
    // all child membership and actual source reference details.
    let levels = candidates["levels"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let coarse=levels.last().and_then(|l|l["candidates"].as_array()).map(|rows|rows.iter().map(|c|
        json!({"candidate_id":c["candidate_id"],"bounds_xy_m":c["bounds_xy_m"],"member_segment_count":c["member_segment_count"]})).collect::<Vec<_>>()).unwrap_or_default();
    Ok(
        json!({"schema":"tomoai.dxf-spatial-roi-result/1","inventory_sha256":inventory_sha256,
        "source_sha256":candidates["source_sha256"],"state":candidates["state"],"eligible_segment_count":candidates["eligible_segment_count"],
        "levels":candidates["levels"].as_array().into_iter().flatten().map(|l|json!({"cell_size_nominal_m":l["cell_size_nominal_m"],"candidate_count":l["candidate_count"],"assigned_eligible_segment_count":l["assigned_eligible_segment_count"]})).collect::<Vec<_>>(),
        "title_roi_count":candidates["title_rois"].as_array().map(Vec::len),"receipt_leaf":"spatial-roi-candidates.json",
        "receipt_sha256":digest_file(&leaf,u64::MAX)?,"coarse_candidates":coarse,
        "geometry_written":false,"provider_calls":0,"physical_registration_verified":false}),
    )
}
