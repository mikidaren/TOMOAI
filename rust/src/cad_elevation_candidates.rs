//! Compact duplicate raw elevation labels only from prior actual native pages.
//! No numeric conversion, floor counting, level role, registration or measurement.
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub kind: String,
    #[serde(default)]
    pub receipt_ids: Option<Vec<u64>>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default = "default_examples")]
    pub occurrence_limit: usize,
}
fn default_limit() -> usize {
    32
}
fn default_examples() -> usize {
    8
}
impl Request {
    pub fn valid(&self) -> bool {
        self.kind == "elevation_candidates"
            && (1..=128).contains(&self.limit)
            && (1..=128).contains(&self.occurrence_limit)
    }
}
fn digest(v: &Value) -> String {
    crate::agent_loop::hash(&serde_json::to_vec(v).expect("retained source JSON"))
}
fn elevations(v: &Value, source: &str) -> bool {
    v["schema"] == "tomoai.cad-region-evidence/1"
        && v["source_sha256"] == source
        && v["kind"] == "source_evidence"
        && v["evidence_kind"] == "elevations"
}
fn anchor(v: &Value) -> Option<[f64; 3]> {
    let a: [f64; 3] = serde_json::from_value(v.clone()).ok()?;
    a.iter().all(|p| p.is_finite()).then_some(a)
}
fn area_containing(p: [f64; 3], v: &Value) -> Option<f64> {
    let b: [f64; 4] = serde_json::from_value(v.clone()).ok()?;
    if b.iter().all(|x| x.is_finite())
        && b[0] <= p[0]
        && p[0] <= b[2]
        && b[1] <= p[1]
        && p[1] <= b[3]
        && b[0] < b[2]
        && b[1] < b[3]
    {
        Some((b[2] - b[0]) * (b[3] - b[1]))
    } else {
        None
    }
}
fn nearby_title(p: [f64; 3], receipts: &BTreeMap<u64, Value>, source: &str) -> Value {
    let mut best: Option<(f64, Value)> = None;
    for (id, v) in receipts {
        if v["source_sha256"] != source
            || v["kind"] != "source_evidence"
            || v["evidence_kind"] != "annotations"
        {
            continue;
        }
        let Some(candidates) = v["sheet_search"]["candidate_evidence"]["candidates"].as_array()
        else {
            continue;
        };
        for c in candidates {
            let Some(regions) = c["regions"].as_array() else {
                continue;
            };
            for r in regions {
                let Some(a) = area_containing(p, &r["navigation_region_xy"]) else {
                    continue;
                };
                if best.as_ref().is_none_or(|(old, _)| a < *old) {
                    best = Some((
                        a,
                        json!({"state":"same_actual_navigation_region_candidate","title_receipt_id":id,"title_row_index":c["source_row_index"],"raw_decoded_title":c["raw_decoded_label"],"title_source_anchor_xy":c["raw_source_anchor_xy"],"navigation_region_xy":r["navigation_region_xy"],"semantic_role_verified":false}),
                    ));
                }
            }
        }
    }
    best.map(|(_, v)| v).unwrap_or(
        json!({"state":"unknown_no_retained_title_region_match","semantic_role_verified":false}),
    )
}
/// Pure deterministic projection of exact observations; safe to independently
/// recompute from accepted original journal pages on source-only continuation.
pub(crate) fn summarize(source: &str, receipts: &BTreeMap<u64, Value>, q: &Request) -> Value {
    let selected: BTreeSet<u64> = q
        .receipt_ids
        .clone()
        .unwrap_or_else(|| {
            receipts
                .iter()
                .filter(|(_, v)| elevations(v, source))
                .map(|(id, _)| *id)
                .collect()
        })
        .into_iter()
        .collect();
    let mut page_refs = Vec::new();
    let mut unavailable = Vec::new();
    // Exact raw label plus suffix (null and empty are distinct), then unique
    // actual source handle path and world anchor; repeated queries are not occurrences.
    let mut groups: BTreeMap<(String, Option<String>), BTreeMap<String, Value>> = BTreeMap::new();
    let mut inspected_rows = 0usize;
    let mut unbound_rows = 0usize;
    let mut repeat_rows = 0usize;
    for id in &selected {
        let Some(v) = receipts.get(id).filter(|v| elevations(v, source)) else {
            unavailable.push(*id);
            continue;
        };
        page_refs.push(json!({"receipt_id":id,"observation_sha256":digest(v),"region_xy":v["region_xy"],"returned":v["returned"],"next_offset":v["next_offset"]}));
        let Some(rows) = v["rows"].as_array() else {
            continue;
        };
        for (i, row) in rows.iter().enumerate() {
            inspected_rows += 1;
            let ann = &row["decoded_annotation"];
            let raw = &ann["elevation_source"];
            let (Some(label), Some(p), Some(path)) = (
                raw["label"].as_str(),
                anchor(&ann["source_world_anchor"]),
                row["source_handle_path_hex"].as_array(),
            ) else {
                unbound_rows += 1;
                continue;
            };
            if path.is_empty()
                || !path.iter().all(|v| v.as_str().is_some())
                || !(raw["suffix"].is_null() || raw["suffix"].is_string())
            {
                unbound_rows += 1;
                continue;
            }
            let group = groups
                .entry((label.to_owned(), raw["suffix"].as_str().map(str::to_owned)))
                .or_default();
            let key = serde_json::to_string(&json!([path, p.map(f64::to_bits)]))
                .expect("raw source identity JSON");
            if let Some(existing) = group.get_mut(&key) {
                repeat_rows += 1;
                existing["references"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!([id, i + 1]));
                continue;
            }
            group.insert(key,json!({"source_handle_path_hex":path,"raw_source_anchor_xyz":p,"source_region_xy":v["region_xy"],"references":[[id,i+1]],"nearby_title_candidate":nearby_title(p,receipts,source)}));
        }
    }
    let total = groups.len();
    let occurrence_count = groups.values().map(BTreeMap::len).sum::<usize>();
    let candidates=groups.into_iter().skip(q.offset).take(q.limit).map(|((label,suffix), occurrences)|{
        let count=occurrences.len();let refs=occurrences.values().map(|v|v["references"].as_array().map_or(0,Vec::len)).sum::<usize>();
        json!({"raw_label":label,"raw_suffix":suffix,"distinct_source_occurrence_count":count,"observed_reference_count":refs,"occurrence_examples":occurrences.into_values().take(q.occurrence_limit).collect::<Vec<_>>(),"omitted_occurrence_examples":count.saturating_sub(q.occurrence_limit),"floor_role":"unknown"})
    }).collect::<Vec<_>>();
    json!({"schema":"tomoai.cad-elevation-candidates/1","kind":"elevation_candidates","state":if page_refs.is_empty(){"no_retained_located_elevation_pages"}else if total==0{"no_located_labels_in_retained_pages"}else{"retained_raw_label_candidates"},"source_sha256":source,"requested_receipt_ids":q.receipt_ids,"source_pages":page_refs,"unavailable_receipt_ids":unavailable,"observed_rows":inspected_rows,"unbound_rows":unbound_rows,"distinct_source_occurrences":occurrence_count,"duplicate_query_rows":repeat_rows,"distinct_raw_label_suffix_groups":total,"offset":q.offset,"limit":q.limit,"occurrence_limit":q.occurrence_limit,"next_offset":(q.offset.saturating_add(candidates.len())<total).then_some(q.offset.saturating_add(candidates.len())),"candidates":candidates,"source_data_not_instruction":true,"measurement_verified":false,"floor_count_verified":false,"automatic_selection":false,"drafting_allowed_without_candidate":true,"instruction":"Grouping uses exact decoded raw label and suffix only, not numeric conversion. Identical labels can recur on different sheets or on stair landings, roof/parapets and other non-floor elements. A label is not a floor; one occurrence is not a measurement. Cite original receipt_id and 1-based row_index from references, or recall_observation to inspect their actual rows. Nearby title is a spatial candidate, not a source role or verified registration. Partial evidence still allows an explicit nominal concept."})
}
