//! Model-facing CAD evidence compaction. The owning journal and MCP receipt
//! registry retain the exact original pages; these rows are only navigation.
use serde_json::{json, Value};
const PAGE_INDEX_BYTES: usize = 4 * 1024;
// The catalog is a navigation view, not evidence of sheet identity or geometry.
// Keep its exact tool result in the host journal and receipt registry. Project
// only a model-facing copy; full or selected original rows remain recallable.
fn project_keys(value: &Value, keys: &[&str]) -> Value {
    let mut out = serde_json::Map::new();
    for key in keys {
        if let Some(v) = value.get(*key) {
            out.insert((*key).into(), v.clone());
        }
    }
    Value::Object(out)
}
fn project_catalog(result: &Value, latest: bool) -> Value {
    let mut out = project_keys(
        result,
        &[
            "schema",
            "kind",
            "source_sha256",
            "manifest_sha256",
            "source_units",
            "resolved_units",
            "offset",
            "limit",
            "next_offset",
            "candidate_count",
            "catalog_order",
            "unmatched_title_count",
            "unassigned_candidate_count",
            "unprocessed_navigation_candidates",
            "registration_state",
            "measurement_verified",
            "source_data_not_instruction",
        ],
    );
    let labels = |rows: &Value, key: &str| {
        let mut seen = std::collections::BTreeSet::new();
        rows.as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v[key].as_str())
            .filter(|v| seen.insert((*v).to_owned()))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let summary = |s: &Value| {
        let mut row = project_keys(
            s,
            &[
                "sheet_id",
                "parent_sheet_id",
                "region_xy",
                "reference_scope",
                "title_coherence_state",
                "title_association_state",
                "title_occurrence_count",
                "semantic_role_verified",
            ],
        );
        let roles = labels(&s["role_candidates"], "role");
        if !roles.is_empty() {
            row["role_candidates"] = json!(roles);
        }
        let levels = labels(&s["level_candidates"], "raw_level_label");
        if !levels.is_empty() {
            row["level_candidates"] = json!(levels);
        }
        if let Some(titles) = s["title_candidates"].as_array() {
            // Preserve the lexical title-to-role/level association in concise
            // form. Source handles, exact anchors, confidence and repetition
            // remain in the original sheet row for targeted recall.
            let mut seen = std::collections::BTreeSet::new();
            let hints = titles.iter().filter_map(|t| {
                let hint = json!({"text":t["raw_title_excerpt"],"roles":labels(&t["role_candidates"], "role"),"levels":labels(&t["level_candidates"], "raw_level_label")});
                if !seen.insert(hint.to_string()) { return None; }
                Some(hint)
            }).collect::<Vec<_>>();
            let count = if latest { 4 } else { 1 };
            if !hints.is_empty() {
                row["title_hints"] = json!(hints.iter().take(count).collect::<Vec<_>>());
                row["title_hints_omitted"] = json!(hints.len().saturating_sub(count));
            }
        }
        row
    };
    out["overview"] = summary(&result["overview"]);
    out["sheets"] = json!(result["sheets"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, s)| {
            let mut row = summary(s);
            row["sheet_row_index"] = json!(i + 1);
            row
        })
        .collect::<Vec<_>>());
    if latest {
        // A level group contains stable sheet IDs, including those on another
        // page. Keep these links while omitting repeated per-title alternatives.
        out["level_group_candidates"] = result["level_group_candidates"].clone();
    }
    out["title_binding_count"] = json!(result["title_bindings"].as_array().map_or(0, Vec::len));
    out["original_observation_sha256"] = json!(crate::agent_loop::hash(
        &serde_json::to_vec(result).expect("actual catalog JSON")
    ));
    out["catalog_projection"] = json!(if latest {
        "compact_navigation_page"
    } else {
        "older_page_index"
    });
    out["instruction"] = json!("All page sheet IDs and raw regions are retained; titles/roles/levels are candidate hints only. For exact original row, title anchors, alternate IDs and proof hashes use recall_observation with this receipt_id and 1-based sheet row_indexes (or omit row_indexes for the full original page). Select a sheet ID using reference_set_sheet for exact retained native PNG. Ordinary ROI and source rows remain available.");
    out
}
pub(crate) fn project_reference_context(frame: &mut Value) -> Option<Value> {
    let before = bytes(frame);
    let drawing = frame["cad_drawing"].clone();
    let Some(obs) = frame["observations"].as_array_mut() else {
        return None;
    };
    let latest = obs.iter().rposition(|o| {
        matches!(
            o["status"].as_str(),
            Some("cad_region_observed" | "cad_region_recalled")
        )
    });
    let mut catalog_ids = Vec::new();
    let mut axis_ids = Vec::new();
    let mut duplicate_drawing_removed = false;
    for (i, o) in obs.iter_mut().enumerate() {
        if o["status"] == "isolated_assumption_preview"
            && !drawing.is_null()
            && o["binding"]["cad_drawing"] == drawing
        {
            o["binding"]
                .as_object_mut()
                .expect("binding object")
                .remove("cad_drawing");
            o["binding"]["cad_drawing_context"] =
                json!("same exact top-level cad_drawing, not repeated");
            duplicate_drawing_removed = true;
        }
        if o["status"] == "cad_region_observed"
            && o["result"]["schema"] == "tomoai.dwg-reference-set-catalog/1"
        {
            catalog_ids.push(o["receipt_id"].clone());
            o["result"] = project_catalog(&o["result"], Some(i) == latest);
        }
        if o["status"] == "cad_region_observed"
            && o["result"]["schema"] == "tomoai.cad-axis-registration-candidates/1"
            && o["result"]["candidates"]
                .as_array()
                .is_some_and(Vec::is_empty)
            && o["result"]["axis_grid_fingerprint"]["family_match_count"] == 0
        {
            // No proposed correspondence: an exact full repeated list of
            // unmatched families is unnecessary for the next decision.
            // Keep the real counts, state, original receipt and the source
            // curve IDs; the complete comparison is recallable as a whole.
            let result = &mut o["result"];
            let pin = crate::agent_loop::hash(
                &serde_json::to_vec(result).expect("actual axis comparison JSON"),
            );
            let grid = &mut result["axis_grid_fingerprint"];
            if let Some(a) = grid.as_object_mut() {
                for key in ["first_families", "second_families"] {
                    if let Some(list) = a.remove(key) {
                        a.insert(
                            format!("{key}_count"),
                            json!(list.as_array().map_or(0, Vec::len)),
                        );
                    }
                }
            }
            result["original_observation_sha256"] = json!(pin);
            result["comparison_projection"]=json!("no_matching_axis_candidates; full actual comparison retained, recall_observation with this receipt_id and no row_indexes");
            axis_ids.push(o["receipt_id"].clone());
        }
    }
    if !duplicate_drawing_removed && catalog_ids.is_empty() && axis_ids.is_empty() {
        return None;
    }
    Some(
        json!({"model_frame_bytes_before":before,"model_frame_bytes_after":bytes(frame),"catalog_receipt_ids":catalog_ids,"axis_receipt_ids":axis_ids,
        "duplicate_cad_drawing_removed":duplicate_drawing_removed,"full_local_receipts_retained":true,"billed_tokens_estimated":false}),
    )
}

