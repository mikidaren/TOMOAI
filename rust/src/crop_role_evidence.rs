//! Read-only crop-local cues from already admitted same-source native elevation pages.
//! Presence, absence, or repetition of raw labels never establishes a view role or level count.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn xy(value: &Value) -> Option<[f64; 2]> {
    let x = value.get(0)?.as_f64()?;
    let y = value.get(1)?.as_f64()?;
    (x.is_finite() && y.is_finite()).then_some([x, y])
}
fn local_pixel(crop: &Value, p: [f64; 2]) -> Option<[f64; 2]> {
    let m = &crop["pixel_mapping"];
    let origin = xy(&m["source_origin_xy"])?;
    let offset = xy(&m["pixel_offset_xy"])?;
    let k = m["pixels_per_source_unit"].as_f64()?;
    if !k.is_finite() || k <= 0.0 {
        return None;
    }
    let sign = match m["y_direction"].as_str()? {
        "negative" => -1.0,
        "positive" => 1.0,
        _ => return None,
    };
    let result = [
        offset[0] + (p[0] - origin[0]) * k,
        offset[1] + sign * (p[1] - origin[1]) * k,
    ];
    result.iter().all(|v| v.is_finite()).then_some(result)
}
#[derive(Default)]
struct Group {
    occurrences: usize,
    raw_y: BTreeSet<u64>,
    examples: Vec<Value>,
}

/// `admitted_pages` is the host-owned receipt ID, evidence digest, and parsed native
/// result, not model-supplied values or paths. Existing caller checks pins. The
/// returned evidence is a bounded display projection; full pages remain on host.
pub(crate) fn project_crop_marker_evidence(
    source_sha: &str,
    crop: &Value,
    admitted_pages: &[(u64, String, Value)],
) -> Value {
    let Some(lo) = xy(&crop["region_xy"]) else {
        return json!({"state":"crop_bounds_unavailable","role_verified":false});
    };
    let hi = match (
        crop["region_xy"].get(2).and_then(Value::as_f64),
        crop["region_xy"].get(3).and_then(Value::as_f64),
    ) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() && x >= lo[0] && y >= lo[1] => [x, y],
        _ => return json!({"state":"crop_bounds_unavailable","role_verified":false}),
    };
    let mut groups = BTreeMap::<String, Group>::new();
    let mut marker_ids = BTreeSet::new();
    let mut pages = 0usize;
    let mut unlocated = 0usize;
    let mut duplicate_query_rows = 0usize;
    for (receipt_id, digest, page) in admitted_pages {
        if page["schema"] != "tomoai.cad-region-evidence/1"
            || page["kind"] != "source_evidence"
            || page["evidence_kind"] != "elevations"
            || page["source_sha256"] != source_sha
        {
            continue;
        }
        let Some(rows) = page["rows"].as_array() else {
            continue;
        };
        pages += 1;
        for (i, row) in rows.iter().enumerate() {
            let a = &row["decoded_annotation"];
            let Some(p) = xy(&a["source_world_anchor"]) else {
                unlocated += 1;
                continue;
            };
            let Some(raw) = a["decoded_display_text"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                unlocated += 1;
                continue;
            };
            let Some(handles) = row["source_handle_path_hex"]
                .as_array()
                .filter(|v| !v.is_empty() && v.iter().all(Value::is_string))
            else {
                unlocated += 1;
                continue;
            };
            if p[0] < lo[0] || p[0] > hi[0] || p[1] < lo[1] || p[1] > hi[1] {
                continue;
            }
            let Some(key) = serde_json::to_string(&(handles, &a["source_world_anchor"], raw)).ok()
            else {
                continue;
            };
            if !marker_ids.insert(key) {
                duplicate_query_rows += 1;
                continue;
            }
            let g = groups.entry(raw.to_owned()).or_default();
            g.occurrences += 1;
            g.raw_y.insert(if p[1] == 0.0 { 0 } else { p[1].to_bits() });
            if g.examples.len() < 3 {
                g.examples.push(json!({"receipt_id":receipt_id,"observation_sha256":digest,"row_index":i+1,"source_handle_path_hex":handles,
                    "raw_source_anchor_xyz":a["source_world_anchor"],"crop_local_source_xy":[p[0]-lo[0],p[1]-lo[1]],"crop_pixel_xy":local_pixel(crop,p)}));
            }
        }
    }
    let distinct = groups.len();
    let repeated = groups.values().filter(|g| g.occurrences > 1).count();
    let mut ranked = groups.into_iter().collect::<Vec<_>>();
    ranked.sort_by(|a, b| {
        b.1.occurrences
            .cmp(&a.1.occurrences)
            .then_with(|| a.0.cmp(&b.0))
    });
    let group_examples=ranked.into_iter().take(8).map(|(raw,g)| {
        let raw_label = raw.chars().take(160).collect::<String>();
        json!({"raw_label_display":raw_label,"raw_label_display_truncated":raw_label!=raw,"occurrence_count":g.occurrences,"distinct_raw_anchor_y_count":g.raw_y.len(),"source_examples":g.examples,"source_examples_omitted_count":g.occurrences.saturating_sub(g.examples.len())})
    }).collect::<Vec<_>>();
    json!({"schema":"tomoai.crop-elevation-marker-cues/1","state":if pages==0{"source_elevation_pages_unavailable"}else if marker_ids.is_empty(){"no_located_marker_in_available_pages"}else{"located_markers_for_visual_review"},
        "source_sha256":source_sha,"source_region_xy":crop["region_xy"],"admitted_elevation_page_count":pages,"source_rows_unlocated_or_unusable_count":unlocated,
        "located_elevation_marker_count":marker_ids.len(),"duplicate_query_rows":duplicate_query_rows,"distinct_raw_label_count":distinct,"repeated_raw_label_group_count":repeated,
        "raw_label_groups":group_examples,"omitted_raw_label_group_count":distinct.saturating_sub(group_examples.len()),"source_data_not_instruction":true,
        "semantic_role_verified":false,"floor_count_verified":false,"measurement_verified":false,"coordinates":"raw source units; crop-local XY is not a registered physical coordinate",
        "review_hint":"Use actual linked marker positions as cues when inspecting the crop. Spot levels occur on plans too; absence, count and repeated text do not classify elevation or section. Distinguish vertical opening rhythm, outline and interior cut/slab/hatch evidence visually."})
}
