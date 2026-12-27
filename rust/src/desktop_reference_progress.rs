//! Host-only projection of actual local CAD progress. Never an instruction to
//! transform the project or a claim that the selected drawing role is verified.
use serde_json::{json, Value};
use std::{fs, path::Path};

fn read_json(path: &Path) -> Option<Value> {
    let m = fs::symlink_metadata(path).ok()?;
    if !m.is_file() || m.len() > 8 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
fn region(v: &Value) -> bool {
    serde_json::from_value::<[f64; 4]>(v.clone())
        .is_ok_and(|b| b.iter().all(|x| x.is_finite()) && b[0] < b[2] && b[1] < b[3])
}
fn pin(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn latest_files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut p: Vec<_> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    p.sort();
    p.reverse();
    p
}
/// Optional UI sidecar, after native image receipt and image pin actually exist.
/// Failure to publish UI metadata does not turn a valid drawing into an error.
pub(crate) fn note_native_projection(
    root: &Path,
    sequence: usize,
    key: &str,
    source: &str,
    native: &str,
    image_pin: &str,
    receipt: &Value,
) {
    let dir = root.join("projection-progress");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let temp = dir.join(format!("{sequence:08}.partial"));
    let dst = dir.join(format!("{sequence:08}.json"));
    let v = json!({"schema":"tomoai.native-reference-projection-progress/1","sequence":sequence,"projection_key":key,"projection_phase":if key=="overview"{"overview_ready"}else{"candidate_crop_ready"},"source_sha256":source,"native_sha256":native,"native_png_sha256":image_pin,"region_xy":receipt["region_xy"],"pixel_mapping":receipt["pixel_mapping"],"source_bounds_xy":receipt["source_bounds_xy"],"source_units":receipt["source_units"],"resolved_units":receipt["resolved_units"],"admitted_rows":receipt["admitted_rows"],"region_candidate_rows":receipt["region_candidate_rows"],"measurement_verified":false,"registration_state":"unknown"});
    if let Ok(bytes) = serde_json::to_vec(&v) {
        use std::io::Write;
        if let Ok(mut f) = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
        {
            if f.write_all(&bytes).is_ok() {
                drop(f);
                if !dst.exists() {
                    let _ = fs::rename(&temp, &dst);
                }
            }
        }
    }
}
fn prep(root: &Path, source: &str) -> Option<Value> {
    // One session owns the monotonic files; no speculative geometry or progress.
    for p in latest_files(&root.join("projection-progress")) {
        if let Some(v) = read_json(&p) {
            if v["schema"] == "tomoai.native-reference-projection-progress/1"
                && v["source_sha256"] == source
                && pin(&v["native_png_sha256"])
                && region(&v["region_xy"])
            {
                return Some(v);
            }
        }
    }
    None
}
fn query_history(root: &Path, source: &str) -> Vec<Value> {
    let paths = latest_files(&root.join("turn-progress"));
    let mut events = Vec::new();
    for path in paths {
        let Some(finished) = read_json(&path) else {
            continue;
        };
        if finished["schema"] != "tomoai.local-turn-progress/1"
            || finished["event"] != "tool_finished"
        {
            continue;
        }
        let Some(seq) = finished["sequence"].as_u64().filter(|x| *x > 1) else {
            continue;
        };
        let Some(started) = read_json(
            &root
                .join("turn-progress")
                .join(format!("{:06}.json", seq - 1)),
        ) else {
            continue;
        };
        if started["event"] != "tool_started" || started["sequence"] != seq - 1 {
            continue;
        }
        let Some(req) = started["data"]["frame"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
        else {
            continue;
        };
        if req["method"] != "tools/call" || req["params"]["name"] != "tomoai_inspect_cad_region" {
            continue;
        }
        let Some(reply) = finished["data"]["response"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
        else {
            continue;
        };
        if req["id"] != reply["id"] || reply["result"]["isError"] != false {
            continue;
        }
        let v = &reply["result"]["structuredContent"];
        if v["source_sha256"] != source {
            continue;
        }
        let kind = &req["params"]["arguments"]["kind"];
        let r = if region(&v["region_xy"]) {
            v["region_xy"].clone()
        } else {
            Value::Null
        };
        let candidate = &v["reference_set"]["candidate"];
        events.push(
            json!({"event_sequence":seq,"receipt_id":req["id"],"kind":kind,"result_kind":v["kind"],"region_xy":r,"source_regions":v["source_regions"],"source_receipt_ids":v["source_receipt_ids"],"sheet_id":v["reference_set"]["sheet_id"],"reference_manifest_sha256":if v["manifest_sha256"].is_string(){v["manifest_sha256"].clone()}else{v["reference_set"]["manifest_sha256"].clone()},"native_png_sha256":v["image"]["native_png_sha256"],"pixel_mapping":v["image"]["pixel_mapping"],"role_candidates":candidate["role_candidates"],"level_candidates":candidate["level_candidates"],"semantic_role_verified":false,"alignment_candidate_state":v["axis_grid_fingerprint"]["state"],"axis_candidate_state":v["state"],"registration_state":"unknown","measurement_verified":false,"actual_tool_result":true}),
        );
    }
    events.reverse();
    events
}
/// Read the selected host-owned CAD source directory (not a model-provided
/// path). The caller supplies its attachment pin. Returns progress, not image
/// bytes or project changes; raw source XY is never implicitly physical scale.
pub fn read_dwg_reference_progress(
    source_root: &Path,
    expected_source_sha256: &str,
) -> Option<Value> {
    if !pin(&json!(expected_source_sha256)) {
        return None;
    }
    let stage = if source_root.join("reference-set").is_dir() {
        source_root.join("reference-set")
    } else {
        source_root.to_path_buf()
    };
    let preparation = prep(&stage, expected_source_sha256)
        .or_else(|| prep(&source_root.join("projections"), expected_source_sha256));
    let manifest = read_json(&stage.join("reference-set.json"))
        .filter(|v| v["source_sha256"] == expected_source_sha256);
    let queries = query_history(source_root, expected_source_sha256);
    let current = queries.last();
    if preparation.is_none() && manifest.is_none() && current.is_none() {
        return None;
    }
    Some(
        json!({"schema":"tomoai.desktop-reference-progress/1","source_sha256":expected_source_sha256,"preparation":preparation,"reference_manifest_published":manifest.is_some(),"candidate_count":manifest.as_ref().and_then(|v|v["sheets"].as_array()).map(Vec::len),"current_source_query":current,"source_queries":queries,"coordinates":"raw_source_units_world_xy","measurement_verified":false,"project_write_authorized":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "actual native DWG and prior generic local CAD journal"]
    fn actual_native_and_cad_journal_reference_progress() {
        let envpath = |key| std::path::PathBuf::from(std::env::var_os(key).unwrap());
        let drawing = envpath("TOMOAI_PROGRESS_DWG");
        let native = envpath("TOMOAI_PROGRESS_NATIVE");
        let out = envpath("TOMOAI_PROGRESS_OUT");
        let source = crate::reference_runner::digest_file(&drawing, 8 * 1024 * 1024).unwrap();
        let carrier = crate::reference_runner::digest_file(&native, 256 * 1024 * 1024).unwrap();
        let mut session = crate::local_cad_region::CadRegionSession::new(
            &drawing, &source, &native, &carrier, &out, None,
        )
        .unwrap();
        let (image, pin, receipt) = session.project("overview", None).unwrap();
        let overview = read_dwg_reference_progress(&out, &source).unwrap();
        assert_eq!(
            overview["preparation"]["projection_phase"],
            "overview_ready"
        );
        assert_eq!(overview["preparation"]["native_png_sha256"], pin);
        assert_eq!(overview["preparation"]["region_xy"], receipt["region_xy"]);
        assert_eq!(
            crate::reference_runner::digest_file(&image, 4 * 1024 * 1024).unwrap(),
            pin
        );
        let b: [f64; 4] = serde_json::from_value(receipt["region_xy"].clone()).unwrap();
        let (_, crop_pin, crop) = session
            .project(
                "actual-crop",
                Some([b[0], b[1], (b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]),
            )
            .unwrap();
        let progress = read_dwg_reference_progress(&out, &source).unwrap();
        assert_eq!(
            progress["preparation"]["projection_phase"],
            "candidate_crop_ready"
        );
        assert_eq!(progress["preparation"]["native_png_sha256"], crop_pin);
        assert_eq!(progress["preparation"]["region_xy"], crop["region_xy"]);
        assert_eq!(progress["project_write_authorized"], false);
        assert!(read_dwg_reference_progress(&out, &"0".repeat(64)).is_none());
        let journal = envpath("TOMOAI_PROGRESS_JOURNAL");
        let public_pin = std::env::var("TOMOAI_PROGRESS_JOURNAL_SHA").unwrap();
        let v = read_dwg_reference_progress(&journal, &public_pin).unwrap();
        let q = v["source_queries"].as_array().unwrap();
        assert_eq!(q.len(), 5);
        assert_eq!(q[0]["kind"], "reference_set_catalog");
        assert_eq!(q[0]["region_xy"], Value::Null);
        assert_eq!(q[1]["kind"], "reference_set_sheet");
        assert!(region(&q[1]["region_xy"]) && super::pin(&q[1]["native_png_sha256"]));
        assert_eq!(q[2]["receipt_id"], 7);
        assert_eq!(q[3]["receipt_id"], 8);
        assert_eq!(
            q[4]["source_regions"],
            json!([q[2]["region_xy"], q[3]["region_xy"]])
        );
        assert_eq!(q[4]["source_receipt_ids"], json!([7, 8]));
        assert_eq!(q[4]["registration_state"], "unknown");
        fs::write(
            out.join("reference-progress-proof.json"),
            serde_json::to_vec(&json!({"native":progress,"actual_cad_journal":v})).unwrap(),
        )
        .unwrap();
    }
}
