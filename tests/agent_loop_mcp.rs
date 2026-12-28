//! Simulated provider decisions, real MCP subprocess and caller-built arguments.
//! Never count these tests as a live model or autonomous building benchmark.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::Instant,
};
use tomoai_core::{
    agent_loop::{run_loop, End, Journal, LoopHost, PrepareTool},
    types::{ErrorCode, Fault, Result},
};
struct Harness {
    process: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    calls: u8,
    consent: bool,
    mode: u8,
    local_cad: Option<(String, Value)>,
    local_cad_calls: usize,
    catalog: Option<Value>,
    concept_measurement: Option<(usize, usize)>,
    assumption_sha: Option<String>,
    research_sha: Option<String>,
}
impl Harness {
    fn new(consent: bool, mode: u8) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_tomoai"))
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = process.stdin.take().unwrap();
        let stdout = BufReader::new(process.stdout.take().unwrap());
        Self {
            process,
            stdin,
            stdout,
            calls: 0,
            consent,
            mode,
            local_cad: None,
            local_cad_calls: 0,
            catalog: None,
            concept_measurement: None,
            assumption_sha: None,
            research_sha: None,
        }
    }
}
impl Drop for Harness {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
const PHOTO_FALLBACK_WISH: &str = "请上网收集法国马赛公寓的可信公开照片和资料，帮我做一个可编辑的建筑概念模型，以真实实体公开照片和可用图纸为参考。允许有依据的可调概念假设，不要求测绘级一比一。照片不足也可以先按实际取得的公开资料完成可调草案，明确假设。请自主搜资料并建模，不是效果图。";

const ACTUAL_LONG_VISUAL_WISH: &str = r#"请上网收集法国马赛公寓的可信公开照片和资料，帮我做一个可编辑的建筑概念模型，以真实实体公开照片和可用图纸为参考。允许有依据的可调概念假设，不要求测绘级一比一。请自主搜资料并建模，不是效果图。这轮重点是真正看到建筑照片。如果某个公开网页只有文字或图标，请继续找其他真实候选并观察实际图片或正常网页截图。对照实景做立面凹凸、窗框、玻璃、栏杆、色调和屋顶细部，重复开间建立可重复使用的Block，每层用Group。"#;
fn generated_args(z: i64) -> Value {
    let part = |key: &str, origin, size| json!({"key":key,"role":"wall","material":"stone","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"unmeasured conceptual fixture"});
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"station-arch","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[190,180,160]}],"prototypes":[{"key":"entry","extent_mm":[3000,2800,3400],"parts":[part("left",[0,0,0],[400,300,3000]),part("right",[2600,0,0],[400,300,3000]),part("lintel",[0,0,z],[3000,300,400])],"protected_voids":[{"origin_mm":[400,0,0],"size_mm":[2200,300,3000]}]}],"instances":[{"key":"a","prototype":"entry","group":"entry-group","origin_mm":[0,0,0]},{"key":"b","prototype":"entry","group":"entry-group","origin_mm":[3700,0,0]}]})
}
/// Repeat a generic doorway family in a multi-row conceptual layout. Actual
/// typed preparation expands 96 reusable placements, not 768 model commands.
fn large_repeated_entry_layout() -> Value {
    let part = |key: &str, origin, size| {
        json!({"key":key,"role":"wall","material":"stone","rect":{"origin_mm":origin,"size_mm":size},
        "repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Editable concept entry module with real opening"})
    };
    let mut parts = vec![
        part("left", [0, 0, 0], [500, 250, 3000]),
        part("right", [3500, 0, 0], [500, 250, 3000]),
        part("lintel", [0, 0, 3000], [4000, 250, 500]),
    ];
    for i in 0..5 {
        parts.push(part(
            &format!("fin-{i}"),
            [250 + i * 750, 0, 3500],
            [250, 500, 500],
        ));
    }
    let instances=(0..96).map(|i|json!({"key":format!("entry-{i:03}"),"prototype":"entry","group":"floor","origin_mm":[(i%12)*4500,(i/12)*1000,0]})).collect::<Vec<_>>();
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm",
        "building_key":"large-entry","evidence":{"kind":"explicit_concept"},
        "materials":[{"key":"stone","rgb":[180,170,160]}],
        "prototypes":[{"key":"entry","extent_mm":[4000,500,4000],"parts":parts,
            "protected_voids":[{"origin_mm":[500,0,0],"size_mm":[3000,250,3000]}]}],"instances":instances})
}
impl LoopHost for Harness {
    fn execute_local_cad_draft(&mut self, sha: &str) -> Result<Option<Value>> {
        self.local_cad_calls += 1;
        match self.local_cad.take() {
            Some((expected, receipt)) if expected == sha => Ok(Some(receipt)),
            Some(_) => Err(Fault::new(
                ErrorCode::Stale,
                "synthetic mismatched CAD goal",
            )),
            None => Ok(None),
        }
    }

    fn allows_isolated_assumption_preview(&self, goal_sha: &str) -> bool {
        self.assumption_sha.as_deref() == Some(goal_sha)
    }

    fn allows_researched_assumption_draft(&self, goal_sha: &str) -> bool {
        self.research_sha.as_deref() == Some(goal_sha)
    }

