//! Current Group-only advisory review from actual cold native member archives.
//! Existing rectangular factor predicates are reused; no model or geometry write.
use super::*;
use crate::reference_runner::component_split::read_current_floor_rect_bounds;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct DeclaredUse {
    role: String,
    note: Option<String>,
}
pub(super) fn declared_uses(candidate: &Value) -> BTreeMap<String, DeclaredUse> {
    let a = &candidate["assembly_plan"];
    let claims = a["claims"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    a["components"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let id = c["id"].as_str()?;
            let role = c["role"].as_str()?.to_owned();
            let note = c["claims"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|claim| {
                    claims
                        .iter()
                        .find(|r| r["id"] == *claim)
                        .and_then(|r| r["statement"].as_str())
                        .map(|s| s.chars().take(180).collect::<String>())
                });
            Some((id.to_owned(), DeclaredUse { role, note }))
        })
        .collect()
}
pub(super) fn project(
    graph: &Value,
    group_id: &Value,
    base: i64,
    next: Option<i64>,
    expected: u64,
    uses: &BTreeMap<String, DeclaredUse>,
) -> Value {
    let fallback = || {
        json!({"state":"current_group_bounds_unavailable","expected_current_floor_occurrences":expected,
        "nominal_level_interval_mm":[json!(base),json!(next)],"advisory_only":true,"structural_or_circulation_verified":false})
    };
    let Some(group) = graph["groups"]
        .as_array()
        .and_then(|a| a.iter().find(|g| g["id"] == *group_id))
    else {
        return fallback();
    };
    let Some(members) = group["members"].as_array() else {
        return fallback();
    };
    let index = |name: &str| {
        graph[name]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((r["id"].as_str()?, r)))
            .collect::<BTreeMap<_, _>>()
    };
    let instances = index("instances");
    let defs = index("definitions");
    let objects = index("objects");
    let mut checked = 0u64;
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    let mut raw_lo = [f64::INFINITY; 3];
    let mut raw_hi = [f64::NEG_INFINITY; 3];
    let mut up = 0u64;
    let mut below = 0u64;
    let mut both = 0u64;
    let mut roles = BTreeMap::<String, [u64; 3]>::new();
    // Severity only orders examples for attention. Crossing is not refusal.
    let mut examples = Vec::<(bool, i64, Value)>::new();
    for root in members {
        let Some(instance) = root.as_str().and_then(|id| instances.get(id)) else {
            continue;
        };
        let Some(def) = instance["definition"].as_str().and_then(|id| defs.get(id)) else {
            continue;
        };
        let Some(leaves) = def["members"].as_array() else {
            continue;
        };
        for leaf in leaves {
            let Some(object) = leaf.as_str().and_then(|id| objects.get(id)) else {
                continue;
            };
            let Some(archive) = object["geometry"]["entity"]["archive"].as_str() else {
                continue;
            };
            let Ok(body) = serde_json::from_str::<Value>(archive) else {
                continue;
            };
            let Ok((n, raw)) = read_current_floor_rect_bounds(&body, instance) else {
                continue;
            };
            checked += 1;
            for k in 0..3 {
                lo[k] = lo[k].min(n[0][k]);
                hi[k] = hi[k].max(n[1][k]);
                raw_lo[k] = raw_lo[k].min(raw[0][k]);
                raw_hi[k] = raw_hi[k].max(raw[1][k]);
            }
            let under = n[0][2] < base;
            let over = next.is_some_and(|z| n[1][2] > z);
            if !under && !over {
                continue;
            }
            below += u64::from(under);
            up += u64::from(over);
            both += u64::from(under && over);
            let id = body["id"].as_str().unwrap_or("");
            let usage = uses.get(id);
            let role = usage.map(|r| r.role.as_str()).unwrap_or("unknown");
            let entry = roles.entry(role.to_owned()).or_default();
            entry[0] += 1;
            entry[1] += u64::from(under);
            entry[2] += u64::from(over);
            // Potential legitimate uses are flagged, never accepted as proof.
            // Unsupported roles/notes retain unknown; do not infer stairs from
            // a body name or declare actual structural/circulation validity.
            let purpose = if role == "floor" && under && !over {
                "possible_floor_thickness"
            } else if matches!(role, "pilotis" | "core" | "stair" | "column" | "shaft") {
                "possible_continuous_member"
            } else {
                "review_extent_and_declared_use"
            };
            let urgent = purpose == "review_extent_and_declared_use";
            let excess = (base.saturating_sub(n[0][2]).max(0))
                .max(next.map_or(0, |z| n[1][2].saturating_sub(z).max(0)));
            examples.push((urgent,excess,json!({"instance":instance["name"],"member":object["name"],"definition_body":id,
                "declared_role":role,"declared_use_note":usage.and_then(|r|r.note.as_ref()),"review_purpose":purpose,
                "nominal_z_mm":[n[0][2],n[1][2]],"raw_z_mm_display_approx":[raw[0][2],raw[1][2]],
                "below_level":under,"above_next_level":over})));
        }
    }
    examples.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut shown = examples
        .iter()
        .filter(|x| x.0)
        .take(5)
        .map(|x| x.2.clone())
        .collect::<Vec<_>>();
    shown.extend(
        examples
            .iter()
            .filter(|x| !x.0)
            .take(8 - shown.len())
            .map(|x| x.2.clone()),
    );
    if shown.len() < 8 {
        shown.extend(
            examples
                .iter()
                .filter(|x| x.0)
                .skip(5)
                .take(8 - shown.len())
                .map(|x| x.2.clone()),
        );
    }
    json!({"schema":"tomoai.current-floor-cross-level-review/1","state":if checked==expected{"observed_current_group"}else if checked>0{"partial_current_group"}else{"current_group_bounds_unavailable"},
        "expected_current_floor_occurrences":expected,"actual_rectangular_occurrences_checked":checked,"unreviewed_occurrences":expected.saturating_sub(checked),
        "nominal_level_interval_mm":[json!(base),json!(next)],"next_level_known":next.is_some(),
        "actual_world_bounds_nominal_mm":(checked>0).then_some([lo,hi]),"actual_raw_world_bounds_mm_display_approx":(checked>0).then_some([raw_lo,raw_hi]),
        "below_level_count":below,"above_next_level_count":up,"both_count":both,"cross_level_count":below+up-both,
        "declared_role_crossing_counts":roles.iter().map(|(r,n)|json!({"role":r,"total":n[0],"below":n[1],"above":n[2]})).collect::<Vec<_>>(),
        "examples":shown,"examples_omitted_count":examples.len().saturating_sub(shown.len()),
        "advisory_only":true,"structural_or_circulation_verified":false,"level_interval_is_ownership_not_clipping":true})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider, SupervisorDecision,
    };
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
        time::Duration,
    };

    #[test]
    #[ignore = "actual previously created generic floor CP and native preview; local response only"]
    fn actual_generic_floor_cross_level_review_reaches_supervisor() {
        let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
        let floor = path("TOMOAI_CROSS_LEVEL_TEST_STAGE");
        let draft = path("TOMOAI_CROSS_LEVEL_TEST_DRAFT");
        let curl = path("TOMOAI_CROSS_LEVEL_TEST_CURL");
        let stage: Value =
            serde_json::from_slice(&std::fs::read(floor.join("stage.json")).unwrap()).unwrap();
        let cp = floor.join("preview/checkpoint.json");
        let png = floor.join("preview/preview.png");
        let receipt = floor.join("preview/complete.json");
        let sha = stage["native_checkpoint_sha256"].as_str().unwrap();
        let native = read_cp(&cp, sha).unwrap();
        let g = graph(&native).unwrap();
        let candidate: Value =
            serde_json::from_slice(&std::fs::read(draft.join("agent-candidate.json")).unwrap())
                .unwrap();
        let count = stage["floor_occurrences"].as_u64().unwrap();
        assert!(count >= 3);
        // The original generic stage is unchanged. A deliberately narrower
        // review-only band exercises both directions without authoring geometry.
        let review = project(
            g,
            &stage["group_id"],
            100,
            Some(1000),
            count,
            &declared_uses(&candidate),
        );
        let mut historical = stage.clone();
        historical["elevation_mm"] = json!(100);
        historical["next_elevation_mm"] = json!(1000);
        assert_eq!(
            retained_cross_level_review(&cp, sha, &historical, &draft),
            review
        );
        assert_eq!(review["state"], "observed_current_group");
        assert_eq!(review["actual_rectangular_occurrences_checked"], count);
        assert!(review["above_next_level_count"].as_u64().unwrap() > 0);
        assert!(review["below_level_count"].as_u64().unwrap() > 0);
        assert!(review["examples"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["declared_role"] == "wall"));
        assert!(review["examples"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["declared_role"] == "floor"
                && r["review_purpose"] == "possible_floor_thickness"));
        assert_eq!(review["structural_or_circulation_verified"], false);
        let review_for_server = review.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = CompatibleConfig::new(
            CompatibleProvider::Local {
                port: listener.local_addr().unwrap().port(),
            },
            "cross-level-supervisor-fixture",
            None,
            30,
        )
        .unwrap()
        .with_non_streaming();
        let digest = |p: &PathBuf| digest_file(p, 128 * 1024 * 1024).unwrap();
        let mut host = CompatibleHost::new(
            config,
            curl.clone(),
            digest(&curl),
            true,
            CancelToken::default(),
        )
        .unwrap();
        let png_pin = digest(&png);
        let doc = SupervisorCandidate {
            checkpoint: cp.clone(),
            checkpoint_sha256: sha.to_owned(),
            preview: png,
            preview_sha256: png_pin.clone(),
            preview_receipt: receipt.clone(),
            preview_receipt_sha256: digest(&receipt),
            document_summary: json!({"scope":"generic review-only narrowed nominal interval; actual native geometry unchanged",
                "floor_stage_scope":{"current_level_id":stage["level_id"],"group":stage["group"],"nominal_z_mm":100,"next_elevation_mm":1000,
                    "stage":{"current_floor_cross_level_review":review}}}),
        };
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(25))).unwrap();
            let mut r = BufReader::new(&mut s);
            let mut n = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    n = v.trim().parse::<usize>().unwrap();
                }
            }
            let mut bytes = vec![0; n];
            r.read_exact(&mut bytes).unwrap();
            let frame: Value = serde_json::from_slice(&bytes).unwrap();
            let content = frame["messages"][1]["content"].as_array().unwrap();
            let text: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(
                text["current_document_summary"]["floor_stage_scope"]["stage"]
                    ["current_floor_cross_level_review"],
                review_for_server
            );
            assert_eq!(text["comparison_context"]["native_preview_sha256"], png_pin);
            assert!(content.last().unwrap()["image_url"]["url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,"));
            let advice=json!({"decision":"revise","deviations":["unnaturally narrow nominal test band intersects some walls"],"local_corrections":["Inspect the actual crossing wall examples; retain the floor thickness"],"user_question":null}).to_string();
            let body=json!({"object":"chat.completion","id":"cross-level-fixture","model":"cross-level-supervisor-fixture","choices":[{"index":0,"message":{"role":"assistant","content":advice},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":8,"total_tokens":20}}).to_string();
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let result = host
            .supervise_once(
                "Review this generic current floor concept",
                &[],
                &doc,
                true,
                None,
            )
            .unwrap();
        server.join().unwrap();
        assert_eq!(result.decision, Some(SupervisorDecision::Revise));
        assert_eq!(
            result.provider_receipt.as_ref().unwrap()["actual_remote_model_calls"],
            0
        );
        assert_eq!(digest(&cp), sha);
        println!("actual current Group cross-level evidence received by local supervisor, {} checked, above {}, below {}, examples {}",count,doc.document_summary["floor_stage_scope"]["stage"]["current_floor_cross_level_review"]["above_next_level_count"],doc.document_summary["floor_stage_scope"]["stage"]["current_floor_cross_level_review"]["below_level_count"],doc.document_summary["floor_stage_scope"]["stage"]["current_floor_cross_level_review"]["examples"].as_array().unwrap().len());
    }
}
