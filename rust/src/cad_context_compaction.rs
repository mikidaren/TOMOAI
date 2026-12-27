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
    let mut elevation_ids = Vec::new();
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
        if Some(i) != latest
            && o["status"] == "cad_region_observed"
            && o["result"]["schema"] == "tomoai.cad-elevation-candidates/1"
        {
            let result = &mut o["result"];
            let original_pin = crate::agent_loop::hash(
                &serde_json::to_vec(result).expect("actual elevation candidates"),
            );
            let source_pages = result["source_pages"].clone();
            if let Some(groups) = result["candidates"].as_array_mut() {
                for group in groups {
                    if let Some(examples) = group["occurrence_examples"].as_array_mut() {
                        for example in examples {
                            let known_region =
                                example["references"].as_array().is_some_and(|refs| {
                                    refs.iter().any(|r| {
                                        source_pages.as_array().is_some_and(|pages| {
                                            pages.iter().any(|p| {
                                                p["receipt_id"] == r[0]
                                                    && p["region_xy"] == example["source_region_xy"]
                                            })
                                        })
                                    })
                                });
                            let unknown_title = example["nearby_title_candidate"]["state"]
                                == "unknown_no_retained_title_region_match";
                            if let Some(row) = example.as_object_mut() {
                                if known_region {
                                    row.remove("source_region_xy");
                                }
                                if unknown_title {
                                    row.remove("nearby_title_candidate");
                                }
                            }
                        }
                    }
                }
            }
            result["original_observation_sha256"] = json!(original_pin);
            result["occurrence_projection"] = json!("All returned raw labels, suffixes, anchors, handle paths and original reference pairs are retained. Omitted source_region_xy is the region of the corresponding source_pages.receipt_id; omitted nearby_title_candidate means no retained match, not verified absence. Re-run elevation_candidates for full derived groups or recall original receipt rows.");
            elevation_ids.push(o["receipt_id"].clone());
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
    if !duplicate_drawing_removed
        && catalog_ids.is_empty()
        && axis_ids.is_empty()
        && elevation_ids.is_empty()
    {
        return None;
    }
    Some(
        json!({"model_frame_bytes_before":before,"model_frame_bytes_after":bytes(frame),"catalog_receipt_ids":catalog_ids,"axis_receipt_ids":axis_ids,"elevation_receipt_ids":elevation_ids,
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
    // Keep every exact elevation-label occurrence navigable (not just the
    // first byte-limited sample). These are what a level schedule needs.
    let elevations = result["evidence_kind"] == "elevations";
    for (i, r) in rows.iter().enumerate() {
        let summary = if elevations {
            let a = &r["decoded_annotation"];
            json!({"row_index":i+1,"source_handle_path_hex":r["source_handle_path_hex"],"raw_elevation_label":a["elevation_source"]["label"],"raw_elevation_suffix":a["elevation_source"]["suffix"],"raw_source_anchor":a["source_world_anchor"]})
        } else {
            row_summary(r, i)
        };
        let size = bytes(&summary).saturating_add(1);
        if !elevations && used.saturating_add(size) > PAGE_INDEX_BYTES {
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
    // A read-only schedule/reference review is a long evidence conversation.
    // Previous complete raw pages are navigation once delivered; don't resend
    // them on every turn merely because the next frame is still below budget.
    // The newest relevant page/recall remains complete for inspection.
    let source_only = matches!(frame["scope"].as_str(),
        Some("Local selected DWG level and shared-anchor registration planning only, no geometry or native project write."
             | "Source-reference recognition and advisory association only. No building geometry, floor schedule requirement, draft execution or project write."));
    let mut compacted = Vec::new();
    let mut dropped_recalls = 0;
    if source_only {
        if let Some(obs) = frame["observations"].as_array_mut() {
            let newest = obs.iter().rposition(|r| {
                relevant(r)
                    || (r["status"] == "cad_region_observed"
                        && matches!(
                            r["result"]["kind"].as_str(),
                            Some("visual" | "elevation_candidates")
                        ))
            });
            for (i, row) in obs.iter_mut().enumerate() {
                if Some(i) != newest && summarize(row) {
                    compacted.push(row["receipt_id"].clone());
                }
            }
        }
    }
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

#[cfg(test)]
mod historical_cad_tests {
    use super::*;
    use std::{collections::BTreeMap, fs, path::PathBuf};
    #[test]
    #[ignore = "read-only actual local completed source journal; no provider or native call"]
    fn historical_cad_source_frame_projection() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_CAD_CONTEXT_AUDIT_ROOT").unwrap());
        let mut paths = fs::read_dir(root.join("turn-progress"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect::<Vec<_>>();
        paths.sort();
        let mut originals = BTreeMap::new();
        let mut total_before = 0;
        let mut total_after = 0;
        let mut frames = Vec::new();
        for path in paths {
            let event: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            if event["event"] == "tool_finished" {
                if let Some(text) = event["data"]["response"].as_str() {
                    let value: Value = serde_json::from_str(text).unwrap();
                    if let (Some(id), Some(result)) = (
                        value["id"].as_u64(),
                        value["result"].get("structuredContent"),
                    ) {
                        originals.insert(id, result.clone());
                    }
                }
            }
            if event["event"] != "provider_started" {
                continue;
            }
            let text = event["data"]["frame"].as_str().unwrap();
            let mut frame: Value = serde_json::from_str(text).unwrap();
            if let Some(o) = frame.as_object_mut() {
                o.remove("cad_context_compaction");
            }
            let observations = frame["observations"].as_array_mut().unwrap();
            for obs in observations.iter_mut() {
                if let Some(original) = obs["receipt_id"].as_u64().and_then(|id| originals.get(&id))
                {
                    obs["result"] = original.clone();
                }
            }
            // Retain the real latest observation; only earlier pages become navigation.
            let newest = observations.iter().rposition(|r| {
                relevant(r)
                    || (r["status"] == "cad_region_observed"
                        && matches!(
                            r["result"]["kind"].as_str(),
                            Some("visual" | "elevation_candidates")
                        ))
            });
            let newest_raw = newest
                .and_then(|i| observations.get(i))
                .filter(|o| has_raw(o))
                .map(|o| o["result"].clone());
            project_reference_context(&mut frame);
            let target = frame["context_compaction_target_tokens"]
                .as_u64()
                .unwrap_or(150000)
                .saturating_sub(1024) as usize;
            let limit = frame["provider_frame_byte_limit"].as_u64().unwrap() as usize;
            compact(&mut frame, target, limit);
            if let Some(raw) = newest_raw {
                assert!(frame["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|o| o["result"] == raw));
            }
            for obs in frame["observations"].as_array().unwrap() {
                let Some(original) = obs["receipt_id"].as_u64().and_then(|id| originals.get(&id))
                else {
                    continue;
                };
                if obs["result"]["source_rows_compacted"] == true {
                    assert_eq!(
                        obs["result"]["original_observation_sha256"],
                        crate::agent_loop::hash(&serde_json::to_vec(original).unwrap())
                    );
                    let rows = original["rows"]
                        .as_array()
                        .or_else(|| original["labels"].as_array())
                        .unwrap();
                    assert_eq!(
                        obs["result"]["original_row_index_range"],
                        json!([1, rows.len()])
                    );
                    if original["evidence_kind"] == "elevations"
                        && obs["result"]["row_index_summary"].is_array()
                    {
                        assert_eq!(
                            obs["result"]["row_index_summary"].as_array().unwrap().len(),
                            rows.len()
                        );
                    }
                    for idx in obs["result"]["row_index_summary"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        let row = &rows[idx["row_index"].as_u64().unwrap() as usize - 1];
                        if idx["source_handle_path_hex"].is_array() {
                            assert_eq!(
                                idx["source_handle_path_hex"],
                                row["source_handle_path_hex"]
                            );
                        }
                    }
                }
            }
            let before = text.len();
            let after = bytes(&frame);
            total_before += before;
            total_after += after;
            frames.push(json!({"turn":event["data"]["turn"],"actual_prior_text_bytes":before,"new_local_text_bytes":after}));
        }
        assert!(!frames.is_empty());
        assert!(total_after < total_before);
        println!(
            "{}",
            json!({"actual_prior_text_bytes":total_before,"new_local_text_bytes":total_after,"frames":frames,"tokens_measured":false,"model_calls":0})
        );
    }
}
