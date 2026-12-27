//! Local inventory of actual native drawing projections, before any modeling.
//! Semantic role, physical registration and scale are separate candidate evidence.
use crate::{
    local_cad_region::{navigation_index, CadRegionSession},
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::OpenOptions,
    io::Write,
    path::Path,
};

const RECEIPT_LIMIT: u64 = 8 * 1024 * 1024;

fn fail(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}

fn save(path: &Path, value: &Value) -> Result<String> {
    let bytes = serde_json::to_vec(value).map_err(|_| fail("reference-set receipt encoding"))?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(&bytes))
        .map_err(|_| fail("reference-set receipt publication"))?;
    digest_file(path, RECEIPT_LIMIT)
}

fn bounds(v: &Value) -> Option<[f64; 4]> {
    let b: [f64; 4] = serde_json::from_value(v.clone()).ok()?;
    (b.iter().all(|x| x.is_finite()) && b[0] < b[2] && b[1] < b[3]).then_some(b)
}

fn inside(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3]
}

fn area(a: [f64; 4]) -> f64 {
    (a[2] - a[0]) * (a[3] - a[1])
}

fn navigation(receipt: &Value, parent: [f64; 4]) -> Vec<Value> {
    let nav = navigation_index(receipt).unwrap_or_default();
    nav["regions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| bounds(&r["region_xy"]).is_some_and(|b| inside(b, parent)))
        .cloned()
        .collect()
}

fn title_point(title: &Value) -> Option<[f64; 2]> {
    let p = [
        title["anchor_xyz"].get(0)?.as_f64()?,
        title["anchor_xyz"].get(1)?.as_f64()?,
    ];
    p.iter().all(|v| v.is_finite()).then_some(p)
}

fn contains_title(b: [f64; 4], title: &Value) -> bool {
    title_point(title).is_some_and(|p| b[0] <= p[0] && p[0] <= b[2] && b[1] <= p[1] && p[1] <= b[3])
}

fn close_distance(b: [f64; 4], title: &Value) -> Option<f64> {
    let p = title_point(title)?;
    let dx = (b[0] - p[0]).max(p[0] - b[2]).max(0.0);
    let dy = (b[1] - p[1]).max(p[1] - b[3]).max(0.0);
    let d = dx.hypot(dy) / (b[2] - b[0]).hypot(b[3] - b[1]);
    d.is_finite().then_some(d)
}

/// Keep all direct native frame alternatives. Prefer the largest containing
/// frame that contains only this title occurrence, not all element rectangles.
fn chosen_frames(frames: &Value, titles: &[Value]) -> Vec<Value> {
    let rows = frames["rows"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut selected = Vec::new();
    for title in titles {
        let choice = rows
            .iter()
            .filter(|r| {
                bounds(&r["region_xy"]).is_some_and(|b| {
                    contains_title(b, title)
                        && titles.iter().filter(|t| contains_title(b, t)).count() == 1
                })
            })
            .max_by(|a, b| {
                area(bounds(&a["region_xy"]).unwrap())
                    .total_cmp(&area(bounds(&b["region_xy"]).unwrap()))
            });
        if let Some(row) = choice {
            if !selected
                .iter()
                .any(|v: &Value| v["region_xy"] == row["region_xy"])
            {
                let mut row = row.clone();
                row["candidate_origin"] = json!("native_direct_rectangular_frame");
                selected.push(row);
            }
        }
    }
    selected
}

/// Link actual title occurrences to candidate regions, retaining ambiguity
/// and alternate placements. The assembly is a reference organization, not
/// a physical transform. No layout or metric model is created.
fn assemble(sheets: &mut [Value], titles: &[Value]) -> Value {
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut bindings = Vec::new();
    let mut unmatched = Vec::new();
    let mut assigned = BTreeSet::new();
    for item in sheets.iter_mut() {
        let b = bounds(&item["region_xy"]).expect("verified native crop");
        let inside = titles
            .iter()
            .filter(|t| contains_title(b, t))
            .collect::<Vec<_>>();
        item["title_occurrences"] = json!(inside);
        item["role_candidates"] = json!(inside
            .iter()
            .flat_map(|t| t["role_candidates"].as_array().into_iter().flatten())
            .collect::<Vec<_>>());
        item["level_candidates"] = json!(inside
            .iter()
            .flat_map(|t| t["level_candidates"].as_array().into_iter().flatten())
            .collect::<Vec<_>>());
        item["title_association_state"] = json!(match inside.len() {
            0 => "unclassified_region",
            1 => "single_title_candidate",
            _ => "ambiguous_multiple_titles",
        });
    }
    for title in titles {
        let mut candidates: Vec<_> = sheets
            .iter()
            .filter_map(|s| {
                let b = bounds(&s["region_xy"])?;
                let distance = close_distance(b, title)?;
                if distance > 0.5 {
                    return None;
                }
                Some((s, distance, area(b)))
            })
            .collect();
        // A unique-title direct frame is a useful candidate, but still never
        // semantic proof. Otherwise prefer the tight actual containing crop.
        candidates.sort_by(|a, b| {
            let rank = |c: &(&Value, f64, f64)| {
                if c.1 == 0.0
                    && c.0["title_association_state"] == "single_title_candidate"
                    && c.0["navigation_origin"]["candidate_origin"]
                        == "native_direct_rectangular_frame"
                {
                    0
                } else if c.1 == 0.0 && c.0["title_association_state"] == "single_title_candidate" {
                    1
                } else if c.1 == 0.0 {
                    2
                } else {
                    3
                }
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
        });
        let Some((primary, distance, _)) = candidates.first() else {
            unmatched.push(title.clone());
            continue;
        };
        let primary_id = primary["sheet_id"]
            .as_str()
            .expect("stable sheet id")
            .to_owned();
        let state =
            if *distance == 0.0 && primary["title_association_state"] == "single_title_candidate" {
                "single_title_region_candidate"
            } else if *distance == 0.0 {
                "ambiguous_multiple_titles"
            } else {
                "nearby_title_candidate"
            };
        if state == "single_title_region_candidate" {
            let labels: BTreeSet<_> = title["level_candidates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| {
                    l["raw_level_label"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_lowercase)
                })
                .collect();
            if labels.len() == 1 {
                let label = labels.into_iter().next().unwrap();
                groups.entry(label).or_default().insert(primary_id.clone());
                assigned.insert(primary_id.clone());
            }
        }
        bindings.push(json!({"title_occurrence_id":title["title_occurrence_id"],"primary_candidate_sheet_id":primary_id,
            "association_state":state,"alternate_sheet_ids":candidates.iter().skip(1).map(|(s,_,_)|s["sheet_id"].clone()).collect::<Vec<_>>(),
            "association_verified":false}));
    }
    let group_rows=groups.into_iter().map(|(label,ids)|{
        let hash=crate::agent_loop::hash(label.as_bytes());
        let title_ids:Vec<_>=bindings.iter().filter(|b|b["primary_candidate_sheet_id"].as_str().is_some_and(|id|ids.contains(id))).map(|b|b["title_occurrence_id"].clone()).collect();
        json!({"group_id":format!("level-candidate-{}",&hash[..16]),"raw_level_label":label,"member_sheet_ids":ids,"level_evidence_refs":title_ids,
            "association_state":"candidate","registration_state":"unknown","registration_transform":null})
    }).collect::<Vec<_>>();
    json!({"groups":group_rows,"title_bindings":bindings,"unmatched_title_occurrences":unmatched,
        "unassigned_sheet_ids":sheets.iter().filter_map(|s|s["sheet_id"].as_str()).filter(|id|!assigned.contains(*id)).collect::<Vec<_>>(),
        "registration_state":"unknown","registration_transform":null,"physical_alignment_verified":false})
}

fn projection(key: &str, pin: &str, receipt: &Value, parent: Option<&str>, nav: &Value) -> Value {
    json!({"sheet_id":key,"parent_sheet_id":parent,"region_xy":receipt["region_xy"],
        "image_path":format!("{key}.png"),"sha256":pin,"native_receipt_path":format!("{key}.json"),
        "pixel_mapping":receipt["pixel_mapping"],"width":receipt["width"],"height":receipt["height"],
        "navigation_origin":nav,"segmentation_state":"native_crop_candidate",
        "semantic_role_verified":false,"measurement_verified":false,"registration_state":"unknown","registration_transform":null})
}

fn observation_pages(
    session: &mut CadRegionSession,
    out: &Path,
    evidence: &mut Vec<Value>,
    next_id: &mut u64,
    region: [f64; 4],
    kind: &str,
) -> Result<(Vec<(u64, Value)>, Value)> {
    let mut offset = 0u64;
    let mut pages = Vec::new();
    loop {
        let id = *next_id;
        *next_id += 1;
        let page = match session.query_for_receipt(
            Some(id),
            &json!({"kind":kind,"region_xy":region,"limit":128,"offset":offset}),
        ) {
            Ok(p) => p,
            Err(error) => {
                return Ok((
                    pages,
                    json!({"state":"unavailable","next_offset":offset,"error":error}),
                ))
            }
        };
        let filename = format!("observation-{id:03}.json");
        let digest = save(&out.join(&filename), &page)?;
        evidence.push(json!({"receipt_id":id,"kind":kind,"path":filename,"sha256":digest,"offset":offset,"returned":page["returned"],"next_offset":page["next_offset"]}));
        let next = page["next_offset"].as_u64();
        pages.push((id, page));
        match next {
            None => {
                return Ok((
                    pages,
                    json!({"state":"complete_native_pages","next_offset":null}),
                ))
            }
            Some(n) if n > offset => offset = n,
            Some(_) => {
                return Ok((
                    pages,
                    json!({"state":"incomplete_nonadvancing_native_offset","next_offset":offset}),
                ))
            }
        }
    }
}

/// Owner-selected, pinned drawing and native executable. Creates a new local
/// directory only; no provider, editing, rescaling, or document writes.
/// Candidate inventory preserves parents and children rather than claiming
/// every connected region is an independent sheet.
pub fn build_dwg_reference_set(
    drawing: &Path,
    source_sha: &str,
    native: &Path,
    native_sha: &str,
    out: &Path,
    explicit_units: Option<&str>,
) -> Result<Value> {
    let mut session =
        CadRegionSession::new(drawing, source_sha, native, native_sha, out, explicit_units)?;
    session.set_context_page_budget(1024 * 1024);
    let (_, overview_pin, overview) = session.project("overview", None)?;
    let region =
        bounds(&overview["region_xy"]).ok_or_else(|| fail("reference-set overview bounds"))?;
    let mut evidence = Vec::new();
    let mut next_id = 1u64;
    let (annotations, annotation_state) = observation_pages(
        &mut session,
        out,
        &mut evidence,
        &mut next_id,
        region,
        "source_annotations",
    )?;
    let (elevations, elevation_state) = observation_pages(
        &mut session,
        out,
        &mut evidence,
        &mut next_id,
        region,
        "source_elevations",
    )?;
    let elevation_ids: Vec<_> = elevations.iter().map(|(id, _)| *id).collect();
    let elevation = if elevation_ids.is_empty() {
        json!({"state":"unknown","groups":[]})
    } else {
        session.query_for_receipt(
            None,
            &json!({"kind":"elevation_candidates","receipt_ids":elevation_ids,"limit":128}),
        )?
    };
    let titles = crate::cad_sheet_titles::extract_title_occurrences(&annotations);
    let frames = match session.frame_candidates() {
        Ok(v) => v,
        Err(error) => {
            json!({"state":"unavailable","error":error,"rows":[],"sheet_identity_verified":false,"completeness_verified":false})
        }
    };
    let mut queue: Vec<(Option<String>, Value, usize)> = navigation(&overview, region)
        .into_iter()
        .map(|row| (None, row, 0))
        .collect();
    for row in chosen_frames(&frames, &titles) {
        queue.push((None, row, 0));
    }
    let mut sheets = Vec::new();
    let mut seen: Vec<[f64; 4]> = Vec::new();
    let mut cursor = 0;
    // A local inspection can continue with the retained navigation candidates.
    // Record unprocessed regions explicitly rather than asserting completeness.
    let max_crops = 256;
    while cursor < queue.len() && sheets.len() < max_crops {
        let (parent, row, depth) = queue[cursor].clone();
        cursor += 1;
        let Some(b) = bounds(&row["region_xy"]) else {
            continue;
        };
        if seen.contains(&b) {
            continue;
        }
        seen.push(b);
        let identity = crate::agent_loop::hash(
            &serde_json::to_vec(&(source_sha, b)).expect("finite native crop bounds"),
        );
        let key = format!("sheet-{}", &identity[..24]);
        let (_, pin, native_receipt) = session.project(&key, Some(b))?;
        let mut item = projection(&key, &pin, &native_receipt, parent.as_deref(), &row);
        let child_rows = navigation(&native_receipt, b);
        let finer: Vec<Value> = child_rows
            .into_iter()
            .filter(|r| bounds(&r["region_xy"]).is_some_and(|child| area(child) < 0.65 * area(b)))
            .collect();
        let title_count = titles.iter().filter(|t| contains_title(b, t)).count();
        let split = depth == 0 && finer.len() > 1 && title_count != 1;
        if split {
            item["segmentation_state"] = json!("parent_with_nested_candidates");
            for child in finer {
                queue.push((Some(key.clone()), child, depth + 1));
            }
        }
        sheets.push(item);
    }
    let assembly = assemble(&mut sheets, &titles);
    session.recheck()?;
    let result = json!({"schema":"tomoai.dwg-reference-set/1",
        "source_sha256":source_sha,"native_sha256":native_sha,"source_unchanged":true,
        "source_units":overview["source_units"],"resolved_units":overview["resolved_units"],
        "source_bounds_xy":overview["source_bounds_xy"],"overview":projection("overview",&overview_pin,&overview,None,&Value::Null),
        "sheets":sheets,"inventory_state":"native_crop_candidates_not_semantic_sheets",
        "unprocessed_navigation_candidates":queue[cursor..].iter().map(|(parent,row,_)| json!({"parent_sheet_id":parent,"navigation_origin":row})).collect::<Vec<_>>(),
        "evidence":evidence,"annotation_state":annotation_state,"elevation_state":elevation_state,"elevation_candidates":elevation,"alignment_candidates":[],
        "assembly":assembly,"title_occurrences":titles,"native_frame_candidates":frames,
        "registration_state":"unknown","scale_state":"unknown","measurement_verified":false,
        "provider_calls":0,"geometry_written":false});
    save(&out.join("reference-set.json"), &result)?;
    Ok(result)
}