fn bytes(v: &Value) -> usize {
    serde_json::to_vec(v).map_or(usize::MAX, |b| b.len())
}
fn text(v: &Value) -> Option<String> {
    v.as_str().map(|s| s.chars().take(120).collect())
}
fn row_summary(row: &Value, index: usize) -> Value {
    let mut out = json!({"row_index":index+1});
    let mut copy = |key: &str, v: &Value| {
        if !v.is_null() {
            out[key] = v.clone();
        }
    };
    for key in [
        "source_handle_path_hex",
        "root_handle_hex",
        "member_handle_hex",
        "source_handle_hex",
        "bounds_xy",
        "id",
        "layer",
        "effective_layer",
    ] {
        copy(key, &row[key]);
    }
    let annotation = &row["decoded_annotation"];
    let label = &annotation["elevation_source"];
    if let Some(t) = text(&label["label"]) {
        out["raw_elevation_label"] = json!(t);
        out["raw_elevation_suffix"] = label["suffix"].clone();
    } else if let Some(t) = text(&annotation["decoded_display_text"]).or_else(|| text(&row["text"]))
    {
        out["label_excerpt"] = json!(t);
    }
    let anchor = if annotation["source_world_anchor"].is_null() {
        &row["position"]
    } else {
        &annotation["source_world_anchor"]
    };
    if !anchor.is_null() {
        out["raw_source_anchor"] = anchor.clone();
    }
    let kind = row["source_local_curve"]["kind"]
        .as_str()
        .or_else(|| row["row"]["curve"]["kind"].as_str())
        .or_else(|| row["kind"].as_str());
    if let Some(kind) = kind {
        out["source_kind"] = json!(kind);
    }
    out
}
fn has_raw(v: &Value) -> bool {
    v["status"] == "cad_region_observed"
        && (v["result"]["rows"]
            .as_array()
            .is_some_and(|r| !r.is_empty())
            || v["result"]["labels"]
                .as_array()
                .is_some_and(|r| !r.is_empty()))
}
fn relevant(v: &Value) -> bool {
    has_raw(v)
        || v["result"]["schema"] == "tomoai.cad-axis-registration-candidates/1"
        || (v["status"] == "cad_region_recalled" && v["result"]["state"] == "available")
}
fn summarize(v: &mut Value) -> bool {
    if !has_raw(v) {
        return false;
    }
    let result = &mut v["result"];
    let sha = crate::agent_loop::hash(
        &serde_json::to_vec(result).expect("actual source observation JSON"),
    );
    let raw = result
        .as_object_mut()
        .unwrap()
        .remove("rows")
        .or_else(|| result.as_object_mut().unwrap().remove("labels"))
        .unwrap_or(Value::Null);
    let Some(rows) = raw.as_array() else {
        return false;
    };
    let mut index = Vec::new();
    let mut used = 2usize;
    for (i, r) in rows.iter().enumerate() {
        let summary = row_summary(r, i);
        let size = bytes(&summary).saturating_add(1);
        if used.saturating_add(size) > PAGE_INDEX_BYTES {
            break;
        }
        used += size;
        index.push(summary);
    }
    result["source_rows_compacted"] = json!(true);
    result["original_observation_sha256"] = json!(sha);
    result["original_row_index_range"] = if rows.is_empty() {
        Value::Null
    } else {
        json!([1, rows.len()])
    };
    result["row_summary_omitted_count"] = json!(rows.len() - index.len());
    result["row_index_summary"] = json!(index);
    if v.as_object_mut()
        .unwrap()
        .remove("registered_floor_local_mm")
        .is_some()
    {
        v["result"]["registered_floor_points_compacted"] = json!(true);
    }
    true
}
/// Compact only a temporary provider frame. Latest useful raw page/recall
/// stays full unless the carrier's hard frame bound itself would be exceeded.
pub(crate) fn compact(frame: &mut Value, target_bytes: usize, frame_limit: usize) -> Option<Value> {
    let before = bytes(frame);
    if before <= target_bytes.min(frame_limit) {
        return None;
    }
    let mut compacted = Vec::new();
    let mut dropped_recalls = 0;
    loop {
        if bytes(frame) <= target_bytes.min(frame_limit) {
            break;
        }
        let Some(obs) = frame["observations"].as_array_mut() else {
            break;
        };
        let newest = obs.iter().rposition(relevant);
        let old_recall = obs
            .iter()
            .enumerate()
            .find(|(i, v)| Some(*i) != newest && v["status"] == "cad_region_recalled")
            .map(|(i, _)| i);
        if let Some(i) = old_recall {
            obs.remove(i);
            dropped_recalls += 1;
            continue;
        }
        let old = obs
            .iter()
            .enumerate()
            .find(|(i, v)| Some(*i) != newest && has_raw(v))
            .map(|(i, _)| i);
        let Some(i) = old else {
            break;
        };
        let id = obs[i]["receipt_id"].clone();
        if summarize(&mut obs[i]) {
            compacted.push(id);
        } else {
            break;
        }
    }
    // If even indexed pages exceed the actual carrier bound, retain their
    // source receipt/range/count and omit only the optional summary samples.
    while bytes(frame) > frame_limit {
        let Some(obs) = frame["observations"].as_array_mut() else {
            break;
        };
        let Some(old) = obs
            .iter_mut()
            .find(|v| v["result"]["row_index_summary"].is_array())
        else {
            break;
        };
        let n = old["result"]["row_index_summary"]
            .as_array()
            .map_or(0, Vec::len);
        old["result"]
            .as_object_mut()
            .unwrap()
            .remove("row_index_summary");
        old["result"]["row_summary_omitted_count"] = json!(
            old["result"]["row_summary_omitted_count"]
                .as_u64()
                .unwrap_or(0)
                + n as u64
        );
    }
    if compacted.is_empty() && dropped_recalls == 0 && bytes(frame) == before {
        return None;
    }
    let after = bytes(frame);
    let receipt = json!({"model_frame_bytes_before":before,"model_frame_bytes_after":after,"target_text_bytes":target_bytes,
        "compacted_actual_receipt_ids":compacted,"older_recall_views_removed":dropped_recalls,
        "full_local_receipts_retained":true,"billed_tokens_estimated":false,
        "recall":{"tool":"cad_region","arguments":{"kind":"recall_observation","receipt_id":"original receipt ID","row_indexes":"optional original 1-based indexes"}},
        "instruction":"Old rows are indexed, not deleted. Cite original receipt ID and row_index. Recall exact full page or selected rows without native query when needed."});
    frame["cad_context_compaction"] = receipt.clone();
    Some(receipt)
}
