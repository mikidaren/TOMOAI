//! Model-facing CAD evidence compaction. The owning journal and MCP receipt
//! registry retain the exact original pages; these rows are only navigation.
use serde_json::{json, Value};
const PAGE_INDEX_BYTES: usize = 4 * 1024;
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
    has_raw(v) || (v["status"] == "cad_region_recalled" && v["result"]["state"] == "available")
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
