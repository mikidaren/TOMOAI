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
fn guide_title(title: &Value) -> bool {
    // A repeated-template lexical clue is not erased; it simply does not
    // steer segmentation by itself. Bare unique titles remain candidates.
    title["segmentation_title_guide_eligible"] != false
}

fn parent_guides(
    queue: &[(Option<String>, Value, usize)],
    titles: &[Value],
) -> BTreeMap<usize, Vec<Value>> {
    let mut out: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for title in titles.iter().filter(|t| guide_title(t)) {
        let best = queue
            .iter()
            .enumerate()
            .filter_map(|(i, (_, r, _))| {
                let b = bounds(&r["region_xy"])?;
                let d = close_distance(b, title)?;
                if d > 0.5 {
                    return None;
                }
                let rank = if r["candidate_origin"] == "native_direct_rectangular_frame" && d == 0.0
                {
                    0
                } else if d == 0.0 {
                    1
                } else {
                    2
                };
                Some((i, rank, d, area(b)))
            })
            .min_by(|a, b| {
                a.1.cmp(&b.1)
                    .then_with(|| a.2.total_cmp(&b.2))
                    .then_with(|| a.3.total_cmp(&b.3))
            });
        if let Some((i, _, _, _)) = best {
            out.entry(i).or_default().push(title.clone());
        }
    }
    out
}

fn guide_children(
    parent: [f64; 4],
    titles: &[Value],
    navigation: &[Value],
    gutter: &[Value],
) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for title in titles {
        let best = gutter
            .iter()
            .chain(navigation)
            .filter_map(|row| {
                let b = bounds(&row["region_xy"])?;
                let d = close_distance(b, title)?;
                if !inside(b, parent) || d > 0.5 {
                    return None;
                }
                let rank = if d == 0.0 && row["candidate_origin"] == "native_png_white_gutter" {
                    0
                } else if d == 0.0 {
                    1
                } else {
                    2
                };
                Some((row, rank, d, area(b)))
            })
            .min_by(|a, b| {
                a.1.cmp(&b.1)
                    .then_with(|| a.2.total_cmp(&b.2))
                    .then_with(|| a.3.total_cmp(&b.3))
            });
        if let Some((row, _, _, _)) = best {
            let mut selected = row.clone();
            let b = bounds(&row["region_xy"]).unwrap();
            // A real title anchor can lie just outside a drawing's ink. Include
            // it only when the expanded crop stays inside the actual parent.
            if let Some(t) = title_point(title) {
                let expanded = [
                    b[0].min(t[0]),
                    b[1].min(t[1]),
                    b[2].max(t[0]),
                    b[3].max(t[1]),
                ];
                if inside(expanded, parent) {
                    selected["original_native_child_region_xy"] = json!(b);
                    selected["region_xy"] = json!(expanded);
                }
            }
            if !out.iter().any(|p| p["region_xy"] == selected["region_xy"]) {
                selected["selected_title_occurrence_id"] = title["title_occurrence_id"].clone();
                out.push(selected);
            }
        }
    }
    out
}