    fn remaining_provider_token_budget(&self) -> Option<u64> {
        if self.mode == 88 {
            return Some(5_000u64.saturating_sub(self.calls as u64 * 1000));
        }
        matches!(self.mode, 84 | 85 | 86 | 87)
            .then_some(1_000_000u64.saturating_sub(self.calls as u64 * 1000))
    }
    fn extended_planning_turn_limit(&self) -> Option<usize> {
        matches!(self.mode, 87 | 88).then_some(256)
    }
    fn provider_frame_byte_limit(&self) -> usize {
        if matches!(self.mode, 87 | 88) {
            1024 * 1024
        } else {
            tomoai_core::agent_loop::DEFAULT_PROVIDER_FRAME_BYTES
        }
    }
    fn deadline_seconds(&self, public_research: bool) -> u64 {
        if matches!(self.mode, 87 | 88) {
            10_800
        } else if matches!(self.mode, 84 | 85 | 86) {
            3600
        } else if public_research {
            180
        } else {
            90
        }
    }
    fn recheck_researched_assumption_sources(&self, pins: &[Value]) -> Result<()> {
        if self.mode == 85 {
            assert_eq!(pins.len(), 1);
            assert_eq!(pins[0]["source_sha256"], "a".repeat(64));
            assert_eq!(pins[0]["derived_text_sha256"], "b".repeat(64));
            return Ok(());
        }
        Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "no fixture source verifier",
        ))
    }
    fn remaining_public_visual_views(&self) -> usize {
        if self.mode == 51 {
            3usize.saturating_sub(self.calls as usize)
        } else {
            0
        }
    }
    fn current_researched_visual_candidate(&self, goal_sha: &str) -> Option<Value> {
        if self.mode == 51 && self.calls >= 1 && self.research_sha.as_deref() == Some(goal_sha) {
            let candidate = |view: &str, id: &str| json!({"schema":"tomoai.qualitative-visual-candidate/1","state":"model_suggested_qualitative_cues","binding":{"goal_sha256":goal_sha,"image_sha256":id.repeat(64)},"observation":{"schema":"tomoai.qualitative-image-reply/2","status":"observations","view":view,"structure":["columns"],"surface_appearance":[],"rhythm":"repeated_bays","unknown":["scale_unknown"]},"execution_authorized":false});
            let roof = candidate("roof", "a");
            if self.calls == 1 {
                return Some(roof);
            }
            let mut facade = candidate("facade", "b");
            facade["view_count"] = json!(2);
            facade["additional_views"] = json!([roof]);
            return Some(facade);
        }
        if (matches!(self.mode, 49 | 53) && self.calls >= 1 || self.mode == 50 && self.calls >= 2)
            && self.research_sha.as_deref() == Some(goal_sha)
        {
            Some(
                json!({"schema":"tomoai.qualitative-visual-candidate/1","state":"model_suggested_qualitative_cues","binding":{"goal_sha256":goal_sha},"observation":{"schema":"tomoai.qualitative-image-reply/2","status":"observations","view":"oblique","structure":["columns"],"surface_appearance":[],"rhythm":"repeated_bays","unknown":["scale_unknown"]},"execution_authorized":false}),
            )
        } else {
            None
        }
    }
    fn mcp(&mut self, frame: &[u8], _: Instant) -> Result<Option<Vec<u8>>> {
        let v: Value = serde_json::from_slice(frame).unwrap();
        if matches!(self.mode, 84 | 85 | 86) && v["params"]["name"] == "tomoai_public_research" {
            let op = v["params"]["arguments"]["operation"].as_str().unwrap();
            let empty =
                json!({"original_subject_calls":[],"alias_operations":[],"actual_page_aliases":[]});
            let fixture = match (self.mode, op) {
                (84, "search") => {
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"search","receipt":{"state":"search_leads","verified_http_successes":1,"candidates":[{"page_id":7,"title":"Example Museum"}]},"image_search_options":{"original_subject_calls":[{"operation":"commons_images"}],"actual_page_aliases":[],"alias_operations":[]},"identity_operation_options":[],"execution_authorized":false})
                }
                (84, "commons_images") => {
                    assert_eq!(self.calls, 3);
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"commons_images","receipt":{"state":"no_candidates","verified_http_successes":1,"leads":[]},"image_search_options":empty,"execution_authorized":false})
                }
                (85, "acquire") => {
                    assert_eq!(self.calls, 1);
                    let url = "https://example.org/reference";
                    json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire","lead_id":1,"execution_authorized":false,"raw_bytes_exposed":false,"image_search_options":empty,"receipt":{"state":"source_bytes_acquired","verified_http_successes":1,"source_receipt":{"source":{"url":url},"acquisition":{"sha256":"a".repeat(64)}},"derived":{"sha256":"b".repeat(64)}},"numeric_observations":[],"numeric_projection":{"numeric_observations":[],"source_sha256":"a".repeat(64),"derived_text_sha256":"b".repeat(64),"source_url":url,"source_authority_verified":false,"automatic_assumption_generated":false,"receipt_pins":{"parent_receipt_json":"c".repeat(64),"receipt_json":"d".repeat(64),"derivation_receipt_json":"e".repeat(64)}}})
                }
                (84, "identity_media") | (86, "commons_images_for_alias") => {
                    return Err(Fault::new(
                        ErrorCode::InvalidIntent,
                        "fixture unavailable source operation",
                    ))
                }
                _ => panic!("unexpected research {op} on mode {}", self.mode),
            };
            return Ok(Some(json!({"jsonrpc":"2.0","id":v["id"],"result":{"isError":false,"structuredContent":fixture}}).to_string().into_bytes()));
        }
        if self.mode == 51 && v["params"]["name"] == "tomoai_public_research" {
            let lead = v["params"]["arguments"]["lead_id"].as_u64().unwrap();
            assert_eq!(lead, self.calls as u64);
            let result = json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire_openverse_image","lead_id":lead,"receipt":{"state":"source_bytes_acquired","verified_http_successes":1},"execution_authorized":false});
            return Ok(Some(json!({"jsonrpc":"2.0","id":v["id"],"result":{"isError":false,"structuredContent":result}}).to_string().into_bytes()));
        }
        if self.mode == 50 && v["params"]["name"] == "tomoai_public_research" {
            if self.calls == 1 {
                return Err(Fault::new(
                    ErrorCode::WriteNotAuthorized,
                    "browser image search unavailable or consumed; no replay",
                ));
            }
            assert_eq!(
                self.calls, 2,
                "redundant research must not be dispatched once the image was observed"
            );
            let result = json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire_openverse_image","lead_id":1,"receipt":{"state":"source_bytes_acquired","verified_http_successes":1},"execution_authorized":false});
            return Ok(Some(json!({"jsonrpc":"2.0","id":v["id"],"result":{"isError":false,"structuredContent":result}}).to_string().into_bytes()));
        }
        if matches!(self.mode, 48 | 49 | 53) && v["params"]["name"] == "tomoai_public_research" {
            // Synthetic receipt with no raw/derived source pins. Real intake,
            // skill and ordinary geometry tools still go through the MCP child.
            assert_eq!(v["params"]["arguments"]["operation"], "acquire");
            let fixture = json!({"schema":"tomoai.public-research-tool-receipt/1","operation":"acquire","lead_id":1,"execution_authorized":false,
                "receipt":{"state":"source_bytes_acquired","verified_http_successes":1}});
            return Ok(Some(json!({"jsonrpc":"2.0","id":v["id"],"result":{"isError":false,"structuredContent":fixture}}).to_string().into_bytes()));
        }
        if self.mode == 47 && v["params"]["name"] == "tomoai_public_research" {
            let args = &v["params"]["arguments"];
            let op = args["operation"].as_str().unwrap();
            let mut fixture = json!({"schema":"tomoai.public-research-tool-receipt/1","operation":op,"execution_authorized":false});
            match op {
                "search" => {
                    fixture["receipt"] = json!({"state":"search_leads","verified_http_successes":1,"candidates":[{"page_id":7,"title":"Example Gallery"}]})
                }
                "discover_authority" => fixture["state"] = json!("no_results"),
                "commons_images" | "openverse_images" => {
                    fixture["receipt"] =
                        json!({"state":"no_candidates","verified_http_successes":1,"leads":[]})
                }
                "source_links" => {
                    fixture["receipt"] =
                        json!({"state":"source_leads","verified_http_successes":1});
                    fixture["leads"] = json!([{"lead_id":1,"catalog_profile_hint":true},{"lead_id":2,"catalog_profile_hint":true}]);
                }
                "acquire" => {
                    let id = args["lead_id"].as_u64().unwrap();
                    fixture["lead_id"] = json!(id);
                    match id {
                        1 => {
                            fixture["receipt"] = json!({"state":"source_failed_or_unknown_no_replay","verified_http_successes":0,"http_status":302,"transport_exit_code":0,"transport_diagnostic":"http_non_success","response_media_type":"text/html"});
                            fixture["unconsumed_acquire_lead_ids"] = json!([2]);
                            fixture["remaining_acquire_attempts"] = json!(3);
                        }
                        2 => {
                            fixture["receipt"] = json!({"state":"source_bytes_acquired","verified_http_successes":1});
                            fixture["unconsumed_acquire_lead_ids"] = json!([]);
                            fixture["remaining_acquire_attempts"] = json!(2);
                        }
                        _ => panic!("unexpected fixture lead"),
                    }
                }
                _ => panic!("unexpected fixture operation {op}"),
            }
            return Ok(Some(json!({"jsonrpc":"2.0","id":v["id"],"result":{"isError":false,"structuredContent":fixture}}).to_string().into_bytes()));
        }
        if (28..=30).contains(&self.mode) {
            assert_ne!(v["params"]["name"], "tomoai_prepare_component_layout");
            if v["params"]["name"] == "tomoai_public_research" {
                let op = v["params"]["arguments"]["operation"].as_str().unwrap();
                let mut fixture = json!({"schema":"tomoai.public-research-tool-receipt/1",
                    "operation":op,"execution_authorized":false});
                if self.mode == 28 {
                    assert_eq!(op, "acquire");
                    fixture["receipt"] =
                        json!({"state":"source_bytes_acquired","verified_http_successes":1});
                } else if self.mode == 29 {
                    assert_eq!(op, "acquire_commons_image");
                    fixture["receipt"] =
                        json!({"state":"source_bytes_acquired","verified_http_successes":1});
                    fixture["local_image"] = json!({"state":"downloaded_and_decode_checked",
                        "source_id":"candidate","encoded_sha256":"a".repeat(64),"identity_verified":false,"provider_egress_authorized":false});
                } else {
                    assert_eq!(op, "fetch_catalog_record");
                    fixture["state"] = json!("official_record_retrieved");
                    fixture["official_registry_record"] =
                        json!({"scope":"property_singleton_candidate","identity_verified":false});
                }
                return Ok(Some(json!({"jsonrpc":"2.0","id":v["id"],"result":{"isError":false,"structuredContent":fixture}}).to_string().into_bytes()));
            }
        }
        self.stdin.write_all(frame).unwrap();
        self.stdin.write_all(b"\n").unwrap();
        self.stdin.flush().unwrap();
        if v.get("id").is_none() {
            return Ok(None);
        }
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        if v["method"] == "tools/list" {
            let response: Value = serde_json::from_str(&line).unwrap();
            self.catalog = Some(response["result"]["tools"].clone());
            if (28..=30).contains(&self.mode)
                || matches!(
                    self.mode,
                    38 | 47 | 48 | 49 | 50 | 51 | 52 | 53 | 84 | 85 | 86
                )
            {
                let mut response = response;
                response["result"]["tools"].as_array_mut().unwrap().push(json!({
                    "name":"tomoai_public_research","description":"Synthetic bounded receipt fixture","inputSchema":if matches!(self.mode,84|85|86) {tomoai_core::public_research_mcp::schema()} else {json!({"type":"object"})}
                }));
                return Ok(Some(response.to_string().into_bytes()));
            }
        }
        if (self.mode == 39 && v["params"]["name"] == "tomoai_prepare_component_layout")
            || (self.mode == 42 && v["params"]["name"] == "tomoai_prepare_parametric_building")
        {
            let mut response: Value = serde_json::from_str(&line).unwrap();
            response["result"]["structuredContent"]["fixture_tamper"] = json!(true);
            return Ok(Some(response.to_string().into_bytes()));
        }
        Ok(Some(line.into_bytes()))
    }
    fn allow_provider_payload(&mut self, _: &[u8]) -> bool {
        self.consent
    }
    fn infer(&mut self, exact: &[u8], _: Instant, _: usize) -> Result<Vec<u8>> {
        self.calls += 1;
        let turn: Value = serde_json::from_slice(exact).unwrap();
        if matches!(self.mode, 87 | 88) {
            assert_eq!(turn["task_time_limit_seconds"], 10800);
            assert_eq!(
                turn["remaining_decision_turns"],
                257 - usize::from(self.calls)
            );
            assert_eq!(
                turn["extended_planning_budget"]["reply_byte_limit"],
                4 * 1024 * 1024
            );
            assert_eq!(
                turn["extended_planning_budget"]["total_provider_byte_limit"],
                32 * 1024 * 1024
            );
            let args = generated_args(if self.calls == 32 {
                3000
            } else {
                i64::from(self.calls)
            });
            return Ok(json!({"type":"call","tool":"component_layout","arguments":args,"finish_if_prepared":true}).to_string().into_bytes());
        }
        if self.mode == 252 {
            assert_eq!(self.calls, 1);
            let mut a = generated_args(3000);
            a["building_key"] = json!("concept_station_with_a_long_identifier");
            a["materials"][0]["key"] = json!("stone_gray");
            a["prototypes"][0]["key"] = json!("entry_arch_long_prototype");
            a["prototypes"][0]["parts"][0]["key"] = json!("wall_left");
            a["prototypes"][0]["parts"][1]["key"] = json!("wall-left");
            a["prototypes"][0]["parts"][2]["key"] = json!("upper_long_opening_lintel_support");
            for p in a["prototypes"][0]["parts"].as_array_mut().unwrap() {
                p["material"] = json!("stone_gray");
            }
            for i in a["instances"].as_array_mut().unwrap() {
                i["prototype"] = json!("entry_arch_long_prototype");
                i["group"] = json!("entry_floor_group_long");
            }
            return Ok(json!({"type":"call","tool":"component_layout","arguments":a,"finish_if_prepared":true}).to_string().into_bytes());
        }
        if self.mode == 251 {
            assert_eq!(self.calls, 1);
            return Ok(json!({"type":"call","tool":"component_layout","arguments":pre_revision_storey_fixture(),"finish_if_prepared":true}).to_string().into_bytes());
        }
        if matches!(self.mode, 84 | 85 | 86) {
            assert_eq!(
                turn["remaining_provider_token_budget_including_reservations"],
                1_000_000u64 - (self.calls as u64 - 1) * 1000
            );
            if self.calls == 1 {
                assert_eq!(turn["reference_collection_remaining_decision_turns"], 16);
                assert_eq!(turn["modeling_decision_turns_reserved"], 11);
            }
            let d = match self.mode {
                84 => {
                    if self.calls == 1 {
                        json!({"type":"call","tool":"public_research","arguments":{"operation":"search"}})
                    } else {
                        json!({"type":"call","tool":"public_research","arguments":{"operation":"identity_media","page_id":7}})
                    }
                }
                85 => {
                    if self.calls <= 3 {
                        json!({"type":"call","tool":"public_research","arguments":{"operation":"acquire","lead_id":1}})
                    } else {
                        assert_eq!(self.calls, 4);
                        assert_eq!(turn["reference_collection_remaining_decision_turns"], 0);
                        assert!(turn["offers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|x| x["tool"] != "public_research"));
                        json!({"type":"call","tool":"component_layout","arguments":generated_args(3000),"finish_if_prepared":true})
                    }
                }
                86 => {
                    json!({"type":"call","tool":"public_research","arguments":{"operation":"commons_images_for_alias","page_id":self.calls,"language":"en"}})
                }
                _ => unreachable!(),
            };
            return Ok(d.to_string().into_bytes());
        }
        if matches!(self.mode, 82 | 83) {
            if self.calls == 1 {
                let rules = turn["builtinSkill"]["instructions"].as_str().unwrap();
                assert!(rules.contains("preliminary architectural design"));
                assert!(rules.contains("primary supports/main beams"));
                assert!(rules.contains("not painted strips"));
                return Ok(serde_json::to_vec(&json!({"type":"call","tool":"component_layout","arguments":if self.mode==82 { generated_args(3000) } else { scoped_heterogeneous_recipe() }})).unwrap());
            }
            let latest = turn["observations"].as_array().unwrap().last().unwrap();
            let review = &latest["observation"]["preliminary_design_review"];
            assert_eq!(review["schema"], "tomoai.preliminary-design-review/1");
            assert_eq!(review["state"], "advisory_compiled_inventory");
            assert_eq!(review["architectural_scope_completion_verified"], false);
            assert_eq!(review["visual_comparison_performed"], false);
            assert_eq!(review["execution_authorized"], false);
            if self.mode == 82 {
                assert_eq!(review["declared_world_role_counts"]["wall"], 6);
                assert_eq!(review["distinct_floor_bands_mm"], json!([]));
                assert_eq!(review["reused_direct_definition_count"], 1);
            } else {
                assert_eq!(review["declared_world_role_counts"]["floor"], 4);
                assert_eq!(
                    review["distinct_floor_bands_mm"],
                    json!([[0, 200], [3000, 3200]])
                );
                assert_eq!(review["declared_protected_void_count"], 4);
                assert_eq!(review["reused_direct_definition_count"], 2);
            }
            assert!(review["priorities"].as_array().unwrap().len() <= 3);
            return Ok(serde_json::to_vec(
                &json!({"type":"finish","receipt_id":latest["receipt_id"]}),
            )
            .unwrap());
        }
        if matches!(self.mode, 80 | 81) {
            if self.calls == 1 {
                return Ok(serde_json::to_vec(&json!({"type":"call","tool":"component_layout","arguments":large_repeated_entry_layout(),"finish_if_prepared":self.mode==81})).unwrap());
            }
            assert_eq!(
                self.mode, 80,
                "inline selected plan must not ask for extra model decision"
            );
            let latest = turn["observations"].as_array().unwrap().last().unwrap();
            let o = &latest["observation"];
            assert_eq!(o["state"], "layout_draft_prepared");
            assert_eq!(o["world_part_count"], 768);
            assert_eq!(o["sample"].as_array().unwrap().len(), 12);
            assert!(o.get("world_components").is_none());
            assert!(o.get("document_manifest_template").is_none());
            assert!(o.get("assembly_plan").is_none());
            assert!(serde_json::to_vec(o).unwrap().len() < 8192);
            return Ok(serde_json::to_vec(
                &json!({"type":"finish","receipt_id":latest["receipt_id"]}),
            )
            .unwrap());
        }
        if matches!(self.mode, 96 | 97) {
            assert_eq!(self.calls, 1);
            let offer = turn["offers"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["tool"] == "analytic_component_layout")
                .expect("proper analytic family offered for ordinary stair intent");
            let schema = serde_json::to_string(offer).unwrap();
            assert!(
                schema.contains("stair_plate_families") && schema.contains("simple_profile_prism")
            );
            assert!(serde_json::to_string(&turn)
                .unwrap()
                .contains("continuous_stair_plate/1"));
            let total = if self.mode == 96 { 2450 } else { 2500 };
            let arguments = json!({"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"stair-gallery","evidence":{"kind":"explicit_concept"},"materials":[{"key":"concrete","rgb":[165,170,175]},{"key":"finish","rgb":[219,195,158]}],"prototypes":[],"instances":[],"stair_plate_families":[{"family_id":"continuous_stair_plate/1","key":"stair-plate","total_rise_mm":total,"riser_counts":[7,7],"intermediate_rise_mm":0,"tread_depths_mm":[300,300],"clear_width_mm":1200,"platform_length_mm":1200,"slab_vertical_thickness_mm":180,"finish_thickness_mm":20,"structure_material":"concrete","finish_material":"finish","direction":"positive_y","source_basis_note":"Generic adjustable conceptual two-flight stair; no source measurement or certification.","occurrences":[{"key":"left-flight","group":"test-level","origin_mm":[0,0,0]},{"key":"right-flight","group":"test-level","origin_mm":[2200,0,0]}]}]});
            return Ok(serde_json::to_vec(&json!({"type":"call","tool":"analytic_component_layout","arguments":arguments,"finish_if_prepared":true})).unwrap());
        }
        if matches!(self.mode, 94 | 95) {
            assert_eq!(self.calls, 1);
            let offer = turn["offers"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["tool"] == "component_layout")
                .expect("ordinary component_layout offer");
            assert!(serde_json::to_string(offer)
                .unwrap()
                .contains("stair_families"));
            let frame = serde_json::to_string(&turn).unwrap();
            assert!(frame.contains("straight_solid_stair/1"));
            assert!(frame.contains("source-design discrepancy"));
            let total = if self.mode == 94 { 1050 } else { 1100 };
            let arguments = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"stair-gallery","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,175,170]}],"prototypes":[],"instances":[],"stair_families":[{"family_id":"straight_solid_stair/1","key":"straight-flight","total_rise_mm":total,"riser_count":6,"tread_depth_mm":300,"clear_width_mm":1200,"landing_depth_mm":1200,"landing_thickness_mm":200,"direction":"positive_y","material":"stone","source_basis_note":"Adjustable synthetic family; no measured drawing.","occurrences":[{"key":"left-flight","group":"test-level","origin_mm":[0,0,0]},{"key":"right-flight","group":"test-level","origin_mm":[2000,0,0]}]}]});
            return Ok(serde_json::to_vec(&json!({"type":"call","tool":"component_layout","arguments":arguments,"finish_if_prepared":true})).unwrap());
        }
        if matches!(self.mode, 77 | 78 | 79) {
            let offers = turn["offers"].as_array().unwrap();
            if self.mode == 78 {
                assert!(offers.iter().any(|x| x["tool"] == "component_layout"));
                assert!(offers.iter().all(|x| x["tool"] != "family_layout"));
                return Ok(
                    serde_json::to_vec(&json!({"type":"stop","reason":"need_user_choice"}))
                        .unwrap(),
                );
            }
            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0]["tool"], "family_layout");
            let mut args = json!({"schema":"tomoai.family-layout/1","building_key":"pair","materials":[{"key":"wall","rgb":[180,170,160]},{"key":"frame","rgb":[70,70,70]},{"key":"glass","rgb":[140,180,200]}],"families":[{"family_id":"fixed_rectangular_window/1","key":"fixed","wall_size_mm":[4000,240,3200],"opening_x_mm":1000,"sill_mm":800,"width_mm":1500,"height_mm":1200,"frame_width_mm":80,"frame_depth_mm":120,"glass_depth_mm":20,"wall_material":"wall","frame_material":"frame","glass_material":"glass","occurrences":[{"key":"first","group":"level-one","origin_mm":[0,0,0]},{"key":"second","group":"level-two","origin_mm":[4500,0,0]}]}]});
            if self.mode == 79 {
                if self.calls == 1 {
                    args["families"][0]["wall_size_mm"] = json!([2500, 240, 2000]);
                } else {
                    let rejected = turn["observations"].as_array().unwrap().last().unwrap();
                    let message = rejected["message"].as_str().unwrap();
                    assert!(
                        message.contains("wall_size_mm[0] > opening_x_mm+width_mm"),
                        "{message}"
                    );
                    assert!(
                        message.contains("wall_size_mm[2] > sill_mm+height_mm"),
                        "{message}"
                    );
                    assert_eq!(
                        rejected["previous_arguments"]["families"][0]["width_mm"],
                        1500
                    );
                }
            }
            return Ok(serde_json::to_vec(&json!({"type":"call","tool":"family_layout","arguments":args,"finish_if_prepared":true})).unwrap());
        }
        if self.mode == 51 {
            let decision = match self.calls {
                1 => {
                    json!({"type":"call","tool":"public_research","arguments":{"operation":"acquire_openverse_image","lead_id":1}})
                }
                2 => {
                    assert_eq!(
                        turn["visual_reference_scope"]["overall_view_available"],
                        false
                    );
                    assert_eq!(
                        turn["visual_reference_scope"]["optional_research_available"],
                        true
                    );
                    assert_eq!(
                        turn["admitted_visual_context"]["observation"]["view"],
                        "roof"
                    );
                    json!({"type":"call","tool":"public_research","arguments":{"operation":"acquire_openverse_image","lead_id":2}})
                }
                3 => {
                    assert_eq!(turn["visual_reference_scope"]["accepted_view_count"], 2);
                    assert_eq!(
                        turn["visual_reference_scope"]["overall_view_available"],
                        true
                    );
                    assert_eq!(
                        turn["admitted_visual_context"]["additional_views"][0]["observation"]
                            ["view"],
                        "roof"
                    );
                    json!({"type":"call","tool":"component_layout","arguments":generated_args(3000),"finish_if_prepared":true})
                }
                _ => panic!("unexpected extra view requirement"),
            };
            return Ok(decision.to_string().into_bytes());
        }
        if self.mode == 50 {
            let decision = match self.calls {
                1 => {
                    json!({"type":"call","tool":"public_research","arguments":{"operation":"browser_images_for_alias","page_id":7,"language":"fr"}})
                }
                2 => {
                    json!({"type":"call","tool":"public_research","arguments":{"operation":"acquire_openverse_image","lead_id":1}})
                }
                3 => {
                    assert_eq!(
                        turn["provisional_reference_scope"]["qualitative_visual_context_admitted"],
                        true
                    );
                    assert!(turn["offers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|o| o["tool"] != "public_research"));
                    json!({"type":"call","tool":"public_research","arguments":{"operation":"browser_images_for_alias","page_id":7,"language":"fr"}})
                }
                4 => {
                    json!({"type":"call","tool":"component_layout","arguments":generated_args(3000),"finish_if_prepared":true})
                }
                _ => panic!("unexpected test turn"),
            };
            return Ok(decision.to_string().into_bytes());
        }
        if matches!(self.mode, 49 | 53) {
            let decision = if self.calls == 1 {
                json!({"type":"call","tool":"public_research","arguments":{"operation":"acquire","lead_id":1}})
            } else {
                assert_eq!(
                    turn["provisional_reference_scope"]["public_text_context_retained"],
                    false
                );
                assert_eq!(
                    turn["provisional_reference_scope"]["qualitative_visual_context_admitted"],
                    true
                );
                assert!(turn["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|o| o["tool"] == "component_layout"));
                if self.mode == 53 {
                    assert!(turn["offers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|o| o["tool"] == "analytic_component_layout"));
                    json!({"type":"call","tool":"analytic_component_layout","arguments":profile_visual_fixture(),"finish_if_prepared":true})
                } else {
                    json!({"type":"call","tool":"component_layout","arguments":generated_args(3000),"finish_if_prepared":true})
                }
            };
            return Ok(decision.to_string().into_bytes());
        }
        if self.mode == 52 {
            assert_eq!(turn["original"], MULTIVIEW_PUBLIC_WISH);
            assert!(turn["offers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["tool"] == "public_research"));
            assert_eq!(
                turn["provisional_reference_scope"]["editable_concept_only"],
                true
            );
            assert_eq!(
                turn["provisional_reference_scope"]["public_text_context_retained"],
                false
            );
            return Ok(json!({"type":"stop","reason":"need_evidence"})
                .to_string()
                .into_bytes());
        }
        if self.mode == 48 {
            assert_eq!(turn["original"], PHOTO_FALLBACK_WISH);
            assert!(turn["offers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["tool"] == "public_research"));
            if self.research_sha.is_some() {
                assert_eq!(
                    turn["provisional_reference_scope"]["editable_concept_only"],
                    true
                );
                assert_eq!(
                    turn["provisional_reference_scope"]["public_text_context_retained"],
                    false
                );
            } else {
                assert!(turn["provisional_reference_scope"].is_null());
            }
            let decision = if self.calls == 1 {
                json!({"type":"call","tool":"public_research","arguments":{"operation":"acquire","lead_id":1}})
            } else {
                json!({"type":"stop","reason":"unsupported"})
            };
            return Ok(decision.to_string().into_bytes());
        }
        if self.mode == 47 {
            let args = match self.calls {
                1 => json!({"operation":"search"}),
                2 => json!({"operation":"discover_authority","provider":"unesco"}),
                3 => json!({"operation":"commons_images"}),
                4 => json!({"operation":"openverse_images"}),
                5 => json!({"operation":"source_links","page_id":7}),
                6 => json!({"operation":"acquire","lead_id":1}),
                7 => {
                    let o =
                        &turn["observations"].as_array().unwrap().last().unwrap()["observation"];
                    assert_eq!(o["http_status"], 302);
                    assert_eq!(o["unconsumed_acquire_lead_ids"], json!([2]));
                    return Ok(json!({"type":"stop","reason":"need_evidence"})
                        .to_string()
                        .into_bytes());
                }
                8 => {
                    assert_eq!(
                        turn["observations"].as_array().unwrap().last().unwrap()["status"],
                        "evidence_capability_available"
                    );
                    json!({"operation":"acquire","lead_id":2})
                }
                9 => {
                    return Ok(json!({"type":"stop","reason":"need_evidence"})
                        .to_string()
                        .into_bytes())
                }
                _ => panic!("unexpected additional provider turn"),
            };
            return Ok(
                json!({"type":"call","tool":"public_research","arguments":args})
                    .to_string()
                    .into_bytes(),
            );
        }
        if self.mode == 49 {
            let decision = if self.calls == 1 {
                let (_, compact) = tall_repeat_recipes();
                json!({"type":"call","tool":"component_layout","arguments":compact})
            } else {
                let o = turn["observations"].as_array().unwrap().last().unwrap();
                json!({"type":"finish","receipt_id":o["receipt_id"]})
            };
            return Ok(decision.to_string().into_bytes());
        }
        if matches!(self.mode, 43 | 44 | 45 | 46) {
            let d = if self.calls == 1 {
                assert!(turn["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v["tool"] == "component_layout"));
                json!({"type":"call","tool":"component_layout","arguments":if self.mode==44 {split_level_duplex_recipe()} else if self.mode==45 {compact_split_level_recipe()} else if self.mode==46 {nested_split_level_recipe()} else {scoped_heterogeneous_recipe()}})
            } else {
                let o = turn["observations"].as_array().unwrap().last().unwrap();
                assert_eq!(
                    o["observation"]["nominal_spatial_scope"]["all_group_spans_checked"],
                    true
                );
                if matches!(self.mode, 44 | 45 | 46) {
                    let l = &o["observation"]["nominal_spatial_scope"]["physical_levels"];
                    assert_eq!(l["material_counts"], json!([8, 8]));
                    assert_eq!(l["cross_level_material_count"], 4);
                    assert_eq!(l["cross_level_void_count"], 4);
                    assert!(l.get("material_level_ranges").is_none());
                }
                json!({"type":"finish","receipt_id":o["receipt_id"]})
            };
            return Ok(d.to_string().into_bytes());
        }
        if matches!(self.mode, 41 | 42) {
            let decision = if self.calls == 1 {
                assert!(turn["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|o| o["tool"] == "parametric_building"));
                json!({"type":"call","tool":"parametric_building","arguments":building_recipe()})
            } else {
                let obs = turn["observations"].as_array().unwrap().last().unwrap();
                json!({"type":"finish","receipt_id":obs["receipt_id"]})
            };
            return Ok(decision.to_string().into_bytes());
        }
        if (31..=40).contains(&self.mode) {
            let advert = turn["reply_contract"]["exactly_one_json_object"][0]
                .get("finish_if_prepared")
                .is_some();
            assert_eq!(advert, self.mode != 38);
            if self.mode == 36 {
                return Err(Fault::new(
                    ErrorCode::Unknown,
                    "synthetic unknown; no replay",
                ));
            }
            let v = if self.calls == 2 {
                if matches!(self.mode, 32 | 35 | 40) {
                    json!({"type":"finish","receipt_id":turn["observations"].as_array().unwrap().last().unwrap()["receipt_id"]})
                } else {
                    json!({"type":"stop","reason":"unsupported"})
                }
            } else {
                match self.mode {
                    32 => {
                        json!({"type":"call","tool":"component_layout","arguments":generated_args(3000)})
                    }
                    33 => {
                        json!({"type":"call","tool":"component_layout","arguments":generated_args(2750),"finish_if_prepared":true})
                    }
                    34 => {
                        json!({"type":"call","tool":"component_layout","arguments":generated_args(3000),"finish_if_prepared":true,"receipt_id":999})
                    }
                    35 => {
                        json!({"type":"call","tool":"analytic_component_layout","arguments":off_grid_analytic(),"finish_if_prepared":true})
                    }
                    38 => {
                        json!({"type":"call","tool":"public_research","arguments":{"operation":"search","query":"fixture"},"finish_if_prepared":true})
                    }
                    40 => {
                        json!({"type":"call","tool":"component_layout","arguments":generated_args(3000),"finish_if_prepared":false})
                    }
                    _ => {
                        json!({"type":"call","tool":"component_layout","arguments":generated_args(3000),"finish_if_prepared":true})
                    }
                }
            };
            return Ok(v.to_string().into_bytes());
        }
        if (25..=27).contains(&self.mode) {
            assert_eq!(turn["builtinSkill"]["projection"], "concept-decision/1");
            assert!(turn["offers"].as_array().unwrap().iter().all(|o| matches!(
                o["tool"].as_str(),
                Some("component_layout" | "analytic_component_layout")
            )));
            assert_eq!(
                turn["observations"][0]["binding"]["identity_verified"],
                false
            );
            let mut a = generated_args(3000);
            let decision = if self.calls == 2 {
                let id =
                    turn["observations"].as_array().unwrap().last().unwrap()["receipt_id"].clone();
                json!({"type":"finish","receipt_id":id})
            } else if self.mode == 26 {
                a["evidence"] = json!({"kind":"declared_photo","source_id":"candidate","sha256":"a".repeat(64)});
                json!({"type":"call","tool":"component_layout","arguments":a})
            } else if self.mode == 27 {
                json!({"type":"call","tool":"component_layout","arguments":a,
                    "reported_envelope":{"schema":"tomoai.bind-reported-envelope/1","ledger_sha256":"a".repeat(64),
                    "axis_convention":"length_x_width_y_height_z_nominal","fact_ids":[1,2,3]}})
            } else {
                json!({"type":"call","tool":"component_layout","arguments":a})
            };
            return Ok(decision.to_string().into_bytes());
        }
        if (28..=30).contains(&self.mode) {
            assert!(turn["offers"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["tool"] == "public_research"));
            let decision = if self.calls == 1 {
                let args = match self.mode {
                    28 => json!({"operation":"acquire","lead_id":1}),
                    29 => json!({"operation":"acquire_commons_image","page_id":7}),
                    _ => json!({"operation":"fetch_catalog_record","lead_id":1}),
                };
                json!({"type":"call","tool":"public_research","arguments":args})
            } else {
                json!({"type":"call","tool":"component_layout","arguments":generated_args(3000)})
            };
            return Ok(decision.to_string().into_bytes());
        }
        if matches!(self.mode, 4 | 5 | 12 | 13 | 14 | 15) {
            assert_eq!(turn["localRoute"], "concept_draft_intake");
            assert_eq!(
                turn["original"],
                "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。"
            );
            let offered = turn["offers"].as_array().unwrap();
            assert_eq!(offered.len(), 1);
            assert_eq!(offered[0]["tool"], "component_layout");
            assert_eq!(turn["builtinSkill"]["projection"], "concept-decision/1");
            assert!(turn["builtinSkill"]["instructions"].as_str().unwrap().contains(include_str!("../skills/reference-architecture-modeling/references/construction-relationships.md").trim()));
            if self.calls == 1 {
                let catalog = self.catalog.as_ref().unwrap().as_array().unwrap();
                let full_skill =
                    tomoai_core::reference_skill::load_skill(tomoai_core::reference_skill::ID)
                        .unwrap();
                assert_eq!(
                    turn["builtinSkill"]["sha256"],
                    full_skill["instruction_sha256"]
                );
                assert_eq!(offered.len(), 1);
                for offer in offered {
                    let t: PrepareTool = serde_json::from_value(offer["tool"].clone()).unwrap();
                    let actual = catalog.iter().find(|x| x["name"] == t.name()).unwrap();
                    assert_eq!(offer["inputSchema"], actual["inputSchema"]);
                    assert_eq!(offer["description"], actual["description"]);
                }
                // Reconstruct the prior full-skill frame with the same real catalog,
                // original request, observations and reply contract; no model call.
                let mut prior = turn.clone();
                prior["builtinSkill"] = json!({
                    "id":tomoai_core::reference_skill::ID,
                    "sha256":full_skill["instruction_sha256"],"instructions":full_skill["instructions"]});
                let baseline = serde_json::to_vec(&prior).unwrap().len();
                // The identical, deliberately uncompressed tool schemas are
                // not the skill projection's savings. Keep the absolute full
                // frame reduction and measure the actual projected skill alone.
                let skill_baseline = serde_json::to_vec(&prior["builtinSkill"]).unwrap().len();
                let skill_compact = serde_json::to_vec(&turn["builtinSkill"]).unwrap().len();
                assert!(exact.len() < baseline);
                assert!(skill_compact * 100 < skill_baseline * 60,
                    "compact skill {skill_compact} vs baseline {skill_baseline}; full frame {} vs {baseline}",exact.len());
                self.concept_measurement = Some((baseline, exact.len()));
            }
            if self.mode == 14 && self.calls == 2 {
                return Err(Fault::new(
                    ErrorCode::Unknown,
                    "synthetic unknown after valid receipt",
                ));
            }
            if self.mode == 13 {
                if self.calls == 1 {
                    let mut args = generated_args(2750);
                    // Unknown field makes a genuinely invalid typed tool request;
                    // marker stays only in the rejected provider arguments.
                    args["unrecognized_fixture_field"] = json!("FIXTURE_REJECTED_ONLY".repeat(200));
                    return Ok(serde_json::to_vec(
                        &json!({"type":"call","tool":"component_layout","arguments":args}),
                    )
                    .unwrap());
                }
                if self.calls == 2 {
                    let old = &turn["observations"].as_array().unwrap().last().unwrap()
                        ["previous_arguments"];
                    assert_eq!(old["truncated"], true);
                    use sha2::{Digest, Sha256};
                    let mut rejected = generated_args(2750);
                    rejected["unrecognized_fixture_field"] =
                        json!("FIXTURE_REJECTED_ONLY".repeat(200));
                    let expected = Sha256::digest(serde_json::to_vec(&rejected).unwrap())
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>();
                    assert_eq!(old["sha256"], expected);
                    assert!(!std::str::from_utf8(exact)
                        .unwrap()
                        .contains("FIXTURE_REJECTED_ONLY"));
                    return Ok(serde_json::to_vec(&json!({"type":"call","tool":"component_layout","arguments":generated_args(3000)})).unwrap());
                }
            }
            if self.mode == 5 {
                return Ok(serde_json::to_vec(&json!({"type":"call","tool":"reference_plan","arguments":{"schema":"tomoai.reference-plan/1","prompt":turn["original"]}})).unwrap());
            }
            let answer = if self.calls == 1 {
                let mut a = generated_args(3000);
                if self.mode == 12 || self.mode == 15 {
                    let leaf = |i: &str, p: &str| json!({"instance":i,"part":p,"repeat_index":0});
                    let mut anchors = Vec::new();
                    let mut relations = Vec::new();
                    for i in ["a", "b"] {
                        for p in ["left", "right"] {
                            anchors.push(leaf(i, p));
                            relations.push(json!({"kind":"vertical_bearing","support":leaf(i,p),"supported":leaf(i,"lintel")}));
                        }
                    }
                    a["support_graph"] = json!({"schema":"tomoai.component-support-graph/1","anchors":anchors,"relations":relations});
                    if self.mode == 15 {
                        a["instances"][1]["origin_mm"] = json!([3000, 0, 0]);
                        a["support_graph"]["schema"] = json!("tomoai.component-support-graph/2");
                        a["support_graph"]["lateral_contacts"] = json!([
                            {"axis":"x","a":leaf("a","right"),"b":leaf("b","left")},
                            {"axis":"x","a":leaf("a","lintel"),"b":leaf("b","lintel")}
                        ]);
                    }
                }
                json!({"type":"call","tool":"component_layout","arguments":a})
            } else {
                let observation = turn["observations"].as_array().unwrap().last().unwrap();
                if self.mode == 12 || self.mode == 15 {
                    let s = &observation["observation"]["declared_support"];
                    assert_eq!(s["state"], "declared_nominal_geometry_checked");
                    assert_eq!(s["relation_count"], 4);
                    assert_eq!(s["anchor_count"], 4);
                    assert_eq!(s["raw_geometry_verified"], false);
                    if self.mode == 15 {
                        assert_eq!(s["lateral_contact_count"], 2);
                    } else {
                        assert!(s.get("lateral_contact_count").is_none());
                    }
                } else {
                    assert!(observation["observation"].get("declared_support").is_none());
                }
                json!({"type":"finish","receipt_id":observation["receipt_id"]})
            };
            return Ok(serde_json::to_vec(&answer).unwrap());
        }
        assert!(turn["original"].as_str().unwrap().contains("火车站"));
        if self.mode == 3 {
            let v = if self.calls == 1 {
                json!({"type":"call","tool":"parametric_wall_blueprint","arguments":{"schema":"tomoai.parametric-wall-blueprint/1","name":"station-walls","thickness_controls":[{"key":"outer","value_mm":240,"min_mm":100,"max_mm":400}],"walls":[{"key":"north","start_mm":[0,0],"end_mm":[6000,0],"base_mm":0,"height_mm":3000,"thickness_key":"outer","levels_mm":[0,3300]}]}})
            } else {
                let obs = turn["observations"].as_array().unwrap().last().unwrap();
                assert_eq!(obs["observation"]["wall_count"], 1);
                json!({"type":"finish","receipt_id":obs["receipt_id"]})
            };
            return Ok(serde_json::to_vec(&v).unwrap());
        }
        assert!(turn["offers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["tool"] == "component_layout"));
        if self.mode == 1 {
            return Ok(br#"{"type":"finish","receipt_id":777}"#.to_vec());
        }
        if self.mode == 2 {
            return Err(Fault::new(
                ErrorCode::Unknown,
                "simulated unknown provider outcome",
            ));
        }
        let v = match self.calls {
            1 => json!({"type":"call","tool":"component_layout","arguments":generated_args(2750)}),
            2 => {
                assert!(turn["observations"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("overlap"));
                json!({"type":"call","tool":"component_layout","arguments":generated_args(3000)})
            }
            _ => {
                let obs = turn["observations"].as_array().unwrap().last().unwrap();
                assert_eq!(obs["observation"]["world_part_count"], 6);
                json!({"type":"finish","receipt_id":obs["receipt_id"]})
            }
        };
        Ok(serde_json::to_vec(&v).unwrap())
    }
}
const NAMED_STRICT: &str = "上网搜寻公开资料，根据参考照片重建里斯本罗西奥火车站建筑模型";
const NAMED_SOFT: &str = "查公开资料，把里斯本罗西奥火车站做成可编辑的建筑模型，先看大致外观。";
const PROMPT: &str = "请做一个可编辑的概念模型。设计一个虚构火车站入口，便于调整。";
fn fixture_sha(s: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[test]
fn bound_named_assumption_compiles_in_real_mcp_without_research_or_photo() {
    let mut host = Harness::new(true, 25);
    host.assumption_sha = Some(fixture_sha(NAMED_SOFT));
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut host, NAMED_SOFT, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("host-authorized assumption did not prepare");
    };
    let out = j.local_result(receipt_id).unwrap();
    assert_eq!(out["evidence"]["state"], "explicit_concept");
    assert_eq!(out["native_document_written"], false);
    assert_eq!(out["execution_authorized"], false);
    assert!(j
        .events
        .iter()
        .any(|e| e["event"] == "host_admitted_assumption_preview"
            && e["binding"]["source_material_used"] == false));
    assert_eq!(host.calls, 2);
    assert_eq!(j.mcp_tool_attempts, 3);
}
#[test]
fn stale_grant_hard_goal_and_forged_source_arguments_fail_closed() {
    for (prompt, grant) in [
        (NAMED_SOFT, None),
        (NAMED_SOFT, Some(fixture_sha(NAMED_STRICT))),
        (NAMED_STRICT, Some(fixture_sha(NAMED_STRICT))),
    ] {
        let mut h = Harness::new(true, 25);
        h.assumption_sha = grant;
        let mut j = Journal::default();
        assert!(matches!(
            run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).unwrap(),
            End::Stopped {
                reason: tomoai_core::agent_loop::StopReason::NeedEvidence
            }
        ));
        assert_eq!(h.calls, 0);
    }
    let photo = format!("{NAMED_SOFT}以实体照片为准。");
    let mut h = Harness::new(true, 25);
    h.assumption_sha = Some(fixture_sha(&photo));
    let mut j = Journal::default();
    assert!(matches!(
        run_loop(&mut h, &photo, &PrepareTool::ALL, &mut j).unwrap(),
        End::Stopped {
            reason: tomoai_core::agent_loop::StopReason::NeedEvidence
        }
    ));
    assert_eq!(h.calls, 0);
    for mode in [26, 27] {
        let mut h = Harness::new(true, mode);
        h.assumption_sha = Some(fixture_sha(NAMED_SOFT));
        let mut j = Journal::default();
        assert!(run_loop(&mut h, NAMED_SOFT, &PrepareTool::ALL, &mut j).is_err());
        assert_eq!(h.calls, 1);
        assert_eq!(j.mcp_tool_attempts, 2); // ask and skill, never component MCP
    }
}
#[test]
fn optional_complementary_view_then_real_mcp_build_preserves_both_observations() {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(ACTUAL_LONG_VISUAL_WISH.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut h = Harness::new(true, 51);
    h.research_sha = Some(digest);
    let mut j = Journal::default();
    let result = run_loop(
        &mut h,
        ACTUAL_LONG_VISUAL_WISH,
        &PrepareTool::WITH_PUBLIC_RESEARCH,
        &mut j,
    )
    .unwrap();
    let End::PreparedDraft { receipt_id } = result else {
        panic!("expected actual local concept plan");
    };
    assert!(j.is_researched_prepared(receipt_id));
    assert_eq!(j.provider_attempts, 3);
}
#[test]
fn consumed_local_research_then_actual_long_visual_wish_switches_to_real_mcp_build() {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(ACTUAL_LONG_VISUAL_WISH.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut h = Harness::new(true, 50);
    h.research_sha = Some(digest);
    let mut j = Journal::default();
    let result = run_loop(
        &mut h,
        ACTUAL_LONG_VISUAL_WISH,
        &PrepareTool::WITH_PUBLIC_RESEARCH,
        &mut j,
    )
    .unwrap();
    let End::PreparedDraft { receipt_id } = result else {
        panic!("expected actual local concept plan");
    };
    assert!(j.is_researched_prepared(receipt_id));
    assert!(j
        .events
        .iter()
        .any(|e| e["event"] == "redundant_research_not_dispatched"));
    assert_eq!(j.provider_attempts, 4);
}
#[test]
fn current_host_visual_only_admits_real_mcp_editable_concept() {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(PHOTO_FALLBACK_WISH.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut h = Harness::new(true, 49);
    h.research_sha = Some(digest);
    let mut j = Journal::default();
    let result = run_loop(
        &mut h,
        PHOTO_FALLBACK_WISH,
        &PrepareTool::WITH_PUBLIC_RESEARCH,
        &mut j,
    )
    .unwrap();
    let End::PreparedDraft { receipt_id } = result else {
        panic!(
            "expected actual local compiler concept draft: {:?}",
            serde_json::to_value(result).unwrap()
        );
    };
    assert!(j.is_researched_prepared(receipt_id));
    assert_eq!(j.provider_attempts, 2);
    assert!(j.local_result(receipt_id).is_some());
}
#[test]
fn named_photo_fallback_keeps_actual_mcp_research_only_until_source_pinned() {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(PHOTO_FALLBACK_WISH.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    for grant in [false, true] {
        let mut h = Harness::new(true, 48);
        if grant {
            h.research_sha = Some(digest.clone());
        }
        let mut j = Journal::default();
        let outcome = run_loop(
            &mut h,
            PHOTO_FALLBACK_WISH,
            &PrepareTool::WITH_PUBLIC_RESEARCH,
            &mut j,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(outcome).unwrap(),
            json!({"state":"stopped","reason":"unsupported"})
        );
        assert_eq!(j.provider_attempts, 2);
        assert_eq!(j.mcp_tool_attempts, 3);
    }
}

#[test]
fn ordinary_download_decode_and_one_registry_do_not_bind_named_identity() {
    for mode in [28, 29, 30] {
        let mut h = Harness::new(true, mode);
        let mut j = Journal::default();
        assert!(matches!(
            run_loop(
                &mut h,
                NAMED_STRICT,
                &PrepareTool::WITH_PUBLIC_RESEARCH,
                &mut j
            )
            .unwrap(),
            End::Stopped {
                reason: tomoai_core::agent_loop::StopReason::NeedEvidence
            }
        ));
        assert_eq!(h.calls, 3);
        assert_eq!(j.mcp_tool_attempts, 3); // ask, skill, synthetic research receipt
    }
}
#[test]
fn simulated_provider_corrects_real_mcp_collision_and_cannot_claim_native() {
    let mut h = Harness::new(true, 0);
    let mut j = Journal::default();
    match run_loop(&mut h, PROMPT, &[PrepareTool::ComponentLayout], &mut j).unwrap() {
        End::PreparedDraft { receipt_id } => {
            let a = j.local_result(receipt_id).unwrap();
            assert_eq!(a["assembly_plan"]["component_count"], 3);
            assert_eq!(a["native_document_written"], false);
            assert_eq!(a["execution_authorized"], false);
        }
        _ => panic!("not prepared"),
    };
    assert_eq!(j.provider_attempts, 3);
    assert_eq!(h.calls, 3);
    assert_eq!(j.mcp_tool_attempts, 4);
}
#[test]
fn denial_forged_finish_and_unknown_provider_never_write() {
    let mut h = Harness::new(false, 0);
    let mut j = Journal::default();
    assert!(matches!(
        run_loop(&mut h, PROMPT, &[PrepareTool::ComponentLayout], &mut j).unwrap(),
        End::ProviderNotAuthorized
    ));
    assert_eq!(h.calls, 0);
    for mode in [1, 2] {
        let mut h = Harness::new(true, mode);
        let mut j = Journal::default();
        assert!(run_loop(&mut h, PROMPT, &[PrepareTool::ComponentLayout], &mut j).is_err());
        assert_eq!(h.calls, 1);
        assert_eq!(j.mcp_tool_attempts, 2);
    }
}

#[test]
fn product_cli_without_configured_provider_never_attempts_network() {
    // Deliberately nonexistent absolute curl path; it must never be touched.
    let carrier = std::env::temp_dir().join("no-tomoai-provider-carrier");
    let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(["agent-plan", "--model", "test-fixture", "--curl"])
        .arg(carrier)
        .args(["--curl-sha256", &"0".repeat(64), "--allow-public-text"])
        .env_remove("TOMOAI_OPENAI_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(PROMPT.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["outcome"]["state"], "provider_not_authorized");
    assert_eq!(v["provider_configured"], false);
    assert_eq!(v["provider_attempts"], 0);
    assert_eq!(v["provider_http_receipts"], json!([]));
    assert_eq!(v["execution_authorized"], false);
}

#[test]
fn large_compiled_layout_through_real_mcp_retains_full_plan_and_compact_observation() {
    let args = large_repeated_entry_layout();
    let direct = tomoai_core::component_layout::prepare_component_layout(
        &serde_json::to_vec(&args).unwrap(),
    )
    .unwrap();
    let bytes = serde_json::to_vec(&direct).unwrap();
    assert!(
        bytes.len() > 128 * 1024,
        "former limit witness: {}",
        bytes.len()
    );
    assert!(bytes.len() < 2 * 1024 * 1024);
    assert_eq!(direct["world_components"].as_array().unwrap().len(), 768);
    let prompt = "做一个可编辑的概念模型：重复使用的入口构件排列，明确采用可调概念假设。";
    for mode in [80, 81] {
        let mut h = Harness::new(true, mode);
        let mut journal = Journal::default();
        let End::PreparedDraft { receipt_id } = run_loop(
            &mut h,
            prompt,
            &[PrepareTool::ComponentLayout],
            &mut journal,
        )
        .unwrap() else {
            panic!("large valid plan should be selected")
        };
        assert_eq!(journal.local_result(receipt_id).unwrap(), &direct);
        assert_eq!(journal.mcp_tool_attempts, 3); // ask + skill + one actual component-layout call
        assert_eq!(
            journal
                .events
                .iter()
                .filter(|e| e["event"] == "mcp_tool_receipt" && e["tool"] == "component_layout")
                .count(),
            1
        );
        assert_eq!(journal.provider_attempts, if mode == 80 { 2 } else { 1 });
        assert!(!journal
            .events
            .iter()
            .any(|e| e["event"] == "correction_requested"));
    }
    println!(
        "real MCP full plan bytes={} definitions=8 placements=96 world_parts=768",
        bytes.len()
    );
}

#[test]
#[ignore = "actual pinned local TOMO3D; simulated inference only"]
fn large_compiled_layout_same_receipt_executes_actual_native() {
    use sha2::{Digest, Sha256};
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_TEST_NATIVE_CLI").unwrap())
        .canonicalize()
        .unwrap();
    let pin = Sha256::digest(std::fs::read(&native).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let root = std::env::temp_dir().join(format!(
        "tomoai-large-layout-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut h = Harness::new(true, 81);
    let mut journal = Journal::default();
    let prompt = "做一个可编辑的概念模型：重复使用的入口构件排列，明确采用可调概念假设。";
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut h,
        prompt,
        &[PrepareTool::ComponentLayout],
        &mut journal,
    )
    .unwrap() else {
        panic!("large native selected receipt")
    };
    let result = journal
        .execute_prepared_isolated(receipt_id, &native, &pin, &root)
        .unwrap();
    assert_eq!(result["state"], "isolated_native_document_verified");
    assert_eq!(result["actual_occurrence_bounds_checked"], 768);
    assert_eq!(result["protected_voids_checked"], 96);
    assert_eq!(result["native_document"]["native_definition_count"], 1);
    assert_eq!(result["native_document"]["native_instance_count"], 96);
    assert_eq!(result["project_write_authorized"], false);
    assert!(root.join("document/master.checkpoint.json").is_file());
    println!(
        "actual native 768 occurrences,96 reusable placements, output {}",
        root.display()
    );
}
/// Explicit external native product gate. Run with the real compiled TOMO3D
/// binary. The model side remains a simulated provider, never an E2E claim.
#[test]
#[ignore = "requires a pinned native TOMO3D executable; run explicitly"]
fn same_agent_receipt_executes_one_new_isolated_native_document() {
    use sha2::{Digest, Sha256};
    let native = std::path::PathBuf::from(
        std::env::var("TOMOAI_TEST_NATIVE_CLI").expect("native path required"),
    );
    let pin = Sha256::digest(std::fs::read(&native).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect::<String>();
    let root = std::env::temp_dir().join(format!(
        "tomoai-agent-native-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut h = Harness::new(true, 0);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, PROMPT, &[PrepareTool::ComponentLayout], &mut j).unwrap()
    else {
        panic!("not prepared")
    };
    let out = j
        .execute_prepared_isolated(receipt_id, &native, &pin, &root)
        .unwrap();
    assert_eq!(out["state"], "isolated_native_document_verified");
    assert_eq!(out["actual_occurrence_bounds_checked"], 6);
    assert_eq!(out["protected_voids_checked"], 2);
    assert_eq!(out["native_document"]["native_definition_count"], 1);
    assert_eq!(out["native_document"]["native_instance_count"], 2);
    assert_eq!(out["native_document"]["native_group_count"], 1);
    assert_eq!(
        out["native_document"]["source_body_archives_byte_identical"],
        3
    );
    assert_eq!(out["project_write_authorized"], false);
    assert!(root.join("document/master.checkpoint.json").is_file());
    let second = root.with_extension("second");
    assert!(
        j.execute_prepared_isolated(receipt_id, &native, &pin, &second)
            .is_err()
            && !second.exists()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires a pinned native TOMO3D executable; run explicitly"]
fn same_agent_wall_receipt_bakes_editable_blueprint_and_native_walls() {
    use sha2::{Digest, Sha256};
    let native =
        std::path::PathBuf::from(std::env::var("TOMOAI_TEST_NATIVE_CLI").expect("native path"));
    let pin = Sha256::digest(std::fs::read(&native).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect::<String>();
    let out = std::env::temp_dir().join(format!(
        "tomoai-agent-wall-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut h = Harness::new(true, 3);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut h,
        PROMPT,
        &[PrepareTool::ParametricWallBlueprint],
        &mut j,
    )
    .unwrap() else {
        panic!("not prepared")
    };
    let r = j
        .execute_prepared_isolated(receipt_id, &native, &pin, &out)
        .unwrap();
    assert_eq!(r["state"], "native_wall_blueprint_verified");
    assert_eq!(r["verified_wall_count"], 2);
    assert_eq!(r["live_associative_document_update_implemented"], false);
    assert_eq!(r["binding"]["receipt_id"], receipt_id);
    assert!(
        out.join("editable.blueprint.json").is_file()
            && out.join("master.checkpoint.json").is_file()
    );
    std::fs::remove_dir_all(out).unwrap();
}

#[test]
fn new_concept_route_offers_only_draft_tools_and_rejects_hidden_reference() {
    let prompt = "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。";
    let mut h = Harness::new(true, 4);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("concept draft not prepared")
    };
    assert_eq!(
        j.local_result(receipt_id).unwrap()["native_document_written"],
        false
    );
    assert_eq!(j.mcp_tool_attempts, 3); // ask + built-in skill + component layout
    assert_eq!(j.provider_attempts, 2);
    let (before, after) = h.concept_measurement.unwrap();
    println!("first concept decision bytes: prior={before}, actual={after}");
    let mut h = Harness::new(true, 5);
    let mut j = Journal::default();
    assert!(run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).is_err());
    assert_eq!(
        j.mcp_tool_attempts, 2,
        "unadvertised reference tool must not reach MCP"
    );
}

#[test]
fn strict_offline_concept_never_invokes_remote_provider_or_draft() {
    let mut h = Harness::new(true, 4);
    let mut j = Journal::default();
    let prompt = "请做一个可编辑的概念模型。禁止联网。";
    let e = run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).unwrap();
    assert!(matches!(e, End::LocalOnly));
    assert_eq!(h.calls, 0);
    assert_eq!(j.provider_attempts, 0);
    assert_eq!(j.mcp_tool_attempts, 1); // ask only
}

#[test]
fn native_support_declaration_stays_nominal_in_real_mcp_agent_observation() {
    let prompt = "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。";
    let mut h = Harness::new(true, 12);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("not prepared")
    };
    let r = j.local_result(receipt_id).unwrap();
    assert_eq!(r["declared_support"]["raw_geometry_verified"], false);
    assert_eq!(r["execution_authorized"], false);
    assert_eq!(j.provider_attempts, 2);
}

#[test]
fn bounded_concept_revision_and_unknown_receipt_do_not_authorize_execution() {
    let input = "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。";
    let mut h = Harness::new(true, 13);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, input, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("not prepared")
    };
    assert_eq!(j.provider_attempts, 3);
    assert_eq!(
        j.local_result(receipt_id).unwrap()["execution_authorized"],
        false
    );
    let mut h = Harness::new(true, 14);
    let mut j = Journal::default();
    assert_eq!(
        run_loop(&mut h, input, &PrepareTool::ALL, &mut j)
            .err()
            .expect("unknown must stop")
            .code,
        ErrorCode::Unknown
    );
    assert_eq!(j.provider_attempts, 2);
    assert_eq!(j.mcp_tool_attempts, 3);
    let id = j
        .events
        .iter()
        .rev()
        .find(|e| e["event"] == "mcp_tool_receipt")
        .and_then(|e| e["receipt_id"].as_u64())
        .unwrap() as u32;
    assert!(j.local_result(id).is_some());
    let nonexistent = std::env::temp_dir().join("never-executed-fixture-path");
    let out = std::env::temp_dir().join("never-executed-fixture-output");
    assert_eq!(
        j.execute_prepared_isolated(id, &nonexistent, &"0".repeat(64), &out)
            .unwrap_err()
            .code,
        ErrorCode::WriteNotAuthorized
    );
}

#[test]
fn declared_lateral_contacts_are_not_bearing_in_actual_agent_mcp_observation() {
    let prompt = "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。";
    let mut h = Harness::new(true, 15);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("not prepared")
    };
    let r = j.local_result(receipt_id).unwrap();
    let support = &r["declared_support"];
    assert_eq!(support["schema"], "tomoai.component-support-graph/2");
    assert_eq!(support["relations"].as_array().unwrap().len(), 4);
    assert_eq!(support["lateral_contacts"].as_array().unwrap().len(), 2);
    assert_eq!(support["raw_geometry_verified"], false);
    assert_eq!(r["execution_authorized"], false);
    assert_eq!(j.provider_attempts, 2);
}

#[test]
#[ignore = "requires pinned actual TOMO3D; provider is simulated, not architectural fidelity"]
fn named_assumption_selected_receipt_writes_only_isolated_native_concept() {
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };
    let native = PathBuf::from(std::env::var("TOMOAI_TEST_NATIVE_CLI").unwrap())
        .canonicalize()
        .unwrap();
    use sha2::{Digest, Sha256};
    let pin = Sha256::digest(std::fs::read(&native).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect::<String>();
    let root = std::env::temp_dir().join(format!(
        "tomoai-named-assumption-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut h = Harness::new(true, 25);
    h.assumption_sha = Some(fixture_sha(NAMED_SOFT));
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, NAMED_SOFT, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("missing permitted concept receipt")
    };
    let proof = j
        .execute_prepared_isolated(receipt_id, &native, &pin, &root)
        .unwrap();
    assert_eq!(proof["state"], "isolated_native_document_verified");
    let s = &proof["binding"]["source_evidence"];
    assert_eq!(s["state"], "isolated_assumption_preview");
    assert_eq!(s["original_prompt_sha256"], fixture_sha(NAMED_SOFT));
    for key in [
        "named_reconstruction_completed",
        "identity_verified",
        "measurement_verified",
        "source_material_used",
        "asset_egress_authorized",
        "project_write_authorized",
    ] {
        assert_eq!(s[key], false, "{key}");
    }
    let cp = std::fs::read(root.join("document/master.checkpoint.json")).unwrap();
    let actual = Sha256::digest(cp)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect::<String>();
    assert_eq!(proof["native_document"]["native_checkpoint_sha256"], actual);
    assert_eq!(proof["project_write_authorized"], false);
    let persisted: Value =
        serde_json::from_slice(&std::fs::read(root.join("agent-draft-result.json")).unwrap())
            .unwrap();
    assert_eq!(persisted["binding"]["source_evidence"], *s);
    assert!(j
        .execute_prepared_isolated(receipt_id, &native, &pin, &root.with_extension("forbidden"))
        .is_err());
    std::fs::remove_dir_all(root).unwrap();
}

fn off_grid_analytic() -> Value {
    json!({"schema":"tomoai.component-layout/2","units":"mm","destination":"new_isolated_checkpoint","building_key":"unit-test-disk","evidence":{"kind":"explicit_concept"},
    "materials":[{"key":"stone","rgb":[100,110,120]}],"prototypes":[{"key":"p","local_min_mm":[-500,-500,0],"extent_mm":[1000,1000,500],"parts":[{"key":"part","role":"wall","material":"stone","basis":"explicit_concept_assumption","photo_region_note":"fixture not observed","shape":{"kind":"disk_prism","center_mm":[0,0],"base_mm":0,"height_mm":500,"radius_mm":250},"repeats":[]}],"protected_voids":[]}],"instances":[{"key":"one","prototype":"p","group":"floor","origin_mm":[1,0,0]}]})
}
fn inline_selected(j: &Journal) -> bool {
    j.events
        .iter()
        .any(|e| e["event"] == "same_call_prepared_receipt_selected")
}
#[test]
fn inline_selected_concept_is_same_real_mcp_receipt_as_legacy_and_false_flag() {
    let prompt = "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。";
    let mut results = Vec::new();
    for mode in [31, 32, 40] {
        let mut h = Harness::new(true, mode);
        let mut j = Journal::default();
        let End::PreparedDraft { receipt_id } =
            run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).unwrap()
        else {
            panic!("not prepared")
        };
        assert_eq!(h.calls, if mode == 31 { 1 } else { 2 });
        assert_eq!(j.mcp_tool_attempts, 3);
        assert_eq!(inline_selected(&j), mode == 31);
        assert!(j
            .events
            .iter()
            .any(|e| e["event"] == "mcp_tool_receipt" && e["receipt_id"] == receipt_id));
        let r = j.local_result(receipt_id).unwrap().clone();
        assert_eq!(r["execution_authorized"], false);
        results.push(r);
    }
    assert_eq!(results[0], results[1]);
    assert_eq!(results[1], results[2]);
    let mut h = Harness::new(true, 37);
    h.assumption_sha = Some(fixture_sha(NAMED_SOFT));
    let mut j = Journal::default();
    assert!(matches!(
        run_loop(&mut h, NAMED_SOFT, &PrepareTool::ALL, &mut j).unwrap(),
        End::PreparedDraft { .. }
    ));
    assert!(inline_selected(&j));
    assert_eq!(h.calls, 1);
    assert!(j
        .events
        .iter()
        .any(|e| e["event"] == "host_admitted_assumption_preview"
            && e["binding"]["named_reconstruction_completed"] == false));
}

#[test]
fn inline_flag_does_not_select_refused_tampered_unknown_or_unsupported_receipts() {
    let prompt = "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。";
    for mode in [33, 34, 35, 36, 39] {
        let mut h = Harness::new(true, mode);
        let mut j = Journal::default();
        let chosen_prompt = if mode == 35 {
            "请做一个可编辑的概念模型。设计圆环墙和圆柱，中心保持透空，不用查网络资料。"
        } else {
            prompt
        };
        let r = run_loop(&mut h, chosen_prompt, &PrepareTool::ALL, &mut j);
        assert!(!matches!(r, Ok(End::PreparedDraft { .. })), "mode {mode}");
        assert!(!inline_selected(&j), "mode {mode}");
        if mode == 36 || mode == 39 {
            assert_eq!(r.err().unwrap().code, ErrorCode::Unknown);
            assert_eq!(h.calls, 1);
        }
        if mode == 35 {
            let id = j
                .events
                .iter()
                .find(|e| e["event"] == "mcp_tool_receipt")
                .and_then(|e| e["receipt_id"].as_u64())
                .unwrap() as u32;
            assert!(j.local_result(id).is_some());
            let path = std::env::temp_dir().join("unselected-inline-fixture");
            assert_eq!(
                j.execute_prepared_isolated(id, &path, &"0".repeat(64), &path)
                    .unwrap_err()
                    .code,
                ErrorCode::WriteNotAuthorized
            );
        }
    }
    let mut h = Harness::new(true, 38);
    let mut j = Journal::default();
    assert!(run_loop(
        &mut h,
        NAMED_STRICT,
        &PrepareTool::WITH_PUBLIC_RESEARCH,
        &mut j
    )
    .is_err());
    assert!(!inline_selected(&j));
    assert_eq!(j.mcp_tool_attempts, 2);
}

#[test]
#[ignore = "requires pinned actual TOMO3D; simulated provider 1-vs-2 decision contrast"]
fn inline_and_legacy_selected_plans_create_identical_native_checkpoint() {
    use sha2::{Digest, Sha256};
    let native = std::path::PathBuf::from(std::env::var("TOMOAI_TEST_NATIVE_CLI").unwrap())
        .canonicalize()
        .unwrap();
    let pin = Sha256::digest(std::fs::read(&native).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let root = std::env::temp_dir().join(format!(
        "tomoai-inline-native-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let prompt = "请做一个可编辑的概念模型。一个小型活动室，便于我继续调整，不用查网络资料。";
    let mut native_bytes = Vec::new();
    for mode in [31, 32] {
        let mut h = Harness::new(true, mode);
        let mut j = Journal::default();
        let End::PreparedDraft { receipt_id } =
            run_loop(&mut h, prompt, &PrepareTool::ALL, &mut j).unwrap()
        else {
            panic!("missing selected receipt")
        };
        let path = root.join(mode.to_string());
        let result = j
            .execute_prepared_isolated(receipt_id, &native, &pin, &path)
            .unwrap();
        assert_eq!(result["state"], "isolated_native_document_verified");
        assert_eq!(result["project_write_authorized"], false);
        assert_eq!(h.calls, if mode == 31 { 1 } else { 2 });
        native_bytes.push(std::fs::read(path.join("document/master.checkpoint.json")).unwrap());
        assert!(j
            .execute_prepared_isolated(receipt_id, &native, &pin, &root.join("forbidden"))
            .is_err());
        assert!(!root.join("forbidden").exists());
    }
    assert_eq!(native_bytes[0], native_bytes[1]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn real_mcp_local_cad_intake_is_local_only_and_requires_a_matching_host() {
    let cad = "我给你一份CAD，帮我把这套CAD建模建出来。";
    let receipt = json!({"schema":"tomoai.cad-wall-isolated-execution/1",
        "state":"cold_exact_three_piece_verified","project_write_authorized":false,
        "existing_project_written":false});
    let mut h = Harness::new(true, 0);
    h.local_cad = Some((fixture_sha(cad), receipt.clone()));
    let mut j = Journal::default();
    let End::LocalCadDraft { receipt: observed } =
        run_loop(&mut h, cad, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("trusted mocked CAD hook was not reached");
    };
    assert_eq!(observed, receipt);
    assert_eq!(
        (
            h.calls,
            h.local_cad_calls,
            j.provider_attempts,
            j.mcp_tool_attempts
        ),
        (0, 1, 0, 1)
    );
    assert!(j
        .events
        .iter()
        .any(|e| e["event"] == "local_cad_isolated_draft_verified"
            && e["provider_payload_created"] == false));
    assert!(h.local_cad.is_none());
    let mut j = Journal::default();
    let mut h = Harness::new(true, 0);
    assert!(matches!(
        run_loop(&mut h, cad, &PrepareTool::ALL, &mut j).unwrap(),
        End::Stopped {
            reason: tomoai_core::agent_loop::StopReason::NeedEvidence
        }
    ));
    assert_eq!((h.calls, h.local_cad_calls, j.provider_attempts), (0, 1, 0));
    let mut j = Journal::default();
    let mut h = Harness::new(true, 0);
    h.local_cad = Some((fixture_sha("another prompt"), receipt.clone()));
    assert_eq!(
        run_loop(&mut h, cad, &PrepareTool::ALL, &mut j)
            .err()
            .unwrap()
            .code,
        ErrorCode::Stale
    );
    assert_eq!((h.calls, h.local_cad_calls, j.provider_attempts), (0, 1, 0));
    let noncad = "请做一个可编辑的概念模型。禁止联网。";
    let mut j = Journal::default();
    let mut h = Harness::new(true, 0);
    h.local_cad = Some((fixture_sha(noncad), receipt));
    assert!(matches!(
        run_loop(&mut h, noncad, &PrepareTool::ALL, &mut j).unwrap(),
        End::LocalOnly
    ));
    assert_eq!((h.calls, h.local_cad_calls, j.provider_attempts), (0, 0, 0));
}

fn building_recipe() -> Value {
    json!({"schema":"tomoai.parametric-building/2","joint_policy":"shared_party_wall","slab_policy":"single_per_floor","building_key":"generic","basis":"explicit_concept_assumption","unit_centerline_mm":[4000,5000],"wall_thickness_mm":240,"max_wall_thickness_mm":400,"wall_height_mm":2750,"slab_mm":250,"roof_mm":250,"unit_stations_mm":[0,4000],"floors":[[0,1],[1,0]],"variants":[{"opening_x_mm":1250,"opening_width_mm":1250,"opening_sill_mm":0,"opening_height_mm":2000,"rgb":[160,50,70]},{"opening_x_mm":1000,"opening_width_mm":1750,"opening_sill_mm":500,"opening_height_mm":1750,"rgb":[60,90,180]}],"frame_stations_mm":[125,4000,7750],"frame_height_mm":3000,"post_mm":250,"beam_height_mm":250,"deck_mm":250})
}
const BUILDING_PROMPT: &str = "请做一个可编辑的概念模型。两层住宅，架空底层、重复单元、两种开洞，便于我继续调整，不用查网络资料。明确使用 parametric_building/2 共享墙住宅参数模板。";
#[test]
fn selected_building_receipt_cannot_replay_failed_output() {
    let mut h = Harness::new(true, 41);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, BUILDING_PROMPT, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("no selected building")
    };
    assert_eq!(
        j.local_result(receipt_id),
        Some(
            &tomoai_core::parametric_building::prepare(
                &serde_json::to_vec(&building_recipe()).unwrap()
            )
            .unwrap()
        )
    );
    let root = std::env::temp_dir().join(format!(
        "tomoai-building-replay-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let existing = root.join("existing");
    std::fs::create_dir(&existing).unwrap();
    std::fs::write(existing.join("sentinel"), b"untouched").unwrap();
    let dummy = root.join("unavailable-native");
    let first = j
        .execute_prepared_isolated(receipt_id, &dummy, &"0".repeat(64), &existing)
        .unwrap_err();
    assert_eq!(first.code, ErrorCode::InvalidIntent);
    assert_eq!(
        first.message,
        "new absolute output and pinned native CLI required"
    );
    assert_eq!(
        std::fs::read(existing.join("sentinel")).unwrap(),
        b"untouched"
    );
    assert_eq!(std::fs::read_dir(&existing).unwrap().count(), 1);
    let fresh = root.join("fresh");
    let second = j
        .execute_prepared_isolated(receipt_id, &dummy, &"0".repeat(64), &fresh)
        .unwrap_err();
    assert_eq!(second.code, ErrorCode::WriteNotAuthorized);
    assert!(!fresh.exists());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore = "explicit local pinned native binary and new isolated output required"]
fn selected_building_journal_receipt_executes_native_once() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_AGENT_OUT").unwrap());
    assert!(native.is_absolute() && out.is_absolute() && !out.exists());
    let mut h = Harness::new(true, 41);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, BUILDING_PROMPT, &PrepareTool::ALL, &mut j).unwrap()
    else {
        panic!("no selected receipt")
    };
    let result = j
        .execute_prepared_isolated(receipt_id, &native, &pin, &out)
        .unwrap();
    assert_eq!(result["state"], "isolated_native_document_verified");
    assert_eq!(result["planning_origin"], "selected_agent_receipt");
    assert_eq!(result["journal_binding"]["receipt_id"], receipt_id);
    assert_eq!(result["journal_binding"]["tool"], "parametric_building");
    assert_eq!(
        result["journal_binding"]["original_prompt_sha256"],
        fixture_sha(BUILDING_PROMPT)
    );
    assert_eq!(result["model_calls"], Value::Null);
    assert_eq!(result["native_executor_provider_calls"], 0);
    assert_eq!(result["project_write_authorized"], false);
    assert_eq!(
        result["native_result"]["actual_occurrence_bounds_checked"],
        37
    );
    assert_eq!(result["native_result"]["protected_voids_checked"], 8);
    let bytes = std::fs::read(out.join("result.json")).unwrap();
    let cp = out.join("native/document/master.checkpoint.json");
    let frozen = std::fs::read(&cp).unwrap();
    assert!(j
        .execute_prepared_isolated(receipt_id, &native, &pin, &out)
        .is_err());
    assert_eq!(std::fs::read(out.join("result.json")).unwrap(), bytes);
    assert_eq!(std::fs::read(&cp).unwrap(), frozen);
}

#[test]
fn tampered_building_receipt_never_selects() {
    let mut h = Harness::new(true, 42);
    let mut j = Journal::default();
    assert!(run_loop(&mut h, BUILDING_PROMPT, &PrepareTool::ALL, &mut j).is_err());
    assert_eq!(h.calls, 1);
}

fn scoped_heterogeneous_recipe() -> Value {
    let part = |key: &str, role: &str, mat: &str, origin: [i64; 3], size: [i64; 3]| json!({"key":key,"role":role,"material":mat,"rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Unmeasured generic concept"});
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"mixed-unit","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[190,180,160]},{"key":"blue","rgb":[70,90,180]}],"prototypes":[{"key":"a","extent_mm":[2000,1600,3000],"parts":[part("slab","floor","stone",[0,0,0],[2000,1600,200]),part("back","wall","stone",[0,1500,200],[2000,100,2800])],"protected_voids":[{"origin_mm":[100,100,200],"size_mm":[1800,1400,2800]}]},{"key":"b","extent_mm":[3000,1600,3000],"parts":[part("slab","floor","stone",[0,0,0],[3000,1600,200]),part("back","wall","blue",[0,1500,200],[3000,100,2800])],"protected_voids":[{"origin_mm":[100,100,200],"size_mm":[2800,1400,2800]}]}],"instances":[{"key":"low-a","prototype":"a","group":"floor-0","origin_mm":[0,0,0]},{"key":"low-b","prototype":"b","group":"floor-0","origin_mm":[2000,0,0]},{"key":"up-a","prototype":"a","group":"floor-1","origin_mm":[0,0,3000]},{"key":"up-b","prototype":"b","group":"floor-1","origin_mm":[2000,0,3000]}],"spatial_scope":{"basis":"explicit_concept_assumption","coverage":"whole_nominal_envelope","envelope_mm":{"origin_mm":[0,0,0],"size_mm":[5000,1600,6000]},"exclusive_private_voids":[{"instance":"low-a","void_index":0},{"instance":"low-b","void_index":0},{"instance":"up-a","void_index":0},{"instance":"up-b","void_index":0}],"group_z_spans":[{"key":"floor-0","z_mm":[0,3000]},{"key":"floor-1","z_mm":[3000,6000]}]}})
}
fn select_scoped_heterogeneous_agent_plan() -> (Journal, u32) {
    let mut h = Harness::new(true, 43);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut h,
        "请做一个可编辑的概念模型。两层具有两种宽度的单元，保持楼层和不同颜色。",
        &[PrepareTool::ComponentLayout],
        &mut j,
    )
    .unwrap() else {
        panic!("scope receipt absent")
    };
    assert_eq!(h.calls, 2);
    (j, receipt_id)
}
#[test]
fn simulated_agent_selects_heterogeneous_spatial_scope_through_mcp() {
    let (_, receipt_id) = select_scoped_heterogeneous_agent_plan();
    assert!(receipt_id > 0);
}
#[test]
#[ignore = "requires pinned actual local native CLI; simulation decisions only"]
fn actual_scoped_heterogeneous_agent_plan_keeps_two_reusable_blocks() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_SCOPED_LAYOUT_OUT").unwrap());
    let (mut j, receipt_id) = select_scoped_heterogeneous_agent_plan();
    let r = j
        .execute_prepared_isolated(receipt_id, &native, &pin, &out)
        .unwrap();
    assert_eq!(r["state"], "isolated_native_document_verified");
    assert_eq!(
        r["preliminary_design_review"]["state"],
        "advisory_after_native_readback"
    );
    assert_eq!(
        r["preliminary_design_review"]["actual_native_occurrence_bounds_checked"],
        8
    );
    assert_eq!(
        r["preliminary_design_review"]["actual_protected_voids_checked"],
        4
    );
    assert_eq!(
        r["preliminary_design_review"]["native_graph_verified"],
        true
    );
    assert_eq!(
        r["preliminary_design_review"]["visual_comparison_performed"],
        false
    );
    assert_eq!(
        r["preliminary_design_review"]["architectural_scope_completion_verified"],
        false
    );
    assert_eq!(r["actual_occurrence_bounds_checked"], 8);
    assert_eq!(r["protected_voids_checked"], 4);
    assert_eq!(r["native_document"]["native_definition_count"], 2);
    assert_eq!(r["native_document"]["native_instance_count"], 4);
    assert_eq!(r["native_document"]["native_group_count"], 2);
    assert_eq!(
        r["native_document"]["source_body_archives_byte_identical"],
        4
    );
    assert_eq!(r["native_document"]["persisted_material_bindings"], 4);
    assert_eq!(r["native_document"]["native_material_count"], 2);
    assert_eq!(r["native_document"]["native_graph_verified"], true);
    assert_eq!(r["project_write_authorized"], false);
    assert_eq!(
        r["nominal_spatial_scope"]["exclusive_private_voids"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        r["nominal_spatial_scope"]["group_z_spans"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(r["nominal_spatial_scope"]["all_group_spans_checked"], true);
    assert_eq!(
        r["nominal_spatial_scope"]["private_cross_instance_pairs_checked"],
        6
    );
    assert_eq!(
        r["nominal_spatial_scope"]["actual_world_exact_private_occupancy_verified"],
        false
    );
    let forbidden = out.with_extension("forbidden");
    assert!(!forbidden.exists());
    let cp = out.join("document/master.checkpoint.json");
    let original = std::fs::read(&cp).unwrap();
    assert!(j
        .execute_prepared_isolated(receipt_id, &native, &pin, &forbidden)
        .is_err());
    assert!(!forbidden.exists());
    assert_eq!(std::fs::read(cp).unwrap(), original);
}

fn split_level_duplex_recipe() -> Value {
    let part = |key: &str, role: &str, mat: &str, origin: [i64; 3], size: [i64; 3]| json!({"key":key,"role":role,"material":mat,"rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic split level concept"});
    let proto = |key: &str, w: i64, mat: &str| json!({"key":key,"extent_mm":[w,1600,6000],"parts":[part("base","floor","stone",[0,0,0],[w,1600,200]),part("mezz","floor","stone",[0,0,3000],[w/2,1500,200]),part("back","wall",mat,[0,1500,200],[w,100,5800])],"protected_voids":[{"origin_mm":[w/2,100,200],"size_mm":[w/2-100,1400,5800]},{"origin_mm":[100,100,200],"size_mm":[w/2-100,1400,2800]},{"origin_mm":[100,100,3200],"size_mm":[w/2-100,1400,2800]}]});
    let rows = [
        ("unit-a0", "a", "zone-0", 0),
        ("unit-b0", "b", "zone-0", 2000),
        ("unit-a1", "a", "zone-1", 5000),
        ("unit-b1", "b", "zone-1", 7000),
    ];
    let instances=rows.iter().map(|(key,prototype,group,x)|json!({"key":key,"prototype":prototype,"group":group,"origin_mm":[*x,0,0]})).collect::<Vec<_>>();
    let private = rows
        .iter()
        .flat_map(|(id, _, _, _)| (0..3).map(move |i| json!({"instance":id,"void_index":i})))
        .collect::<Vec<_>>();
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"split-level","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[190,180,160]},{"key":"blue","rgb":[70,90,180]}],"prototypes":[proto("a",2000,"stone"),proto("b",3000,"blue")],"instances":instances,"spatial_scope":{"basis":"explicit_concept_assumption","coverage":"whole_nominal_envelope","envelope_mm":{"origin_mm":[0,0,0],"size_mm":[10000,1600,6000]},"exclusive_private_voids":private,"group_z_spans":[{"key":"zone-0","z_mm":[0,6000]},{"key":"zone-1","z_mm":[0,6000]}],"physical_levels":[0,3000,6000]}})
}
fn select_split_level_agent_plan_for_mode(mode: u8) -> (Journal, u32) {
    let mut h = Harness::new(true, mode);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut h,
        "做一个可编辑的概念模型。两种复式单元，保留局部夹层与双层通高空间。",
        &[PrepareTool::ComponentLayout],
        &mut j,
    )
    .unwrap() else {
        panic!("split-level receipt absent")
    };
    assert_eq!(h.calls, 2);
    (j, receipt_id)
}
fn select_split_level_agent_plan() -> (Journal, u32) {
    select_split_level_agent_plan_for_mode(44)
}
fn compact_split_level_recipe() -> Value {
    let mut r = split_level_duplex_recipe();
    r["instances"] = json!([]);
    r["instance_patterns"] = json!([
 {"key_prefix":"unit-a","prototype":"a","group_key":"zone-","group_mode":"indexed","origin_mm":[0,0,0],"axis":0,"count":2,"pitch_mm":5000},
 {"key_prefix":"unit-b","prototype":"b","group_key":"zone-","group_mode":"indexed","origin_mm":[2000,0,0],"axis":0,"count":2,"pitch_mm":5000}]);
    r
}
#[test]
fn actual_mcp_agent_scope_summarizes_split_levels_without_claiming_rebinding() {
    let (_, id) = select_split_level_agent_plan();
    assert!(id > 0);
}
#[test]
#[ignore = "requires pinned local native; synthetic Agent only"]
fn actual_native_split_level_instances_keep_original_cross_level_groups() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_SPLIT_LAYOUT_OUT").unwrap());
    let (mut j, id) = select_split_level_agent_plan();
    let r = j
        .execute_prepared_isolated(id, &native, &pin, &out)
        .unwrap();
    assert_eq!(r["actual_occurrence_bounds_checked"], 12);
    assert_eq!(r["protected_voids_checked"], 12);
    assert_eq!(r["native_document"]["native_definition_count"], 2);
    assert_eq!(r["native_document"]["native_instance_count"], 4);
    assert_eq!(r["native_document"]["native_group_count"], 2);
    assert_eq!(r["native_document"]["native_graph_verified"], true);
    assert_eq!(
        r["native_document"]["source_body_archives_byte_identical"],
        6
    );
    assert_eq!(r["native_document"]["persisted_material_bindings"], 6);
    assert_eq!(r["native_document"]["native_material_count"], 2);
    assert_eq!(
        r["nominal_spatial_scope"]["private_cross_instance_pairs_checked"],
        54
    );
    let l = &r["nominal_spatial_scope"]["physical_levels"];
    assert_eq!(l["material_counts"], json!([8, 8]));
    assert_eq!(l["protected_void_counts"], json!([8, 8]));
    assert_eq!(l["cross_level_material_count"], 4);
    assert_eq!(l["cross_level_void_count"], 4);
    assert_eq!(l["material_level_ranges"].as_array().unwrap().len(), 12);
    assert_eq!(
        l["floor_bottom_boundaries"],
        json!([
            [1, 0],
            [2, 1],
            [4, 0],
            [5, 1],
            [7, 0],
            [8, 1],
            [10, 0],
            [11, 1]
        ])
    );
    assert_eq!(l["floor_top_boundaries"], json!([]));
    assert_eq!(l["single_rect_full_envelope_xy_top_boundaries"], json!([]));
    assert!(l["instances"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["levels"] == json!([0, 1])));
    assert_eq!(l["native_group_rebinding_performed"], false);
    assert_eq!(r["project_write_authorized"], false);
}

#[test]
fn actual_mcp_compact_pattern_is_identical_to_explicit_receipt() {
    let (old, id1) = select_split_level_agent_plan_for_mode(44);
    let (new, id2) = select_split_level_agent_plan_for_mode(45);
    assert_eq!(
        old.local_result(id1).unwrap(),
        new.local_result(id2).unwrap()
    );
}
fn tall_repeat_recipes() -> (Value, Value) {
    let mut expanded = split_level_duplex_recipe();
    let mut rows = vec![];
    let mut groups = vec![];
    let mut private = vec![];
    for i in 0..16 {
        let z = 6000 * i;
        let group = format!("zone-{i}");
        groups.push(json!({"key":group,"z_mm":[z,z+6000]}));
        for (k, x) in [("a", 0), ("b", 2000)] {
            let key = format!("unit-{k}{i}");
            rows.push(json!({"key":key,"prototype":k,"group":group,"origin_mm":[x,0,z]}));
            for idx in 0..3 {
                private.push(json!({"instance":key,"void_index":idx}));
            }
        }
    }
    expanded["instances"] = json!(rows);
    expanded["spatial_scope"]["group_z_spans"] = json!(groups);
    expanded["spatial_scope"]["exclusive_private_voids"] = json!(private);
    expanded["spatial_scope"]["envelope_mm"]["size_mm"] = json!([5000, 1600, 96000]);
    expanded["spatial_scope"]["physical_levels"] =
        json!((0..=32).map(|z| z * 3000).collect::<Vec<_>>());
    let mut compact = expanded.clone();
    compact["instances"] = json!([]);
    compact["instance_patterns"] = json!([
 {"key_prefix":"unit-a","prototype":"a","group_key":"zone-","group_mode":"indexed","origin_mm":[0,0,0],"axis":2,"count":16,"pitch_mm":6000},
 {"key_prefix":"unit-b","prototype":"b","group_key":"zone-","group_mode":"indexed","origin_mm":[2000,0,0],"axis":2,"count":16,"pitch_mm":6000}]);
    (expanded, compact)
}
#[test]
fn actual_mcp_32_occurrence_pattern_is_byte_equal_with_bounded_rejections() {
    let (explicit, compact) = tall_repeat_recipes();
    let mut h = Harness::new(false, 0);
    let deadline = Instant::now() + std::time::Duration::from_secs(20);
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"pattern-test","version":"1"}}});
    assert!(h
        .mcp(&serde_json::to_vec(&init).unwrap(), deadline)
        .unwrap()
        .is_some());
    let notice = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    assert!(h
        .mcp(&serde_json::to_vec(&notice).unwrap(), deadline)
        .unwrap()
        .is_none());
    let mut call = |args: &Value, id: u32| {
        let frame = json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"tomoai_prepare_component_layout","arguments":args}});
        let raw = h
            .mcp(&serde_json::to_vec(&frame).unwrap(), deadline)
            .unwrap()
            .unwrap();
        let v: Value = serde_json::from_slice(&raw).unwrap();
        v["result"].clone()
    };
    let a = call(&explicit, 2);
    let b = call(&compact, 3);
    assert_eq!(a["isError"], false, "{a}");
    assert_eq!(b["isError"], false, "{b}");
    assert_eq!(a["structuredContent"], b["structuredContent"]);
    assert_eq!(
        serde_json::to_vec(&a["structuredContent"]).unwrap(),
        serde_json::to_vec(&b["structuredContent"]).unwrap()
    );
    assert_eq!(
        a["structuredContent"]["world_components"]
            .as_array()
            .unwrap()
            .len(),
        96
    );
    let scope = &a["structuredContent"]["spatial_scope_receipt"];
    assert_eq!(scope["world_protected_void_count"], 96);
    assert_eq!(scope["private_cross_instance_pairs_checked"], 4464);
    assert_eq!(
        scope["physical_levels"]["material_counts"],
        json!(vec![4; 32])
    );
    let e = serde_json::to_vec(&explicit).unwrap().len();
    let c = serde_json::to_vec(&compact).unwrap().len();
    assert!(c < e);
    println!("actual 32 instance args bytes explicit={e} compact={c}; no model calls");
    let small = compact_split_level_recipe();
    let mut bads = vec![];
    let mut dup = small.clone();
    dup["instances"] =
        json!([{"key":"unit-a0","prototype":"a","group":"zone-0","origin_mm":[0,0,0]}]);
    bads.push(dup);
    for (key, v) in [
        ("count", json!(1)),
        ("count", json!(33)),
        ("axis", json!(3)),
        ("pitch_mm", json!(i64::MAX)),
        ("pitch_mm", json!(1)),
        ("prototype", json!("not-a")),
        ("group_mode", json!("unknown")),
        ("key_prefix", json!("1234567890123456")),
    ] {
        let mut x = small.clone();
        x["instance_patterns"][0][key] = v;
        bads.push(x);
    }
    let mut endpoint = small.clone();
    endpoint["instance_patterns"][0]["origin_mm"] = json!([1000000000, 0, 0]);
    endpoint["instance_patterns"][0]["pitch_mm"] = json!(1);
    bads.push(endpoint);
    let mut conflict = small.clone();
    conflict["instance_patterns"][1]["key_prefix"] = json!("unit-a");
    bads.push(conflict);
    let mut null = small.clone();
    null["instance_patterns"] = Value::Null;
    bads.push(null);
    let mut empty = small.clone();
    empty["instance_patterns"] = json!([]);
    bads.push(empty);
    let mut cap = small.clone();
    cap["instance_patterns"]=json!((0..4).map(|i|json!({"key_prefix":format!("p{i}-"),"prototype":"a","group_key":"zone","group_mode":"fixed","origin_mm":[0,0,0],"axis":0,"count":32,"pitch_mm":5000})).collect::<Vec<_>>());
    cap["instances"] = json!([{"key":"proof","prototype":"a","group":"zone","origin_mm":[0,0,0]}]);
    bads.push(cap);
    for (i, x) in bads.iter().enumerate() {
        let r = call(x, 4 + i as u32);
        assert_eq!(r["isError"], true, "case {i}: {r}");
        assert!(r["structuredContent"].get("assembly_plan").is_none());
    }
}
#[test]
#[ignore = "requires pinned native local CLI and fresh output; synthetic Agent, actual closed BRep and graph"]
fn actual_tall_compact_patterns_preserve_floor_groups_and_unit_blocks() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_TALL_PATTERN_OUT").unwrap());
    let (mut j, id) = select_split_level_agent_plan_for_mode(49);
    let r = j
        .execute_prepared_isolated(id, &native, &pin, &out)
        .unwrap();
    assert_eq!(r["actual_occurrence_bounds_checked"], 96);
    assert_eq!(r["protected_voids_checked"], 96);
    assert_eq!(r["native_document"]["native_definition_count"], 2);
    assert_eq!(r["native_document"]["native_instance_count"], 32);
    assert_eq!(r["native_document"]["native_group_count"], 16);
    assert_eq!(r["native_document"]["native_graph_verified"], true);
    assert_eq!(
        r["native_document"]["source_body_archives_byte_identical"],
        6
    );
    assert_eq!(r["native_document"]["persisted_material_bindings"], 6);
}
#[test]
#[ignore = "requires pinned native local CLI and fresh parent directory; synthetic Agent"]
fn actual_compact_explicit_split_level_native_checkpoints_are_byte_identical() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("TOMOAI_PATTERN_WITNESS_OUT").unwrap());
    std::fs::create_dir(&root).unwrap();
    let (mut a, id1) = select_split_level_agent_plan_for_mode(44);
    let (mut b, id2) = select_split_level_agent_plan_for_mode(45);
    let x = root.join("explicit");
    let y = root.join("compact");
    let ra = a.execute_prepared_isolated(id1, &native, &pin, &x).unwrap();
    let rb = b.execute_prepared_isolated(id2, &native, &pin, &y).unwrap();
    assert_eq!(ra["candidate_sha256"], rb["candidate_sha256"]);
    assert_eq!(ra["binding"]["plan_sha256"], rb["binding"]["plan_sha256"]);
    assert_ne!(
        ra["binding"]["arguments_sha256"],
        rb["binding"]["arguments_sha256"]
    );
    for f in [
        "geometry/master.checkpoint.json",
        "document/master.checkpoint.json",
        "document/document-plan.json",
    ] {
        assert_eq!(
            std::fs::read(x.join(f)).unwrap(),
            std::fs::read(y.join(f)).unwrap(),
            "{f}"
        );
    }
    assert_eq!(ra["nominal_spatial_scope"], rb["nominal_spatial_scope"]);
}

fn nested_split_level_recipe() -> Value {
    let mut r = compact_split_level_recipe();
    r["module_repeat"] =
        json!({"key":"pair","root_key_prefix":"pair-","slot_patterns":["unit-a","unit-b"]});
    r
}
#[test]
fn actual_mcp_nested_module_derives_paths_without_expanding_model_indices() {
    let (a, i) = select_split_level_agent_plan_for_mode(45);
    let (b, j) = select_split_level_agent_plan_for_mode(46);
    let x = a.local_result(i).unwrap();
    let y = b.local_result(j).unwrap();
    for k in [
        "assembly_plan",
        "world_components",
        "world_protected_voids",
        "spatial_scope_receipt",
        "evidence",
    ] {
        assert_eq!(x[k], y[k], "{k}");
    }
    let d = &y["document_manifest_template"];
    assert_eq!(d["schema"], "tomoai.reference-document-assembly/2");
    assert_eq!(
        d["module"],
        json!({"key":"pair","slots":["unit-a","unit-b"],"roots":[{"key":"pair-0","group":"zone-0","translation_mm":[0,0,0],"flat_instances":["unit-a0","unit-b0"]},{"key":"pair-1","group":"zone-1","translation_mm":[5000,0,0],"flat_instances":["unit-a1","unit-b1"]}]})
    );
    assert_eq!(y["actual_geometry_generated"], false);
    assert_eq!(y["execution_authorized"], false);
    let mut h = Harness::new(false, 0);
    let deadline = Instant::now() + std::time::Duration::from_secs(20);
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"nested-gate","version":"1"}}});
    h.mcp(&serde_json::to_vec(&init).unwrap(), deadline)
        .unwrap()
        .unwrap();
    let note = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    h.mcp(&serde_json::to_vec(&note).unwrap(), deadline)
        .unwrap();
    let good = nested_split_level_recipe();
    let mut bads = vec![];
    for v in [
        json!(["unit-a", "unit-a"]),
        json!(["unit-a"]),
        json!(["unit-a", "unknown"]),
    ] {
        let mut q = good.clone();
        q["module_repeat"]["slot_patterns"] = v;
        bads.push(q);
    }
    for (k, v) in [
        ("group_mode", json!("fixed")),
        ("axis", json!(2)),
        ("count", json!(3)),
        ("pitch_mm", json!(5001)),
        ("group_key", json!("other-")),
    ] {
        let mut q = good.clone();
        q["instance_patterns"][1][k] = v;
        bads.push(q);
    }
    let mut q = good.clone();
    q["module_repeat"]["root_key_prefix"] = json!("unit-a");
    bads.push(q);
    let mut q = good.clone();
    q["module_repeat"] = Value::Null;
    bads.push(q);
    for (i, q) in bads.iter().enumerate() {
        let f = json!({"jsonrpc":"2.0","id":2+i,"method":"tools/call","params":{"name":"tomoai_prepare_component_layout","arguments":q}});
        let raw = h
            .mcp(&serde_json::to_vec(&f).unwrap(), deadline)
            .unwrap()
            .unwrap();
        let v: Value = serde_json::from_slice(&raw).unwrap();
        assert_eq!(v["result"]["isError"], true, "{v}");
        assert!(v["result"]["structuredContent"]
            .get("assembly_plan")
            .is_none());
    }
}
#[test]
#[ignore = "requires actual pinned native executable, synthetic Agent decisions only"]
fn actual_nested_module_native_occurrence_paths_and_source_archives() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_NESTED_LAYOUT_OUT").unwrap());
    assert!(!out.exists());
    let (mut j, id) = select_split_level_agent_plan_for_mode(46);
    let r = j
        .execute_prepared_isolated(id, &native, &pin, &out)
        .unwrap();
    let n = &r["native_document"];
    for (k, v) in [
        ("native_definition_count", 3),
        ("native_instance_count", 4),
        ("native_root_instance_count", 2),
        ("native_nested_slot_count", 2),
        ("native_group_count", 2),
        ("source_body_archives_byte_identical", 6),
        ("persisted_material_bindings", 6),
        ("native_material_count", 2),
        ("expanded_leaf_count", 12),
    ] {
        assert_eq!(n[k], v, "{k}");
    }
    assert_eq!(n["native_graph_verified"], true);
    assert_eq!(n["native_occurrence_query_verified"], true);
    assert_eq!(n["native_nested_query_evidence"]["actual_cold_queries"], 2);
    assert_eq!(n["native_nested_query_evidence"]["leaves_verified"], 12);
    assert_eq!(n["visual_appearance_verified"], false);
    assert_eq!(n["render_supported"], false);
    assert_eq!(r["project_write_authorized"], false);
    assert_eq!(
        std::fs::read(out.join("geometry/master.checkpoint.json")).unwrap(),
        std::fs::read(out.join("document/source.checkpoint.json")).unwrap()
    );
    let result: Value = serde_json::from_slice(
        &std::fs::read(out.join("document/master.checkpoint.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(result["revision"], 19);
    for i in 0..2 {
        let v: Value = serde_json::from_slice(
            &std::fs::read(
                out.join("document")
                    .join(format!("occurrence-{i:03}.stdout.json")),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(v["leaves"].as_array().unwrap().len(), 6);
        assert_eq!(v["inspection_only"], true);
    }
}

#[test]
fn ordinary_concept_cannot_drop_explicit_field_measurement_or_no_assumption_requirement() {
    let soft =
        "把蓝河市立图书馆做成可编辑建筑模型。请做一个可编辑的概念模型。允许使用可调概念假设。";
    let mut h = Harness::new(true, 32);
    let mut j = Journal::default();
    assert!(matches!(
        run_loop(&mut h, soft, &PrepareTool::ALL, &mut j).unwrap(),
        End::PreparedDraft { .. }
    ));
    assert_eq!(h.calls, 2);
    assert_eq!(j.mcp_tool_attempts, 3);
    for suffix in ["不需要现场丈量。", "No field measurements required."] {
        let mut h = Harness::new(true, 32);
        let mut j = Journal::default();
        assert!(
            matches!(
                run_loop(
                    &mut h,
                    &format!("{soft}{suffix}"),
                    &PrepareTool::ALL,
                    &mut j
                )
                .unwrap(),
                End::PreparedDraft { .. }
            ),
            "{suffix}"
        );
        assert_eq!(h.calls, 2);
    }
    for suffix in [
        "尺寸必须以现场丈量数据为准。",
        "不需要现场丈量，但尺寸必须以现场丈量数据为准。",
        "不允许任何假设。",
        "假设不被允许。",
        "No assumptions permitted.",
    ] {
        let input = format!("{soft}{suffix}");
        let mut h = Harness::new(true, 32);
        let mut j = Journal::default();
        let end = run_loop(&mut h, &input, &PrepareTool::ALL, &mut j).unwrap();
        assert!(
            matches!(
                end,
                End::LocalOnly
                    | End::Stopped {
                        reason: tomoai_core::agent_loop::StopReason::NeedEvidence
                    }
            ),
            "{suffix}"
        );
        assert_eq!(h.calls, 0, "{suffix}");
        assert_eq!(j.provider_attempts, 0);
        assert_eq!(j.mcp_tool_attempts, 1);
        let mut h = Harness::new(true, 32);
        h.assumption_sha = Some(fixture_sha(&input));
        let mut j = Journal::default();
        let end = run_loop(&mut h, &input, &PrepareTool::ALL, &mut j).unwrap();
        assert!(
            matches!(
                end,
                End::LocalOnly
                    | End::Stopped {
                        reason: tomoai_core::agent_loop::StopReason::NeedEvidence
                    }
            ),
            "{suffix}: host grant"
        );
        assert_eq!(h.calls, 0);
        assert_eq!(j.provider_attempts, 0);
        assert_eq!(j.mcp_tool_attempts, 1);
    }
}

#[test]
fn compact_family_mcp_corrects_host_bounds_without_changing_window() {
    let mut h = Harness::new(true, 79);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut h,
        "请做一个可编辑的概念模型。只生成固定窗族，两个相同固定窗分别放在两堵墙上。",
        &PrepareTool::ALL,
        &mut j,
    )
    .unwrap() else {
        panic!("corrected family draft not prepared")
    };
    assert_eq!(j.provider_attempts, 2);
    let plan = j.local_result(receipt_id).unwrap();
    let parameters = &plan["fixed_window_families"]["families"][0]["parameter_recipe"];
    assert_eq!(parameters["wall_size_mm"], json!([4000, 240, 3200]));
    assert_eq!(parameters["width_mm"], 1500);
    assert_eq!(parameters["height_mm"], 1200);
    assert_eq!(parameters["occurrences"].as_array().unwrap().len(), 2);
    assert!(inline_selected(&j));
}
#[test]
fn explicit_family_only_offer_uses_actual_mcp_and_mixed_keeps_generic() {
    let mut h = Harness::new(true, 77);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut h,
        "生成一个可编辑的概念模型。仅生成固定窗族，两扇同规格固定窗分别放在两面墙上。",
        &PrepareTool::ALL,
        &mut j,
    )
    .unwrap() else {
        panic!("family draft not prepared")
    };
    assert_eq!(j.provider_attempts, 1);
    assert_eq!(
        j.local_result(receipt_id).unwrap()["fixed_window_families"]["families"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(inline_selected(&j));
    let mut mixed = Harness::new(true, 78);
    let mut j = Journal::default();
    run_loop(
        &mut mixed,
        "生成一个可编辑的概念模型。只生成固定窗族，并需要整栋建筑的楼板和屋顶。",
        &PrepareTool::ALL,
        &mut j,
    )
    .unwrap();
    assert_eq!(mixed.calls, 1);
}
#[test]
fn failed_source_guides_distinct_returned_lead_without_replay_or_geometry() {
    let mut host = Harness::new(true, 47);
    let mut journal = Journal::default();
    let prompt = "请上网收集公开资料，帮我做海湾音乐厅的可编辑建筑模型。以公开照片和可用图纸为参考，允许有依据的可调概念假设，不要求一比一。";
    let end = run_loop(
        &mut host,
        prompt,
        &[PrepareTool::PublicResearch],
        &mut journal,
    )
    .unwrap();
    assert!(matches!(
        end,
        End::Stopped {
            reason: tomoai_core::agent_loop::StopReason::NeedEvidence
        }
    ));
    assert_eq!(host.calls, 9);
    let events: Vec<_> = journal
        .events
        .iter()
        .filter(|e| e["event"] == "public_research_observation" && e["operation"] == "acquire")
        .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["http_status"], 302);
    assert_eq!(events[0]["unconsumed_acquire_lead_ids"], json!([2]));
    assert_eq!(events[1]["state"], "source_bytes_acquired");
    assert!(journal
        .events
        .iter()
        .any(|e| e["event"] == "evidence_capability_reminder"
            && e["next_route"] == "distinct_source"));
}

const MULTIVIEW_PUBLIC_WISH:&str="请帮我搜集柯布西耶设计的马赛公寓的公开可信建筑照片和资料，做一个完整可编辑的建筑概念模型。请以真实建筑照片为主要参考，优先寻找能够看清整体比例和完整立面的照片，并尽量对照不同视角（例如整体正立面和侧立面、局部细节）来理解构件节奏，不要只凭屋顶或局部特写推测整栋比例。能取得平立剖资料也可用作参考。缺少尺寸时可作明确合理可调整的概念假设，不要求测绘级一比一。请自主资料检索、观察、建模，尽可能还原实体建筑外观，包括楼层、立面凹凸和重复构件、栏杆、色彩、屋顶及底层架空；使用Block和Group组织原生精确几何，输出实际可编辑模型和四视图。";
#[test]
fn flexible_public_wish_enters_real_mcp_only_under_host_concept_grant() {
    use sha2::{Digest, Sha256};
    let pin = Sha256::digest(MULTIVIEW_PUBLIC_WISH.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut h = Harness::new(true, 52);
    h.research_sha = Some(pin);
    let mut j = Journal::default();
    let end = run_loop(
        &mut h,
        MULTIVIEW_PUBLIC_WISH,
        &PrepareTool::WITH_PUBLIC_RESEARCH,
        &mut j,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(end).unwrap(),
        json!({"state":"stopped","reason":"need_evidence"})
    );
    assert_eq!(j.provider_attempts, 2);
    assert!(j
        .events
        .iter()
        .any(|e| e["event"] == "host_public_concept_intent_admitted"));
    assert_eq!(h.local_cad_calls, 0);
}

#[test]
fn preliminary_design_guidance_and_advisory_are_real_mcp_observations_not_a_quality_gate() {
    for mode in [82, 83] {
        let mut host = Harness::new(true, mode);
        let mut j = Journal::default();
        let input = "生成一个可编辑的概念建筑模型，先做初步建筑设计，不需要参考资料。";
        let End::PreparedDraft { receipt_id } =
            run_loop(&mut host, input, &[PrepareTool::ComponentLayout], &mut j).unwrap()
        else {
            panic!("actual planner rejected concept")
        };
        assert_eq!(j.provider_attempts, 2);
        assert_eq!(
            j.local_result(receipt_id).unwrap()["execution_authorized"],
            false
        );
    }
}

fn profile_visual_fixture() -> Value {
    json!({"schema":"tomoai.component-layout/2","units":"mm","destination":"new_isolated_checkpoint","building_key":"test-profile","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[170,160,150]}],
        "prototypes":[{"key":"brace","extent_mm":[1500,500,2000],"parts":[{"key":"sloping","role":"other","material":"stone","basis":"explicit_concept_assumption","photo_region_note":"Inferred conceptual straight-edged profile; not measured.","shape":{"kind":"profile_prism","origin_mm":[0,0,0],"axis":1,"outline_mm":[[0,0],[2000,0],[1500,1500]],"depth_mm":500},"repeats":[]}],"protected_voids":[]}],
        "instances":[{"key":"one","prototype":"brace","group":"floor","origin_mm":[0,0,0]},{"key":"two","prototype":"brace","group":"floor","origin_mm":[2000,0,0]}]})
}
fn prepare_profile_visual() -> (Harness, Journal, u32) {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(PHOTO_FALLBACK_WISH.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let mut h = Harness::new(true, 53);
    h.research_sha = Some(digest);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut h,
        PHOTO_FALLBACK_WISH,
        &PrepareTool::WITH_PUBLIC_RESEARCH,
        &mut j,
    )
    .unwrap() else {
        panic!("actual MCP analytic draft missing")
    };
    assert!(j.is_researched_prepared(receipt_id));
    assert_eq!(j.provider_attempts, 2);
    assert_eq!(
        j.local_result(receipt_id).unwrap()["native_bodies"][0]["shape"]["kind"],
        "profile_prism"
    );
    (h, j, receipt_id)
}
#[test]
fn simulated_visual_context_reaches_actual_profile_mcp_and_requires_current_grant() {
    let (mut h, mut j, id) = prepare_profile_visual();
    h.research_sha = None;
    let absent =
        std::env::temp_dir().join(format!("tomoai-profile-no-grant-{}", std::process::id()));
    let denied = j
        .execute_researched_prepared_isolated(
            id,
            &h,
            &absent.join("not-an-executable"),
            &"0".repeat(64),
            &absent,
        )
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::WriteNotAuthorized);
    assert!(!absent.exists());
}
#[test]
#[ignore = "requires pinned native executable; visual context/model decision are simulated; no network"]
fn simulated_visual_context_actual_profile_native_execution() {
    let (h, mut j, id) = prepare_profile_visual();
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
    let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_PROFILE_VISUAL_OUT").unwrap());
    let r = j
        .execute_researched_prepared_isolated(id, &h, &native, &pin, &out)
        .unwrap();
    assert_eq!(r["state"], "isolated_native_document_verified");
    assert_eq!(r["actual_occurrence_bounds_checked"], 2);
    assert_eq!(
        r["preliminary_design_review"]["actual_native_occurrence_bounds_checked"],
        2
    );
    assert_eq!(
        r["binding"]["source_evidence"]["state"],
        "research_context_assumption_isolated"
    );
    assert_eq!(
        r["binding"]["source_evidence"]["qualitative_visual_observation_admitted"],
        true
    );
    assert_eq!(
        r["binding"]["source_evidence"]["measurement_verified"],
        false
    );
    assert_eq!(r["project_write_authorized"], false);
}

#[test]
fn source_budget_recovers_available_query_then_builds_only_with_retained_context() {
    use sha2::{Digest, Sha256};
    let pin = Sha256::digest(PHOTO_FALLBACK_WISH.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    for mode in [84, 85, 86] {
        let mut h = Harness::new(true, mode);
        h.research_sha = Some(pin.clone());
        let mut j = Journal::default();
        let end = run_loop(
            &mut h,
            PHOTO_FALLBACK_WISH,
            &PrepareTool::WITH_PUBLIC_RESEARCH,
            &mut j,
        )
        .unwrap();
        match mode {
            84 => {
                assert_eq!(
                    serde_json::to_value(end).unwrap(),
                    json!({"state":"stopped","reason":"need_evidence"})
                );
                assert_eq!(j.provider_attempts, 5);
                assert!(j
                    .events
                    .iter()
                    .any(|e| e["event"] == "research_duplicate_recovered_with_original_subject"));
                assert!(j
                    .events
                    .iter()
                    .any(|e| e["event"] == "research_repetition_stalled"));
                assert!(j.source_clarification.is_some());
            }
            85 => {
                let End::PreparedDraft { receipt_id } = end else {
                    panic!("authorized retained context never entered modeling");
                };
                assert_eq!(j.provider_attempts, 4);
                assert!(j.is_researched_prepared(receipt_id));
                assert_eq!(
                    j.local_result(receipt_id).unwrap()["actual_geometry_generated"],
                    false
                );
                assert!(j
                    .events
                    .iter()
                    .any(|e| e["event"] == "research_repetition_stalled"));
            }
            86 => {
                assert_eq!(
                    serde_json::to_value(end).unwrap(),
                    json!({"state":"stopped","reason":"need_evidence"})
                );
                assert_eq!(j.provider_attempts, 16);
                assert!(j
                    .events
                    .iter()
                    .any(|e| e["event"] == "reference_collection_incomplete"
                        && e["reason"] == "source_decision_turn_limit"
                        && e["modeling_turns_remaining"] == 11));
            }
            _ => unreachable!(),
        }
    }
}

// Representative proof of the existing actual MCP/native source followed by
// one separately authorized local storey edit. No live model or named building.
fn pre_revision_storey_fixture() -> Value {
    let p = |key: &str, role: &str, origin: [i64; 3], size: [i64; 3]| json!({"key":key,"role":role,"material":"stone","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Generic concept before explicit shaft revision"});
    json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"storey-revise","evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[180,180,180]}],"prototypes":[{"key":"storey","extent_mm":[8000,8000,3000],"parts":[p("west","floor",[0,0,0],[2750,8000,250]),p("east","floor",[5250,0,0],[2750,8000,250]),p("core","core",[2750,2750,250],[2500,2500,2750]),p("column","pilotis",[0,0,250],[250,250,2750])],"protected_voids":[]}],"instances":[],"instance_patterns":[{"key_prefix":"unit-","prototype":"storey","group_key":"floor-","group_mode":"indexed","origin_mm":[0,0,0],"axis":2,"count":2,"pitch_mm":3000}]})
}
#[test]
#[ignore = "real local native CLI, synthetic source decision only"]
fn actual_storey_core_revision_atomic_new_deck_and_air() {
    use sha2::{Digest, Sha256};
    let sha = |b: &[u8]| {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>()
    };
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("TOMOAI_STOREY_REVISION_OUT").unwrap());
    std::fs::create_dir(&root).unwrap();
    let source = root.join("source");
    let edited = root.join("edited");
    let mut h = Harness::new(true, 251);
    let mut j = Journal::default();
    let End::PreparedDraft{receipt_id}=run_loop(&mut h,"生成一个可编辑的概念建筑模型，先做初步建筑设计，不需要参考资料。两层楼板和实体核心筒作为明确概念。",&[PrepareTool::ComponentLayout],&mut j).unwrap() else{panic!("{:?}",j.events)};
    let old = j
        .execute_prepared_isolated(receipt_id, &native, &pin, &source)
        .unwrap();
    assert_eq!(old["actual_occurrence_bounds_checked"], 8);
    let cpath = source.join("document/master.checkpoint.json");
    let original = std::fs::read(&cpath).unwrap();
    let original_receipt = std::fs::read(source.join("agent-draft-result.json")).unwrap();
    let part = |key: &str, origin: [i64; 3], size: [i64; 3]| json!({"key":key,"origin_mm":origin,"size_mm":size});
    let request = json!({"schema":"tomoai.storey-core-revision/1","receipt_sha256":sha(&original_receipt),"checkpoint_sha256":sha(&original),"revision":old["native_document"]["native_revision"],"prototype":"storey","basis":"explicit_adjustable_concept","scope":"selected_definition_all_instances","allow_additive_material":true,"targets":[
        {"part":"west","parts":[part("west-main",[0,0,0],[3000,8000,250]),part("west-south",[3000,0,0],[1000,3000,250]),part("west-north",[3000,5000,0],[1000,3000,250])]},
        {"part":"east","parts":[part("east-main",[-250,0,0],[3000,8000,250]),part("east-south",[-1250,0,0],[1000,3000,250]),part("east-north",[-1250,5000,0],[1000,3000,250])]},
        {"part":"core","parts":[part("wall-west",[0,0,0],[250,2500,2750]),part("wall-east",[2250,0,0],[250,2500,2750]),part("wall-north",[250,2250,0],[2000,250,2750]),part("door-left",[250,0,0],[375,250,2250]),part("door-right",[1875,0,0],[375,250,2250]),part("door-head",[250,0,2250],[2000,250,500])]}
    ],"shaft":{"origin_mm":[250,250,-250],"size_mm":[2000,2000,3000]},"portal":{"origin_mm":[625,0,0],"size_mm":[1250,250,2250]}});
    let invoke = |request: &Value, out: &std::path::Path| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
            .arg("revise-storey-core-local")
            .arg("--draft")
            .arg(&source)
            .arg("--native-cli")
            .arg(&native)
            .arg("--native-sha256")
            .arg(&pin)
            .arg("--out")
            .arg(out)
            .arg("--allow-isolated-draft")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(request).unwrap())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let mut invalid = request.clone();
    invalid["allow_additive_material"] = json!(false);
    let rejected = root.join("rejected");
    assert!(!invoke(&invalid, &rejected).status.success());
    assert!(!rejected.exists());
    let result = invoke(&request, &edited);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    let r: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(r["state"], "isolated_same_history_storey_core_verified");
    assert_eq!(r["world_occurrences_checked"], 26);
    assert_eq!(r["raw_world_proof"]["new_protected_void_count"], 4);
    assert_eq!(r["raw_world_proof"]["strict_protected_air"], true);
    assert_eq!(r["raw_world_proof"]["connected_deck_verified"], true);
    assert_eq!(r["native_undo_steps"], 1);
    assert_eq!(r["project_write_authorized"], false);
    let after_path = edited.join("successor.checkpoint.json");
    let after_raw = std::fs::read(&after_path).unwrap();
    let before: Value = serde_json::from_slice(&original).unwrap();
    let after: Value = serde_json::from_slice(&after_raw).unwrap();
    fn graph(c: &Value) -> Value {
        c["edits"].as_array().unwrap()[..c["cursor"].as_u64().unwrap() as usize]
            .iter()
            .rev()
            .find_map(|e| (!e["document"].is_null()).then_some(e["document"].clone()))
            .unwrap()
    }
    let g0 = graph(&before);
    let g1 = graph(&after);
    assert_eq!(g0["groups"], g1["groups"]);
    assert_eq!(g0["instances"], g1["instances"]);
    assert_eq!(g1["objects"].as_array().unwrap().len(), 13);
    let untouched = g0["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"].as_str().unwrap_or("").contains("-column-"))
        .unwrap();
    assert!(g1["objects"].as_array().unwrap().contains(untouched));
    assert_eq!(std::fs::read(&cpath).unwrap(), original);
    let native_edit = |kind: &str,
                       revision: u64,
                       input: &std::path::Path,
                       out: &std::path::Path| {
        let batch = root.join(format!("{kind}.batch.json"));
        std::fs::write(&batch,serde_json::to_vec(&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":[{"type":kind}]})).unwrap()).unwrap();
        let result = Command::new(&native)
            .args(["kernel", "apply", "--commands"])
            .arg(&batch)
            .arg("--checkpoint-in")
            .arg(input)
            .arg("--checkpoint-out")
            .arg(out)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        serde_json::from_slice::<Value>(&std::fs::read(out).unwrap()).unwrap()
    };
    let rev = r["successor_revision"].as_u64().unwrap();
    let undo_path = root.join("undo.checkpoint.json");
    let undo = native_edit("undo", rev, &after_path, &undo_path);
    assert_eq!(graph(&undo), g0);
    let redo_path = root.join("redo.checkpoint.json");
    let redo = native_edit("redo", rev + 1, &undo_path, &redo_path);
    assert_eq!(graph(&redo), g1);
    assert_eq!(std::fs::read(&after_path).unwrap(), after_raw);
    assert_eq!(std::fs::read(&cpath).unwrap(), original);
    eprintln!("actual 8→26 closed placed leaves, 4 new clear air regions, 2 original floor groups, single native Undo/Redo; no remote model");
}

#[test]
fn extended_task_uses_metered_token_and_wall_budget_not_old_turn_cap() {
    let prompt="Please make an editable concept model of a fictional building entrance; dimensions are adjustable assumptions.";
    let mut h = Harness::new(true, 87);
    let mut journal = Journal::default();
    let result = run_loop(
        &mut h,
        prompt,
        &[PrepareTool::ComponentLayout],
        &mut journal,
    )
    .unwrap();
    assert!(matches!(result, End::PreparedDraft { .. }));
    assert_eq!(h.calls, 32);
    assert_eq!(journal.provider_attempts, 32);
    assert_eq!(
        journal
            .events
            .iter()
            .filter(|e| e["event"] == "correction_requested")
            .count(),
        31
    );
    let mut h = Harness::new(true, 88);
    let mut journal = Journal::default();
    let result = run_loop(
        &mut h,
        prompt,
        &[PrepareTool::ComponentLayout],
        &mut journal,
    )
    .unwrap();
    assert!(matches!(
        result,
        End::BudgetExhausted {
            reason: "provider_token_budget"
        }
    ));
    assert_eq!(h.calls, 5);
}

#[test]
#[ignore = "requires actual pinned native TOMO3D"]
fn model_friendly_component_identifiers_native_group_and_undo() {
    use sha2::{Digest, Sha256};
    let native = std::path::PathBuf::from(std::env::var("TOMOAI_TEST_NATIVE_CLI").unwrap())
        .canonicalize()
        .unwrap();
    let pin = Sha256::digest(std::fs::read(&native).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let root = std::env::temp_dir().join(format!(
        "tomoai-identifiers-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let mut h = Harness::new(true, 252);
    let mut j = Journal::default();
    let End::PreparedDraft { receipt_id } =
        run_loop(&mut h, PROMPT, &[PrepareTool::ComponentLayout], &mut j).unwrap()
    else {
        panic!("valid identifiers failed")
    };
    assert_eq!(h.calls, 1);
    let out = j
        .execute_prepared_isolated(receipt_id, &native, &pin, &root)
        .unwrap();
    assert_eq!(out["state"], "isolated_native_document_verified");
    assert_eq!(out["actual_occurrence_bounds_checked"], 6);
    assert_eq!(out["protected_voids_checked"], 2);
    assert_eq!(out["native_document"]["native_definition_count"], 1);
    assert_eq!(out["native_document"]["native_instance_count"], 2);
    assert_eq!(out["native_document"]["native_group_count"], 1);
    assert_eq!(
        out["native_document"]["source_body_archives_byte_identical"],
        3
    );
    let cp = root.join("document/master.checkpoint.json");
    let raw = std::fs::read(&cp).unwrap();
    let before: Value = serde_json::from_slice(&raw).unwrap();
    let revision = before["revision"].as_u64().unwrap();
    let undo_batch = root.join("undo.batch.json");
    let undo = root.join("undo.checkpoint.json");
    std::fs::write(&undo_batch,json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":[{"type":"undo"}]}).to_string()).unwrap();
    let result = Command::new(&native)
        .args(["kernel", "apply", "--commands"])
        .arg(&undo_batch)
        .arg("--checkpoint-in")
        .arg(&cp)
        .arg("--checkpoint-out")
        .arg(&undo)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let after: Value = serde_json::from_slice(&std::fs::read(&undo).unwrap()).unwrap();
    assert_eq!(
        after["cursor"].as_u64().unwrap() + 1,
        before["cursor"].as_u64().unwrap()
    );
    assert_eq!(std::fs::read(&cp).unwrap(), raw);
    println!("native identifier proof: {}", root.display());
}

#[test]
#[ignore = "requires pinned native local CLI; synthetic Agent, real MCP and native stair Block regeneration"]
fn actual_parameterized_stair_family_regeneration() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("TOMOAI_STAIR_FAMILY_OUT").unwrap());
    std::fs::create_dir(&root).unwrap();
    let mut results = Vec::new();
    for mode in [94, 95] {
        let mut h = Harness::new(true, mode);
        let mut j = Journal::default();
        let end = run_loop(
            &mut h,
            "做一个可编辑的概念模型。两套可重复使用的标准直跑楼梯，按可调尺寸建模。",
            &[PrepareTool::ComponentLayout],
            &mut j,
        )
        .unwrap();
        let End::PreparedDraft { receipt_id } = end else {
            panic!("no actual MCP plan, calls {}", h.calls)
        };
        let plan = j.local_result(receipt_id).unwrap();
        let recipe = &plan["stair_families"]["families"][0];
        let heights = recipe["riser_heights_mm"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect::<Vec<_>>();
        let total = if mode == 94 { 1050 } else { 1100 };
        assert_eq!(heights.iter().sum::<i64>(), total);
        assert!(heights.iter().max().unwrap() - heights.iter().min().unwrap() <= 1);
        assert_eq!(recipe["placement_datums"][0]["upper_elevation_mm"], total);
        assert_eq!(recipe["native_blueprint_binding_persisted"], false);
        let out = root.join(format!("rise-{total}"));
        let result = j
            .execute_prepared_isolated(receipt_id, &native, &pin, &out)
            .unwrap();
        assert_eq!(result["actual_occurrence_bounds_checked"], 14);
        assert_eq!(result["native_document"]["native_definition_count"], 1);
        assert_eq!(result["native_document"]["native_instance_count"], 2);
        assert_eq!(result["native_document"]["native_graph_verified"], true);
        assert_eq!(
            result["native_document"]["source_body_archives_byte_identical"],
            7
        );
        assert_eq!(j.provider_attempts, 1);
        results.push(result["native_document"]["native_checkpoint_sha256"].clone());
    }
    assert_ne!(results[0], results[1]);
}

#[test]
#[ignore = "actual native continuous stair plate two parameter variants, real MCP and native profile/finish/Block"]
fn actual_continuous_stair_plate_family_regeneration() {
    let native = std::path::PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("TOMOAI_STAIR_PLATE_PROOF").unwrap());
    std::fs::create_dir(&root).unwrap();
    let mut hashes = Vec::new();
    for mode in [96, 97] {
        let mut h = Harness::new(true, mode);
        let mut j = Journal::default();
        let End::PreparedDraft { receipt_id } = run_loop(
            &mut h,
            "做一个可编辑的概念模型。用两处重复的整体梯板式楼梯，含中间休息平台和踏步面层。",
            &PrepareTool::ALL,
            &mut j,
        )
        .unwrap() else {
            panic!("no actual MCP stair plate plan, calls {}", h.calls)
        };
        let plan = j.local_result(receipt_id).unwrap();
        let family = &plan["stair_plate_families"]["families"][0];
        let total = if mode == 96 { 2450 } else { 2500 };
        assert_eq!(
            family["riser_heights_mm"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap())
                .sum::<i64>(),
            total
        );
        assert_eq!(family["continuous_primary_body_count"], 1);
        assert_eq!(family["placement_datums"][0]["upper_elevation_mm"], total);
        assert_eq!(family["native_blueprint_binding_persisted"], false);
        let defs = plan["native_bodies"].as_array().unwrap();
        assert_eq!(defs.len(), 16);
        assert_eq!(
            defs.iter()
                .filter(|b| b["id"].as_str().unwrap().contains("continuous-plate"))
                .count(),
            1
        );
        let out = root.join(format!("rise-{total}"));
        let r = j
            .execute_prepared_isolated(receipt_id, &native, &pin, &out)
            .unwrap();
        assert_eq!(r["state"], "isolated_native_document_verified");
        assert_eq!(r["actual_occurrence_bounds_checked"], 32);
        assert_eq!(r["native_document"]["native_definition_count"], 1);
        assert_eq!(r["native_document"]["native_instance_count"], 2);
        assert_eq!(
            r["native_document"]["source_body_archives_byte_identical"],
            16
        );
        assert_eq!(r["native_document"]["native_graph_verified"], true);
        assert_eq!(j.provider_attempts, 1);
        hashes.push(r["native_document"]["native_checkpoint_sha256"].clone());
    }
    assert_ne!(hashes[0], hashes[1]);
}