fn chosen_frames(frames: &Value, titles: &[Value]) -> Vec<Value> {
    let rows = frames["rows"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut selected = Vec::new();
    for title in titles.iter().filter(|t| guide_title(t)) {
        let choice = rows
            .iter()
            .filter(|r| {
                bounds(&r["region_xy"]).is_some_and(|b| {
                    contains_title(b, title)
                        && titles
                            .iter()
                            .filter(|t| guide_title(t) && contains_title(b, t))
                            .count()
                            == 1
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
            .filter(|t| guide_title(t) && contains_title(b, t))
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
    for title in titles.iter().filter(|t| guide_title(t)) {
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
        bindings.push(json!({"title_occurrence_id":title["title_occurrence_id"],"primary_candidate_sheet_id":primary_id,
            "association_state":state,"alternate_sheet_ids":candidates.iter().skip(1).map(|(s,_,_)|s["sheet_id"].clone()).collect::<Vec<_>>(),
            "association_verified":false}));
    }
    let title_by_id: BTreeMap<_, _> = titles
        .iter()
        .filter_map(|t| t["title_occurrence_id"].as_str().map(|id| (id, t)))
        .collect();
    let mut primary_titles: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for binding in &bindings {
        if binding["association_state"] == "nearby_title_candidate" {
            continue;
        }
        if let (Some(sheet), Some(title)) = (
            binding["primary_candidate_sheet_id"].as_str(),
            binding["title_occurrence_id"].as_str(),
        ) {
            primary_titles
                .entry(sheet.to_owned())
                .or_default()
                .push(title.to_owned());
        }
    }
    for sheet in sheets.iter_mut() {
        let sheet_id = sheet["sheet_id"]
            .as_str()
            .expect("actual crop ID")
            .to_owned();
        let Some(ids) = primary_titles.get(&sheet_id) else {
            continue;
        };
        let rows = ids
            .iter()
            .filter_map(|id| title_by_id.get(id.as_str()).copied())
            .collect::<Vec<_>>();
        let roles: BTreeSet<_> = rows
            .iter()
            .flat_map(|t| t["role_candidates"].as_array().into_iter().flatten())
            .filter_map(|r| r["role"].as_str())
            .collect();
        let levels: BTreeSet<_> = rows
            .iter()
            .flat_map(|t| t["level_candidates"].as_array().into_iter().flatten())
            .filter_map(|r| r["raw_level_label"].as_str())
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let texts: BTreeSet<_> = rows
            .iter()
            .filter_map(|t| t["raw_title"].as_str())
            .collect();
        let leaf = sheet["segmentation_state"] != "parent_with_nested_candidates";
        let state = if !leaf {
            "parent_context_only"
        } else if roles.len() == 1 && levels.len() == 1 {
            "coherent_same_role_and_level_candidate"
        } else if roles.len() == 1 && levels.is_empty() && texts.len() == 1 {
            "coherent_same_caption_level_unknown"
        } else if levels.len() > 1 {
            "multiple_level_hints_review_required"
        } else {
            "role_or_level_coherence_unknown"
        };
        sheet["title_coherence_state"] = json!(state);
        sheet["primary_title_occurrence_ids"] = json!(ids);
        for binding in bindings
            .iter_mut()
            .filter(|b| b["primary_candidate_sheet_id"] == sheet_id)
        {
            binding["coherence_state"] = json!(state);
        }
        if leaf && roles.len() == 1 && levels.len() == 1 {
            let label = levels.into_iter().next().unwrap();
            groups.entry(label).or_default().insert(sheet_id.clone());
            assigned.insert(sheet_id);
        }
    }
    let group_rows=groups.into_iter().map(|(label,ids)|{
        let hash=crate::agent_loop::hash(label.as_bytes());
        let title_ids:Vec<_>=bindings.iter().filter(|b|b["primary_candidate_sheet_id"].as_str().is_some_and(|id|ids.contains(id))).map(|b|b["title_occurrence_id"].clone()).collect();
        json!({"group_id":format!("level-candidate-{}",&hash[..16]),"raw_level_label":label,"member_sheet_ids":ids,"level_evidence_refs":title_ids,
            "association_state":"candidate","registration_state":"unknown","registration_transform":null})
    }).collect::<Vec<_>>();
    json!({"groups":group_rows,"title_bindings":bindings,"unmatched_title_occurrences":unmatched,
        "unassigned_sheet_ids":sheets.iter().filter_map(|s|s["sheet_id"].as_str()).filter(|id|!assigned.contains(*id)).collect::<Vec<_>>(),
        "registration_state":"unknown","registration_transform":null,"physical_alignment_verified":false,"weak_lexical_title_occurrence_ids":titles.iter().filter(|t|!guide_title(t)).map(|t|t["title_occurrence_id"].clone()).collect::<Vec<_>>()})
}

fn projection(key: &str, pin: &str, receipt: &Value, parent: Option<&str>, nav: &Value) -> Value {
    let scope = if key == "overview" {
        "drawing_overview"
    } else {
        match nav["candidate_origin"].as_str() {
            Some("native_direct_rectangular_frame") => "direct_source_frame_candidate",
            Some("native_png_white_gutter") => "separated_view_region_candidate",
            Some("owner_selected_source_roi") => "owner_selected_view_roi_candidate",
            _ => "native_navigation_region_candidate",
        }
    };
    json!({"sheet_id":key,"parent_sheet_id":parent,"region_xy":receipt["region_xy"],
        "image_path":format!("{key}.png"),"sha256":pin,"native_receipt_path":format!("{key}.json"),"native_receipt_sha256":crate::agent_loop::hash(&serde_json::to_vec(receipt).expect("native receipt JSON")),
        "pixel_mapping":receipt["pixel_mapping"],"width":receipt["width"],"height":receipt["height"],
        "navigation_origin":nav,"segmentation_state":"native_crop_candidate","reference_scope":scope,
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
    build_dwg_reference_set_with_budget(
        drawing,
        source_sha,
        native,
        native_sha,
        out,
        explicit_units,
        1800,
    )
}

/// Time-bounded local scanning; any unprocessed native regions remain in the
/// manifest. The owning caller can choose the wall budget without a fixed
/// maximum crop count.
pub fn build_dwg_reference_set_with_budget(
    drawing: &Path,
    source_sha: &str,
    native: &Path,
    native_sha: &str,
    out: &Path,
    explicit_units: Option<&str>,
    max_wall_time_seconds: u64,
) -> Result<Value> {
    let started = std::time::Instant::now();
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
    let guidance = parent_guides(&queue, &titles);
    let mut sheets = Vec::new();
    let mut seen: Vec<[f64; 4]> = Vec::new();
    let mut cursor = 0;
    // A local inspection can continue with the retained navigation candidates.
    // Record unprocessed regions explicitly rather than asserting completeness.
    while cursor < queue.len()
        && started.elapsed() < std::time::Duration::from_secs(max_wall_time_seconds)
    {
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
        let (image, pin, native_receipt) = session.project(&key, Some(b))?;
        let mut item = projection(&key, &pin, &native_receipt, parent.as_deref(), &row);
        item["native_receipt_sha256"] = json!(digest_file(
            &out.join(format!("{key}.json")),
            RECEIPT_LIMIT
        )?);
        let child_rows = navigation(&native_receipt, b);
        let finer: Vec<Value> = child_rows
            .into_iter()
            .filter(|r| bounds(&r["region_xy"]).is_some_and(|child| area(child) < 0.65 * area(b)))
            .collect();
        let inside_titles = titles
            .iter()
            .filter(|t| guide_title(t) && contains_title(b, t))
            .count();
        let assigned = guidance.get(&(cursor - 1)).cloned().unwrap_or_default();
        let mut gutter = Vec::new();
        if depth == 0 && inside_titles != 1 {
            match crate::cad_untitled_ink::split_untitled_native_ink(
                &image,
                &native_receipt["pixel_mapping"],
                b,
            ) {
                Ok(mut pieces) if pieces.len() > 1 => {
                    item["untitled_split_state"] = json!("native_pixels_white_gutter_candidates");
                    for piece in &mut pieces {
                        piece["candidate_origin"] = json!("native_png_white_gutter");
                    }
                    gutter = pieces;
                }
                Ok(pieces) => {
                    item["untitled_split_state"] = json!({"state":"no_multiple_safe_gutter_regions","candidate_count":pieces.len()})
                }
                Err(e) => item["untitled_split_state"] = json!({"state":"unavailable","error":e}),
            }
        }
        if depth == 0 && inside_titles != 1 && gutter.is_empty() {
            match crate::cad_ink_roi::suggest_ambiguous_ink_rois(
                &image,
                &native_receipt["pixel_mapping"],
                b,
            ) {
                Ok(rois) => item["fallback_ink_roi_candidates"] = json!(rois),
                Err(e) => item["fallback_ink_roi_state"] = json!({"state":"unavailable","error":e}),
            }
        }
        // Do not flood the inventory with every small connected ink fragment.
        // Title-guided native children and safe full-axis gutter children are
        // rendered; all other native child regions remain inspectable context.
        let children = if depth != 0 {
            Vec::new()
        } else if !assigned.is_empty() && (assigned.len() > 1 || inside_titles > 1) {
            let mut children = guide_children(b, &assigned, &finer, &gutter);
            for piece in &gutter {
                if !children
                    .iter()
                    .any(|r| r["region_xy"] == piece["region_xy"])
                {
                    children.push(piece.clone());
                }
            }
            children
        } else if inside_titles == 0 && assigned.is_empty() {
            gutter.clone()
        } else {
            Vec::new()
        };
        item["alternate_native_navigation_candidates"] = json!(finer);
        item["unrendered_navigation_candidates"] = json!(finer
            .iter()
            .filter(|r| !children.iter().any(|c| c["region_xy"] == r["region_xy"]))
            .collect::<Vec<_>>());
        if !children.is_empty() {
            item["segmentation_state"] = json!("parent_with_nested_candidates");
            item["reference_scope"] = json!("drawing_context_with_view_candidates");
            for child in children {
                queue.push((Some(key.clone()), child, depth + 1));
            }
        }
        sheets.push(item);
    }
    let elevation_pages = elevations
        .iter()
        .filter_map(|(id, value)| {
            let sha = evidence.iter().find(|r| r["receipt_id"] == *id)?["sha256"]
                .as_str()?
                .to_owned();
            Some((*id, sha, value.clone()))
        })
        .collect::<Vec<_>>();
    for sheet in &mut sheets {
        sheet["elevation_role_cues"] = crate::crop_role_evidence::project_crop_marker_evidence(
            source_sha,
            sheet,
            &elevation_pages,
        );
    }
    let assembly = assemble(&mut sheets, &titles);
    session.recheck()?;
    let mut result = json!({"schema":"tomoai.dwg-reference-set/1",
        "source_sha256":source_sha,"native_sha256":native_sha,"source_unchanged":true,
        "source_units":overview["source_units"],"resolved_units":overview["resolved_units"],"operator_unit_assumption":explicit_units,
        "source_bounds_xy":overview["source_bounds_xy"],"overview":projection("overview",&overview_pin,&overview,None,&Value::Null),
        "sheets":sheets,"inventory_state":"native_crop_candidates_not_semantic_sheets",
        "unprocessed_navigation_candidates":queue[cursor..].iter().map(|(parent,row,_)| json!({"parent_sheet_id":parent,"navigation_origin":row})).collect::<Vec<_>>(),
        "evidence":evidence,"annotation_state":annotation_state,"elevation_state":elevation_state,"elevation_candidates":elevation,"alignment_candidates":[],
        "assembly":assembly,"title_occurrences":titles,"native_frame_candidates":frames,
        "registration_state":"unknown","scale_state":"unknown","measurement_verified":false,
        "work_budget":{"wall_time_seconds":max_wall_time_seconds,"elapsed_ms":started.elapsed().as_millis(),"time_limit_reached":cursor<queue.len()},"provider_calls":0,"geometry_written":false});
    // The existing native observations already carry the file-level class
    // census. Forward actual unresolved TCH advice to the initial model frame
    // without a new source parse, retaining the exact evidence receipt.
    if let Some((id, page)) = annotations
        .iter()
        .chain(elevations.iter())
        .find(|(_, page)| page["source_conversion_advice"].is_object())
    {
        if let Some(pin) = evidence
            .iter()
            .find(|r| r["receipt_id"] == *id)
            .and_then(|r| r["sha256"].as_str())
        {
            let mut advice = page["source_conversion_advice"].clone();
            advice["source_evidence_receipt_id"] = json!(id);
            advice["source_evidence_sha256"] = json!(pin);
            result["source_conversion_advice"] = advice;
        }
    }
    save(&out.join("reference-set.json"), &result)?;
    Ok(result)
}

/// Compare two owner-selected reference crop IDs with the existing real
/// source-curves / axis candidate tool. This is an isolated new read-only
/// receipt, not an automatic reference-plane registration or a metric fit.
pub fn compare_dwg_reference_sheets(
    drawing: &Path,
    source_sha: &str,
    native: &Path,
    native_sha: &str,
    manifest_path: &Path,
    manifest_sha: &str,
    first_sheet: &str,
    second_sheet: &str,
    observed_layer: Option<&str>,
    out: &Path,
) -> Result<Value> {
    if first_sheet == second_sheet {
        return Err(fail("distinct retained reference candidate IDs required"));
    }
    if digest_file(manifest_path, RECEIPT_LIMIT)? != manifest_sha {
        return Err(fail("retained reference set pin differs"));
    }
    let bytes =
        std::fs::read(manifest_path).map_err(|_| fail("cannot read retained reference set"))?;
    let manifest = crate::request::strict_json_bounded(&bytes, RECEIPT_LIMIT as usize)
        .map_err(|_| fail("invalid retained reference set"))?;
    if manifest["schema"] != "tomoai.dwg-reference-set/1"
        || manifest["source_sha256"] != source_sha
        || manifest["native_sha256"] != native_sha
    {
        return Err(fail("retained reference source or native carrier differs"));
    }
    let selected = |id: &str| -> Result<[f64; 4]> {
        let sheet = manifest["sheets"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["sheet_id"] == id))
            .ok_or_else(|| fail("unknown retained reference crop id"))?;
        bounds(&sheet["region_xy"])
            .ok_or_else(|| fail("retained reference crop region unavailable"))
    };
    let a = selected(first_sheet)?;
    let b = selected(second_sheet)?;
    if a == b {
        return Err(fail("distinct native source regions required"));
    }
    let mut session = CadRegionSession::new(
        drawing,
        source_sha,
        native,
        native_sha,
        out,
        manifest["operator_unit_assumption"].as_str(),
    )?;
    session.set_context_page_budget(1024 * 1024);
    let (_, _, overview) = session.project("overview", None)?;
    if overview["source_bounds_xy"] != manifest["source_bounds_xy"] {
        return Err(fail("retained reference source bounds differ"));
    }
    let mut pages = Vec::new();
    for (id, region, sheet_id) in [(1, a, first_sheet), (2, b, second_sheet)] {
        let page = session.query_for_receipt(
            Some(id),
            &json!({
                "kind":"source_curves","region_xy":region,"layer":observed_layer,"limit":128
            }),
        )?;
        let filename = format!("axis-observation-{id}.json");
        let sha = save(&out.join(&filename), &page)?;
        pages.push(json!({"receipt_id":id,"sheet_id":sheet_id,"path":filename,"sha256":sha,"returned":page["returned"],"next_offset":page["next_offset"]}));
    }
    let comparison = session.query_for_receipt(
        None,
        &json!({"kind":"compare_axis_candidates","first_receipt_id":1,"second_receipt_id":2}),
    )?;
    session.recheck()?;
    let receipt = json!({"schema":"tomoai.dwg-reference-sheet-comparison/1",
        "manifest_sha256":manifest_sha,"source_sha256":source_sha,"native_sha256":native_sha,
        "first_sheet_id":first_sheet,"second_sheet_id":second_sheet,"observed_layer":observed_layer,
        "source_observations":pages,"comparison":comparison,
        "source_coordinate_scale":1,"physical_scale_verified":false,"physical_alignment_verified":false,
        "registration_state":"unknown","registration_transform":null,"source_unchanged":true,"provider_calls":0,"geometry_written":false});
    save(&out.join("reference-sheet-comparison.json"), &receipt)?;
    Ok(receipt)
}

/// Inspect a caller-selected subregion inside an actual retained reference crop.
/// The result is a new local native projection, never a registration or edit.
pub fn project_dwg_reference_roi(
    drawing: &Path,
    source_sha: &str,
    native: &Path,
    native_sha: &str,
    manifest_path: &Path,
    manifest_sha: &str,
    parent_sheet_id: &str,
    region_xy: [f64; 4],
    out: &Path,
) -> Result<Value> {
    if digest_file(manifest_path, RECEIPT_LIMIT)? != manifest_sha {
        return Err(fail("retained reference manifest pin differs"));
    }
    let bytes = std::fs::read(manifest_path).map_err(|_| fail("cannot read reference manifest"))?;
    let manifest = crate::request::strict_json_bounded(&bytes, RECEIPT_LIMIT as usize)
        .map_err(|_| fail("invalid reference manifest"))?;
    if manifest["schema"] != "tomoai.dwg-reference-set/1"
        || manifest["source_sha256"] != source_sha
        || manifest["native_sha256"] != native_sha
    {
        return Err(fail("retained source or native carrier differs"));
    }
    let parent = if manifest["overview"]["sheet_id"] == parent_sheet_id {
        Some(&manifest["overview"])
    } else {
        manifest["sheets"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["sheet_id"] == parent_sheet_id))
    };
    let parent = parent
        .and_then(|r| bounds(&r["region_xy"]))
        .ok_or_else(|| fail("unknown retained reference parent crop"))?;
    if bounds(&json!(region_xy)).is_none() || !inside(region_xy, parent) {
        return Err(fail(
            "requested source ROI must lie inside actual retained parent",
        ));
    }
    let mut session = CadRegionSession::new(
        drawing,
        source_sha,
        native,
        native_sha,
        out,
        manifest["operator_unit_assumption"].as_str(),
    )?;
    let id_hash = crate::agent_loop::hash(
        &serde_json::to_vec(&(source_sha, region_xy)).expect("finite raw ROI"),
    );
    let id = format!("roi-{}", &id_hash[..24]);
    let (_, pin, receipt) = session.project(&id, Some(region_xy))?;
    if receipt["source_bounds_xy"] != manifest["source_bounds_xy"] {
        return Err(fail("native ROI source bounds differ"));
    }
    let item = projection(
        &id,
        &pin,
        &receipt,
        Some(parent_sheet_id),
        &json!({"candidate_origin":"owner_selected_source_roi","parent_region_xy":parent}),
    );
    session.recheck()?;
    let result = json!({"schema":"tomoai.dwg-reference-roi/1","source_sha256":source_sha,"native_sha256":native_sha,
        "manifest_sha256":manifest_sha,"parent_sheet_id":parent_sheet_id,"crop":item,
        "source_units":receipt["source_units"],"resolved_units":receipt["resolved_units"],"source_unchanged":true,
        "semantic_role_verified":false,"measurement_verified":false,"registration_state":"unknown","provider_calls":0,"geometry_written":false});
    save(&out.join("reference-roi.json"), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coherent_multi_title_group_preserves_distinct_occurrences() {
        let mut sheets = vec![
            json!({"sheet_id":"s","region_xy":[0,0,100,100],"segmentation_state":"native_crop_candidate"}),
        ];
        let title = |id: &str, x: f64, level: &str| {
            json!({"title_occurrence_id":id,"anchor_xyz":[x,10,0],
            "raw_title":"Generic floor plan","role_candidates":[{"role":"plan"}],
            "level_candidates":[{"raw_level_label":level}],"segmentation_title_guide_eligible":true})
        };
        let a = title("a", 10.0, "Level 1");
        let b = title("b", 20.0, "Level 1");
        let result = assemble(&mut sheets, &[a.clone(), b]);
        assert_eq!(
            sheets[0]["title_coherence_state"],
            "coherent_same_role_and_level_candidate"
        );
        assert_eq!(result["title_bindings"].as_array().unwrap().len(), 2);
        assert_eq!(result["groups"][0]["member_sheet_ids"], json!(["s"]));
        assert_eq!(
            result["groups"][0]["level_evidence_refs"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(result["physical_alignment_verified"], false);
        let conflict = assemble(&mut sheets, &[a, title("c", 20.0, "Level 2")]);
        assert_eq!(
            sheets[0]["title_coherence_state"],
            "multiple_level_hints_review_required"
        );
        assert_eq!(conflict["groups"], json!([]));
    }
}
