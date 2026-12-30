//! Child-process transport acceptance, independent of the planner internals.
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
fn invoke(mode: &str, input: &[u8]) -> (i32, Vec<Value>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg(mode)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    let rows = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    (output.status.code().unwrap(), rows)
}
fn request() -> Value {
    let fixture: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    let prompt = fixture["cases"][0]["prompt"].clone();
    json!({"input":prompt,"capability":{"protocolMajor":1,"hostVersion":"fixture","operations":["array_linear"],"maxNew":256,"preview":true,"undo":true,"writeAuthorized":true},"snapshot":{"session":"S","document":"D","revision":1,"selectionVersion":0,"planeVersion":0,"selectionCount":1,"selectionEditable":true,"selectionExact":true}})
}
#[test]
fn real_cli_proposal_and_dynamic_cap() {
    let mut r = request();
    let (code, out) = invoke("plan", r.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(
        out[0]["plan"]["intent"]["step_mm"],
        json!([8000.0, 0.0, 0.0])
    );
    assert_eq!(out[0]["preview"]["newCount"], 7);
    assert_eq!(out[0]["preview"]["lastOffsetM"], json!([56.0, 0.0, 0.0]));
    assert_eq!(out[0]["plan"]["modelCalls"], 0);
    r["capability"]["maxNew"] = json!(3);
    let (code, out) = invoke("plan", r.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["plan"]["code"], "limit_exceeded");
    assert!(out[0].get("preview").is_none());
}
#[test]
fn real_cli_bad_transport() {
    let mut r = request();
    r["snapshot"]["forged"] = json!(true);
    for input in [
        r.to_string().into_bytes(),
        br#"{"input":"x","input":"y"}"#.to_vec(),
        vec![0xff],
        vec![b' '; 65537],
    ] {
        let (code, out) = invoke("plan", &input);
        assert_eq!(code, 2);
        assert_eq!(out[0]["plan"]["code"], "invalid_intent");
    }
}
#[test]
fn real_mcp_handshake_and_tool_are_read_only() {
    let frames = [
        json!({"jsonrpc":"2.0","id":0,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_plan","arguments":request()}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"commit","arguments":{}}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out.len(), 5);
    assert_eq!(out[0]["error"]["code"], -32002);
    assert_eq!(out[1]["result"]["protocolVersion"], "2025-11-25");
    let tools = out[2]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 24);
    assert_eq!(tools[23]["name"], "tomoai_prepare_family_layout");
    assert_eq!(tools[23]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[22]["name"], "tomoai_prepare_parametric_building");
    assert_eq!(tools[22]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[0]["name"], "tomoai_plan");
    assert_eq!(tools[0]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[1]["name"], "tomoai_goal_intake");
    assert_eq!(tools[1]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[2]["name"], "tomoai_move");
    assert_eq!(tools[2]["annotations"]["readOnlyHint"], true);
    assert_eq!(tools[3]["name"], "tomoai_opening_check");
    assert_eq!(tools[4]["name"], "tomoai_goal_workflow");
    assert_eq!(tools[5]["name"], "tomoai_delivery_report");
    assert_eq!(tools[6]["name"], "tomoai_ask");
    assert_eq!(tools[7]["name"], "tomoai_optimize_column_grid");
    assert_eq!(tools[8]["name"], "tomoai_review_external_proposal");
    assert_eq!(tools[9]["name"], "tomoai_osm_site_review");
    assert_eq!(tools[10]["name"], "tomoai_review_native_evidence");
    assert_eq!(tools[11]["name"], "tomoai_prepare_isolated_draft");
    assert_eq!(tools[12]["name"], "tomoai_prepare_architectural_assembly");
    assert_eq!(tools[13]["name"], "tomoai_review_roof_grid");
    assert_eq!(tools[14]["name"], "tomoai_review_facade");
    assert_eq!(tools[15]["name"], "tomoai_plan_reference_session");
    assert_eq!(tools[16]["name"], "tomoai_desktop_plan");
    assert_eq!(tools[17]["name"], "tomoai_review_provider_usage");
    assert_eq!(
        tools[18]["name"],
        "tomoai_prepare_parametric_wall_blueprint"
    );
    assert_eq!(tools[19]["name"], "tomoai_prepare_component_layout");
    assert_eq!(tools[20]["name"], "tomoai_get_skill");
    assert_eq!(
        tools[21]["name"],
        "tomoai_prepare_analytic_component_layout"
    );
    assert_eq!(tools[9]["annotations"]["readOnlyHint"], true);
    let result: Value =
        serde_json::from_str(out[3]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["preview"]["newCount"], 7);
    assert_eq!(out[4]["error"]["code"], -32602);
}
#[test]
fn mcp_bounded_framing() {
    let (code, out) = invoke("mcp", b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}");
    assert_eq!(code, 2);
    assert_eq!(out[0]["error"]["code"], -32700);
    let (code, out) = invoke("mcp", &vec![b' '; 65537]);
    assert_eq!(code, 2);
    assert_eq!(out[0]["error"]["code"], -32600);
    let (code, out) = invoke(
        "mcp",
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"id\":2,\"method\":\"ping\"}\n",
    );
    assert_eq!(code, 0);
    assert_eq!(out[0]["error"]["code"], -32700);
}

#[test]
fn real_goal_intake_cli_and_mcp_are_read_only() {
    let prompt = json!({"input":"请从OSM获取场地资料并生成白模"});
    let (code, out) = invoke("goal", prompt.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["kind"], "intake");
    assert_eq!(out[0]["modelCalls"], 0);
    assert_eq!(out[0]["goal"]["scope"]["destination"], "isolated_draft");
    let (code, out) = invoke("goal", br#"{"input":"x","writeAuthorized":true}"#);
    assert_eq!(code, 2);
    assert_eq!(out[0]["kind"], "refuse");
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_goal_intake","arguments":prompt}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    let result: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["kind"], "intake");
    assert_eq!(result["goal"]["scope"]["destination"], "isolated_draft");
}

#[test]
fn move_cli_original_and_no_host_write() {
    let mut r = request();
    let fixture: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    let c4 = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "C4")
        .unwrap();
    r["input"] = c4["prompt"].clone();
    r["capability"]["operations"] = json!(["move"]);
    r["capability"]["maxNew"] = json!(0);
    let (code, out) = invoke("move", r.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["plan"]["intent"]["operation"], "move");
    assert_eq!(
        out[0]["plan"]["intent"]["delta_mm"],
        json!([600.0, 0.0, 0.0])
    );
    assert_eq!(out[0]["preview"]["newCount"], 0);
    assert_eq!(out[0]["preview"]["updatedCount"], 1);
    assert_eq!(out[0]["preview"]["displacementM"], json!([0.6, 0.0, 0.0]));
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_move","arguments":r.clone()}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    let result: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["preview"]["updatedCount"], 1);
    r["capability"]["writeAuthorized"] = json!(false);
    let (code, out) = invoke("move", r.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["plan"]["code"], "write_not_authorized");
    assert!(out[0].get("preview").is_none());
}

#[test]
fn opening_cli_and_mcp_cannot_execute() {
    let f: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    let w2 = f["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "W2")
        .unwrap();
    let req = json!({"input":w2["prompt"]});
    let (code, out) = invoke("opening", req.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(
        out[0]["plan"]["intent"]["delta_mm"],
        json!([6000.0, 0.0, 0.0])
    );
    assert_eq!(out[0]["executable"], false);
    assert_eq!(out[0]["actualGeometryVerified"], false);
    assert!(out[0].get("evidenceCheck").is_none());
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_opening_check","arguments":req}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    let result: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["executionStatus"], "unsupported_host_binding");
    assert_eq!(result["executable"], false);
    let (code, out) = invoke("opening", br#"{"input":"x","writeAuthorized":true}"#);
    assert_eq!(code, 2);
    assert_eq!(out[0]["executable"], false);
}

#[test]
fn real_workflow_cli_mcp_stays_partial_without_execution() {
    let evidence: Value =
        serde_json::from_str(include_str!("../benchmarks/wish/marseille-reference.json")).unwrap();
    let req = json!({"input":"上网搜寻资料，去给我做一个马赛公寓的精确建模","referenceEvidence":evidence});
    let (code, out) = invoke("workflow", req.to_string().as_bytes());
    assert_eq!(code, 0);
    let w = &out[0]["workflow"];
    assert_eq!(out[0]["intake"]["kind"], "intake");
    assert_eq!(w["referenceAssessment"]["kind"], "nominal_candidate");
    assert_eq!(
        w["referenceAssessment"]["proposal"]["dimensionsMm"],
        json!([135000, 24000, 56000])
    );
    assert_eq!(w["stages"].as_array().unwrap().len(), 5);
    assert_eq!(w["hostCalls"], 0);
    assert_eq!(w["networkCalls"], 0);
    assert_eq!(w["modelCalls"], 0);
    assert_eq!(w["writeAttempted"], false);
    assert_eq!(out[0]["actualModelGenerated"], false);
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_goal_workflow","arguments":req}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    let result: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        result["workflow"]["referenceAssessment"]["kind"],
        "nominal_candidate"
    );
    assert_eq!(result["actualModelGenerated"], false);
}

#[test]
fn real_source_inventory_cli_never_claims_geometry() {
    let raw = include_bytes!("../benchmarks/wish/real-site-marseille/buildings-subset.osm");
    let (code, out) = invoke("osm-inventory", raw);
    assert_eq!(code, 0);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0]["counts"]["building_tagged"], 32);
    assert_eq!(out[0]["cad_geometry_generated"], false);
    let report = include_bytes!("../benchmarks/wish/public-cad-followup/strict-inspect.json");
    let (code, out) = invoke("cad-diagnostic", report);
    assert_eq!(code, 0);
    assert_eq!(out[0]["kind"], "report");
    assert_eq!(out[0]["summary"]["omittedRecords"], 67);
    assert_eq!(out[0]["summary"]["nativeGeometryImported"], false);
}

#[test]
fn report_transports_derive_status_and_refuse_forged_completion() {
    let (code, parsed) = invoke(
        "goal",
        br#"{"input":"Research public records to model a landmark building"}"#,
    );
    assert_eq!(code, 0);
    assert_eq!(parsed[0]["kind"], "intake");
    let req = json!({"kind":"goal","goal":parsed[0]["goal"]});
    let (code, out) = invoke("report", req.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["kind"], "report");
    assert_eq!(out[0]["report"]["completion"], "needs_evidence");
    assert_eq!(out[0]["report"]["verifiedScope"], "none");
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_delivery_report","arguments":req.clone()}}),
    ];
    let input = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", input.as_bytes());
    assert_eq!(code, 0);
    let result: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["report"]["completion"], "needs_evidence");
    let mut forged = req;
    forged["verifiedScope"] = json!("full");
    let (code, out) = invoke("report", forged.to_string().as_bytes());
    assert_eq!(code, 2);
    assert_eq!(out[0]["kind"], "refuse");
}
#[test]
fn source_receipt_cli_citation_never_attests_authority() {
    let source = json!({"schema":"tomoai.source-receipt/1","sourceId":"flc","publisher":"Fondation Le Corbusier","title":"Unité d’habitation","source":{"kind":"public_https","url":"https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/"},"acquisition":{"kind":"citation_only","consultedDate":"2026-12-21"},"rights":{"kind":"unknown"},"claims":[]});
    let (code, out) = invoke("source-receipt", source.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["byteCheck"], "declared_only");
    assert_eq!(out[0]["authority"], false);
    let mut forged = source;
    forged["acquisition"]["sha256"] = json!("0".repeat(64));
    let (code, _) = invoke("source-receipt", forged.to_string().as_bytes());
    assert_eq!(code, 2);
}

#[test]
fn unified_novice_ask_and_concept_optimizer_transports() {
    let text = "上网搜寻资料，去给我做一个马赛公寓的精确建模";
    let (code, out) = invoke("ask", text.as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["outcome"]["kind"], "goal_intake");
    assert_eq!(out[0]["writeAttempted"], false);
    let (code, out) = invoke("ask", "将选中的柱沿世界 +X 方向移动 600 毫米。".as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["outcome"]["kind"], "local_proposal");
    assert_eq!(out[0]["outcome"]["intent"]["operation"], "move");
    let req = json!({"schema":"tomoai.optimization-evidence/1","objective":"compress_span","baseline":{"source":"single_selected_column","evidence":"caller_declared","countIncludingSource":8,"axis":"positive_x","spacingMm":8000,"columnWidthMm":500},"constraints":{"minClearGapMm":5500,"maxSpanMm":null,"preserveSource":true,"preserveCount":true,"preserveColumnWidth":true,"protectUnselected":true}});
    let (code, out) = invoke("optimize", req.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["comparison"]["spanReductionMm"], 14000);
    assert_eq!(out[0]["executionAuthorized"], false);
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_ask","arguments":{"input":text}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_optimize_column_grid","arguments":req}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    let v = |i: usize| -> Value {
        serde_json::from_str(out[i]["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(v(1)["outcome"]["kind"], "goal_intake");
    assert_eq!(v(2)["comparison"]["candidate"]["spanMm"], 42500);
}

#[test]
fn review_cli_cannot_override_local_rejection_or_claim_execution() {
    let f: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    let n2 = f["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == "N2")
        .unwrap();
    let req = json!({"input":n2["prompt"],"externalOutput":"not even valid JSON","allowedOperations":["array_linear"]});
    let (code, out) = invoke("review", req.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(out[0]["outcome"]["kind"], "local_decision_retained");
    assert_eq!(out[0]["externalOutputExamined"], false);
    assert_eq!(out[0]["writeAttempted"], false);
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_review_external_proposal","arguments":req}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (code, out) = invoke("mcp", data.as_bytes());
    assert_eq!(code, 0);
    let v: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v["outcome"]["kind"], "local_decision_retained");
    assert_eq!(v["modelCalls"], 0);
}

fn prepare_packet(input: Value) -> Value {
    json!({"schema":"tomoai.isolated-draft-prepare/1","destination":"new_isolated_checkpoint","input":input})
}
fn prepare(packet: &Value) -> Value {
    let (code, rows) = invoke("prepare-isolated", packet.to_string().as_bytes());
    assert_eq!(code, 0, "{rows:?}");
    let r = &rows[0];
    assert_eq!(r["schema"], "tomoai.isolated-draft-preparation/1");
    for k in ["actual_geometry_generated", "execution_authorized"] {
        assert_eq!(r[k], false);
    }
    for k in ["requires_user_confirmation", "requires_native_prepare"] {
        assert_eq!(r[k], true);
    }
    r.clone()
}
fn refused_prepare(packet: &Value) {
    let (code, rows) = invoke("prepare-isolated", packet.to_string().as_bytes());
    assert_eq!(code, 2, "{rows:?}");
    assert!(rows.iter().all(|v| v.get("batch").is_none()));
}
#[test]
fn actual_nominal_prepare_cli_and_mcp_share_candidate() {
    let p = prepare_packet(
        json!({"kind":"nominal_envelope","evidence_json":include_str!("../benchmarks/wish/marseille-reference.json")}),
    );
    let r = prepare(&p);
    let b = &r["batch"];
    assert_eq!(b["expected_revision"], 0);
    let c = &b["commands"][0];
    assert_eq!(c["type"], "box");
    assert_eq!(
        [
            c["width"].as_f64(),
            c["depth"].as_f64(),
            c["height"].as_f64()
        ],
        [Some(135.), Some(24.), Some(56.)]
    );
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_isolated_draft","arguments":p}}),
    ];
    let wire = frames.iter().map(|f| format!("{f}\n")).collect::<String>();
    let (code, rows) = invoke("mcp", wire.as_bytes());
    assert_eq!(code, 0);
    let value: Value =
        serde_json::from_str(rows[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(r, value);
}
#[test]
fn actual_cad_prepare_four_source_fragments_and_height() {
    let selections = (0..4)
        .map(|i| json!({"source_ordinal":1,"fragment_index":i}))
        .collect::<Vec<_>>();
    let mut p = prepare_packet(
        json!({"kind":"cad_concept","source_utf8":include_str!("../benchmarks/wish/public-cad-followup/house-plan.dxf"),
       "exact_report_json":include_str!("../benchmarks/wish/public-cad-followup/strict-inspect.json"),
       "source_sha256":"ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815",
       "report_sha256":"94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239","selections":selections,"assumed_height_mm":3000,"height_basis":"explicit_conceptual_assumption"}),
    );
    let r = prepare(&p);
    let c = &r["batch"]["commands"][0];
    assert_eq!(
        [
            c["width"].as_f64(),
            c["depth"].as_f64(),
            c["height"].as_f64()
        ],
        [Some(10.), Some(8.), Some(3.)]
    );
    p["input"]["source_sha256"] = json!("0".repeat(64));
    refused_prepare(&p);
}
fn osm_prepare_packet() -> Value {
    use tomoai_core::site_profile::{ConceptualScope, LocalGrid};
    let receipt = json!({"schema":"tomoai.source-receipt/1","sourceId":"marseille-building-subset","publisher":"OpenStreetMap contributors","title":"Frozen derived building subset",
        "source":{"kind":"host_local_ref","reference":"marseille-building-subset"},
        "acquisition":{"kind":"bytes","acquiredUtc":"2026-12-21T20:19:02Z","mediaType":"application/xml","bytes":50722,"sha256":"de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba","retention":"available_for_local_recheck"},
        "rights":{"kind":"declared_license","identifier":"ODbL-1.0","basisUrl":"https://www.openstreetmap.org/copyright","attribution":"© OpenStreetMap contributors","scopeNote":"Derived subset, not whole AOI."},"claims":[]});
    let scope = ConceptualScope {
        grid: LocalGrid::Fine1Over1024M,
        source_ring_count: 1,
        reported_part_count: 0,
        source_geometry_complete: true,
    };
    prepare_packet(
        json!({"kind":"osm_concept","source_xml":include_str!("../benchmarks/wish/real-site-marseille/buildings-subset.osm"),
        "source_receipt_json":receipt.to_string(),"projected_ring_json":include_str!("../benchmarks/wish/real-site-marseille/projected-main-ring.json"),
        "supplied_scope":scope,"ground_assumption":"local_zero_unknown_actual_ground_and_pilotis","height_assumption":"reported_height_solid_prism_only"}),
    )
}
#[test]
fn observed_osm_source_and_projection_identity() {
    let p = osm_prepare_packet();
    let r = prepare(&p);
    assert_eq!(r["proposal"]["source_identity_matched"], true);
    assert_eq!(r["proposal"]["projection_independently_verified"], false);
    let c = &r["batch"]["commands"][0];
    assert_eq!(c["type"], "extrude_profile_options");
    assert_eq!(c["profile"]["outer"].as_array().unwrap().len(), 35);
    let mut bad = p.clone();
    let mut report: Value =
        serde_json::from_str(bad["input"]["projected_ring_json"].as_str().unwrap()).unwrap();
    report["source"]["way_version"] = json!("25");
    bad["input"]["projected_ring_json"] = json!(report.to_string());
    refused_prepare(&bad);
    let mut bad = p.clone();
    bad["input"]["source_xml"] = json!("<osm version=\"0.6\"/>");
    refused_prepare(&bad);
    let schema = tomoai_core::isolated_draft_request::isolated_prepare_schema();
    assert!(
        schema["properties"]["input"]["oneOf"][2]["properties"]["supplied_scope"]["properties"]
            ["grid"]["enum"]
            .as_array()
            .unwrap()
            .contains(&p["input"]["supplied_scope"]["grid"])
    );
}
#[test]
fn optimizer_without_trusted_selection_never_produces_native_batch() {
    let e = json!({"schema":"tomoai.optimization-evidence/1","objective":"compress_span","baseline":{"source":"single_selected_column","evidence":"caller_declared","countIncludingSource":8,"axis":"positive_x","spacingMm":8000,"columnWidthMm":500},"constraints":{"minClearGapMm":5500,"maxSpanMm":null,"preserveSource":true,"preserveCount":true,"preserveColumnWidth":true,"protectUnselected":true}});
    let p = prepare_packet(json!({"kind":"optimization","evidence_json":e.to_string()}));
    let r = prepare(&p);
    assert_eq!(r["state"], "optimization_intent_only");
    assert!(r["batch"].is_null());
}
#[test]
fn isolated_prepare_never_accepts_override_or_duplicate() {
    let p = prepare_packet(
        json!({"kind":"nominal_envelope","evidence_json":include_str!("../benchmarks/wish/marseille-reference.json")}),
    );
    for (k, v) in [
        ("execution_authorized", json!(true)),
        ("commands", json!([])),
        ("checkpoint_path", json!("/old")),
    ] {
        let mut b = p.clone();
        b[k] = v;
        refused_prepare(&b);
    }
    let mut b = p.clone();
    b["destination"] = json!("current_document");
    refused_prepare(&b);
    let mut b = p.clone();
    b["input"]["kind"] = json!("arbitrary");
    refused_prepare(&b);
    let b = p
        .to_string()
        .replacen('{', "{\"destination\":\"new_isolated_checkpoint\",", 1);
    assert_eq!(invoke("prepare-isolated", b.as_bytes()).0, 2);
}

fn assembly_request() -> Value {
    json!({"schema":"tomoai.arch-assembly/1","destination":"new_isolated_checkpoint","claims":[
       {"id":"concept","basis":"explicit_concept_assumption","reference":"test geometry study","statement":"Declared conceptual dimensions only"}],
       "families":[
         {"key":"floor","role":"floor","origin_mm":[0,0,3000],"shape":{"kind":"box","size_mm":[10000,8000,250]},"repeats":[],"claims":["concept"],"appearance_hint":"concrete"},
         {"key":"pillar","role":"pilotis","origin_mm":[0,0,0],"shape":{"kind":"trapezoid_prism","bottom_width_mm":750,"top_width_mm":1250,"depth_mm":1000,"height_mm":3000},"repeats":[{"axis":0,"pitch_mm":4000,"count":3}],"claims":["concept"],"appearance_hint":"concrete"}]})
}
#[test]
fn actual_assembly_cli_repeat_positions_and_mcp_candidate_equal() {
    let p = assembly_request();
    let (code, rows) = invoke("prepare-assembly", p.to_string().as_bytes());
    assert_eq!(code, 0, "{rows:?}");
    let r = &rows[0];
    assert_eq!(r["component_count"], 4);
    assert_eq!(r["batches"][0]["expected_revision"], 0);
    assert_eq!(r["execution_authorized"], false);
    assert_eq!(r["actual_geometry_generated"], false);
    let c = r["batches"][0]["commands"].as_array().unwrap();
    assert_eq!(c[0]["type"], "box");
    assert_eq!(
        c[1]["profile"]["outer"][0],
        json!({"kind":"line","start":[0.25,0.],"end":[1.,0.]})
    );
    assert_eq!(
        c[3]["profile"]["frame"]["origin"],
        json!({"x":8.,"y":1.,"z":0.})
    );
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_architectural_assembly","arguments":p}}),
    ];
    let wire = frames.iter().map(|f| format!("{f}\n")).collect::<String>();
    let (code, out) = invoke("mcp", wire.as_bytes());
    assert_eq!(code, 0);
    let actual: Value =
        serde_json::from_str(out[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(&actual, r);
}
#[test]
fn assembly_partition_and_canonical_family_order() {
    let mut p = assembly_request();
    p["families"][1]["repeats"] =
        json!([{"axis":0,"count":65,"pitch_mm":4000},{"axis":1,"count":2,"pitch_mm":6000}]);
    let (code, r) = invoke("prepare-assembly", p.to_string().as_bytes());
    assert_eq!(code, 0);
    let r = &r[0];
    assert_eq!(r["component_count"], 131);
    let b = r["batches"].as_array().unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(b[0]["commands"].as_array().unwrap().len(), 128);
    assert_eq!(b[1]["commands"].as_array().unwrap().len(), 3);
    assert_eq!(b[1]["expected_revision"], 128);
    assert_eq!(r["multi_batch_atomic"], false);
    p["families"].as_array_mut().unwrap().reverse();
    p["families"][0]["repeats"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let (code, s) = invoke("prepare-assembly", p.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(r, &s[0]);
}
#[test]
fn assembly_fail_closed_on_unknown_evidence_shape_extent_and_authority() {
    let p = assembly_request();
    let reject = |v: &Value| {
        let (code, out) = invoke("prepare-assembly", v.to_string().as_bytes());
        assert_eq!(code, 2, "{out:?}");
        assert!(out[0].get("batches").is_none());
    };
    let mut q = p.clone();
    q["destination"] = json!("current_document");
    reject(&q);
    let mut q = p.clone();
    q["execution_authorized"] = json!(true);
    reject(&q);
    let mut q = p.clone();
    q["families"][0]["claims"] = json!(["missing"]);
    reject(&q);
    let mut q = p.clone();
    q["claims"][0]["basis"] = json!("reported");
    reject(&q);
    let mut q = p.clone();
    q["families"][0]["origin_mm"] = json!([1, 0, 0]);
    reject(&q);
    let mut q = p.clone();
    q["families"][0]["origin_mm"] = json!([1000000000, 0, 0]);
    reject(&q);
    let mut q = p.clone();
    q["families"][1]["shape"]["bottom_width_mm"] = json!(875);
    reject(&q);
    let mut q = p.clone();
    q["families"][0]["shape"] = json!(["box", [1000, 1000, 1000]]);
    reject(&q);
    let mut q = p.clone();
    q["families"][0]["repeats"] = json!([[0, 2, 125]]);
    reject(&q);
    let mut q = p.clone();
    q["families"][1]["key"] = json!("floor");
    reject(&q);
    let wire = p
        .to_string()
        .replacen('{', "{\"schema\":\"tomoai.arch-assembly/1\",", 1);
    assert_eq!(invoke("prepare-assembly", wire.as_bytes()).0, 2);
}

#[test]
fn assembly_plan_keeps_all_components_beyond_the_old_whole_layout_cap() {
    let mut p = assembly_request();
    p["families"][0]["repeats"] =
        json!([{"axis":0,"count":128,"pitch_mm":12500},{"axis":1,"count":128,"pitch_mm":10000}]);
    p["families"][1]["repeats"] = json!([]);
    let (code, out) = invoke("prepare-assembly", p.to_string().as_bytes());
    assert_eq!(code, 0);
    let plan = &out[0];
    assert_eq!(plan["component_count"], 16385);
    assert_eq!(plan["components"].as_array().unwrap().len(), 16385);
    let batches = plan["batches"].as_array().unwrap();
    assert_eq!(batches.len(), 129);
    assert!(batches
        .iter()
        .all(|b| b["commands"].as_array().unwrap().len() <= 128));
    assert_eq!(batches.last().unwrap()["expected_revision"], 16384);
    assert_eq!(plan["multi_batch_atomic"], false);
    assert_eq!(plan["execution_authorized"], false);
}

#[test]
fn decimal_mm_policy_is_explicit_and_does_not_round_source_to_coarse_grid() {
    let mut p = assembly_request();
    p["families"][0]["shape"]["size_mm"] = json!([3660, 20950, 140]);
    p["families"][0]["origin_mm"] = json!([0, 0, 2680]);
    assert_eq!(invoke("prepare-assembly", p.to_string().as_bytes()).0, 2);
    p["schema"] = json!("tomoai.arch-assembly/2");
    assert_eq!(invoke("prepare-assembly", p.to_string().as_bytes()).0, 2);
    p["coordinate_policy"] = json!("integer_mm_to_binary64_m");
    let (code, out) = invoke("prepare-assembly", p.to_string().as_bytes());
    assert_eq!(code, 0, "{out:?}");
    let v = &out[0];
    assert_eq!(v["schema"], "tomoai.arch-assembly-plan/2");
    assert_eq!(v["source_measurement_accuracy_verified"], false);
    let c = &v["batches"][0]["commands"][0];
    assert_eq!(
        [
            c["width"].as_f64(),
            c["depth"].as_f64(),
            c["height"].as_f64()
        ],
        [Some(3.66), Some(20.95), Some(0.14)]
    );
    assert_eq!(c["placement"]["origin"]["z"], 2.68);
    assert_eq!(v["execution_authorized"], false);
    assert!(v["conversion_absolute_error_bound_m"].as_f64().unwrap() <= 1e-10);
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_architectural_assembly","arguments":p}}),
    ];
    let wire = frames.iter().map(|x| format!("{x}\n")).collect::<String>();
    let (code, m) = invoke("mcp", wire.as_bytes());
    assert_eq!(code, 0);
    let value: Value =
        serde_json::from_str(m[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(value, *v);
    p["schema"] = json!("tomoai.arch-assembly/1");
    assert_eq!(invoke("prepare-assembly", p.to_string().as_bytes()).0, 2);
    p["schema"] = json!("tomoai.arch-assembly/2");
    p["coordinate_policy"] = Value::Null;
    assert_eq!(invoke("prepare-assembly", p.to_string().as_bytes()).0, 2);
}

#[test]
fn actual_public_lidar_grid_derives_disjoint_sampled_roof_candidates() {
    let bytes = include_bytes!("../benchmarks/wish/ign-roof-grid/roof-grid.json");
    let source: Value = serde_json::from_slice(bytes).unwrap();
    let (code, out) = invoke("review-roof-grid", bytes);
    assert_eq!(code, 0, "{out:?}");
    let v = &out[0];
    assert_eq!(v["baseline_mm"], 64630);
    assert_eq!(v["valid_cells"], 10715);
    assert_eq!(v["candidate_cells"], 3089);
    assert_eq!(v["small_patch_excluded_cells"], 371);
    assert_eq!(v["rectangles"], 214);
    assert_eq!(v["patches"].as_array().unwrap().len(), 17);
    let mut covered = std::collections::BTreeSet::new();
    let w = source["width"].as_u64().unwrap() as usize;
    let heights = source["surface_mm"].as_array().unwrap();
    for p in v["patches"].as_array().unwrap() {
        let mut count = 0;
        let band = p["band"].as_i64().unwrap();
        for r in p["rectangles"].as_array().unwrap() {
            let a = r
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i.as_u64().unwrap() as usize)
                .collect::<Vec<_>>();
            for y in a[1]..a[3] {
                for x in a[0]..a[2] {
                    let i = y * w + x;
                    assert!(covered.insert(i));
                    let z = heights[i].as_i64().unwrap();
                    assert!(z >= 64630 + 1500);
                    assert_eq!((z - 64630) / 2000, band);
                    count += 1;
                }
            }
        }
        assert_eq!(count, p["cells"].as_u64().unwrap());
    }
    assert_eq!(covered.len(), 3089);
    assert_eq!(v["assembly"]["component_count"], 214);
    assert_eq!(v["source_bytes_verified"], false);
    assert_eq!(v["actual_geometry_generated"], false);
    assert_eq!(v["execution_authorized"], false);
    assert_eq!(v["observed_surface_not_semantic_roof_objects"], true);
}
fn small_roof() -> Value {
    let mut z = vec![Some(64000); 48];
    for (i, h) in [
        (1, 67000),
        (2, 67000),
        (9, 67000),
        (10, 67000),
        (17, 67000),
        (29, 70000),
        (30, 70000),
        (37, 70000),
        (38, 70000),
        (47, 68000),
    ] {
        z[i] = Some(h);
    }
    z[0] = None;
    json!({"schema":"tomoai.roof-grid/1","source":{"source_sha256":"a".repeat(64),"ground_sha256":"b".repeat(64),"footprint_sha256":"c".repeat(64),"source_label":"supplied test raster","vertical_datum":"test datum","transform_label":"sample grid","origin_lambert93_m":[0.,0.],"local_x_direction":[1.,0.],"local_y_direction":[0.,1.]},"width":8,"height":6,"cell_mm":500,"surface_mm":z,"min_patch_cells":4,"threshold_above_median_mm":1500,"band_mm":2000})
}
#[test]
fn roof_connected_regions_keep_nonrectangular_hole_and_mcp_agrees() {
    let p = small_roof();
    let (code, o) = invoke("review-roof-grid", p.to_string().as_bytes());
    assert_eq!(code, 0);
    let v = &o[0];
    assert_eq!(v["candidate_cells"], 9);
    assert_eq!(v["small_patch_excluded_cells"], 1);
    assert_eq!(v["unknown_cells"], 1);
    assert_eq!(v["patches"].as_array().unwrap().len(), 2);
    assert_eq!(v["rectangles"], 3);
    assert_eq!(v["assembly"]["component_count"], 3);
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_review_roof_grid","arguments":p}}),
    ];
    let wire = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (_, m) = invoke("mcp", wire.as_bytes());
    let v2: Value =
        serde_json::from_str(m[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v, &v2);
}
#[test]
fn roof_bad_grid_or_source_refuses_and_rectangular_budget_never_discards_selected_cells() {
    let p = small_roof();
    for (k, v) in [
        ("width", json!(999999999)),
        ("surface_mm", json!([64000])),
        ("source", json!({})),
        ("execution_authorized", json!(true)),
    ] {
        let mut q = p.clone();
        q[k] = v;
        assert_eq!(invoke("review-roof-grid", q.to_string().as_bytes()).0, 2);
    }
    let mut q = p.clone();
    q["source"]["local_y_direction"] = json!([1., 0.]);
    assert_eq!(invoke("review-roof-grid", q.to_string().as_bytes()).0, 2);
    let mut q = p.clone();
    let (w, h) = (160, 80);
    let mut z = vec![Some(64000); w * h];
    // A comb-like connected patch with >256 disjoint rectangles. Background
    // dominates baseline. Program must keep evidence and not publish subset.
    for y in 0..h {
        for x in 0..80 {
            if y % 2 == 0 || x % 2 == 0 {
                z[y * w + x] = Some(68000);
            }
        }
    }
    q["width"] = json!(w);
    q["height"] = json!(h);
    q["surface_mm"] = json!(z);
    let (code, o) = invoke("review-roof-grid", q.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(o[0]["assembly_state"], "evidence_only_rectangle_cap");
    assert!(o[0]["assembly"].is_null());
    assert_eq!(o[0]["candidate_cells"], 4800);
}

fn synthetic_facade() -> Value {
    use sha2::{Digest, Sha256};
    let (w, h) = (32usize, 32usize);
    let mut rgb = vec![180u8; w * h * 3];
    for (x0, y0, x1, y1) in [(5, 5, 12, 10), (18, 17, 25, 23)] {
        for y in y0..y1 {
            for x in x0..x1 {
                rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[20, 20, 20]);
            }
        }
    }
    for y in 6..9 {
        for x in 6..9 {
            rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[170, 30, 20]);
        }
    }
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    json!({"schema":"tomoai.facade-observation/1","source_image_sha256":"a".repeat(64),"rgb_sha256":hex(&Sha256::digest(&rgb)),"width":w,"height":h,"rgb_hex":hex(&rgb),
      "calibration":{"corners_px":[[0,0],[31,0],[31,31],[0,31]],"rectified_width":w,"rectified_height":h,"basis":"manual_image_plane_estimate"},
      "facade":{"orientation":"negative_y","origin_mm":[0,0,0],"width_mm":3200,"height_mm":3200,"wall_depth_mm":250,"glass_inset_mm":500,"glass_thickness_mm":125},
      "dark_luma_max":65,"min_region_pixels":4})
}
#[test]
fn image_facade_interprets_pixels_and_builds_real_opening_candidates() {
    let p = synthetic_facade();
    let (code, o) = invoke("review-facade", p.to_string().as_bytes());
    assert_eq!(code, 0, "{o:?}");
    let r = &o[0];
    assert_eq!(r["observed_region_count"], 2);
    assert_eq!(r["candidate_opening_pixels"], 77);
    assert_eq!(r["opaque_pixels"], 1024 - 77);
    assert_eq!(r["color_regions"].as_array().unwrap().len(), 1);
    let mut bounds = Vec::new();
    for x in r["regions"].as_array().unwrap() {
        bounds.push(x["rect"].clone());
    }
    assert!(bounds.contains(&json!([5, 5, 12, 10])) && bounds.contains(&json!([18, 17, 25, 23])));
    let cmds = r["assembly"]["batches"][0]["commands"].as_array().unwrap();
    let window = cmds
        .iter()
        .find(|x| x["id"] == "fa-pane-0000-000-000")
        .unwrap();
    assert_eq!(window["width"], 0.7);
    assert_eq!(window["height"], 0.5);
    assert_eq!(
        window["placement"]["origin"],
        json!({"x":0.5,"y":0.5,"z":2.2})
    );
    // Every opaque body lies completely outside the non-overlapping open
    // rectangles in the facade plane. This validates generated geometry
    // parameters rather than checking a "success" label.
    for wall in cmds
        .iter()
        .filter(|x| x["id"].as_str().unwrap().starts_with("fa-wall"))
    {
        let o = &wall["placement"]["origin"];
        let x = o["x"].as_f64().unwrap();
        let z = o["z"].as_f64().unwrap();
        let xr = x + wall["width"].as_f64().unwrap();
        let zr = z + wall["height"].as_f64().unwrap();
        for (l, b, r, t) in [(0.5, 2.2, 1.2, 2.7), (1.8, 0.9, 2.5, 1.5)] {
            assert!((xr.min(r) - x.max(l)) <= 1e-10 || (zr.min(t) - z.max(b)) <= 1e-10);
        }
    }
    assert_eq!(r["execution_authorized"], false);
    assert_eq!(r["source_png_bytes_verified"], false);
    let mut q = p.clone();
    q["facade"]["orientation"] = json!("positive_x");
    q["facade"]["origin_mm"] = json!([10000, 0, 0]);
    let (code, o) = invoke("review-facade", q.to_string().as_bytes());
    assert_eq!(code, 0);
    let c = o[0]["assembly"]["batches"][0]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == "fa-pane-0000-000-000")
        .unwrap();
    assert_eq!(c["placement"]["origin"]["x"], 9.375);
    assert_eq!(c["placement"]["origin"]["y"], 0.5);
}
#[test]
fn facade_refuses_forged_image_or_degenerate_plane_and_can_use_local_contrast() {
    let p = synthetic_facade();
    for (k, val) in [
        ("rgb_sha256", json!("0".repeat(64))),
        ("rgb_hex", json!("ff")),
        ("width", json!(0)),
        ("execution_authorized", json!(true)),
    ] {
        let mut q = p.clone();
        q[k] = val;
        assert_eq!(invoke("review-facade", q.to_string().as_bytes()).0, 2);
    }
    let mut q = p.clone();
    q["calibration"]["corners_px"] = json!([[0, 0], [31, 0], [0, 31], [31, 31]]);
    assert_eq!(invoke("review-facade", q.to_string().as_bytes()).0, 2);
    let mut q = p.clone();
    q["local_contrast_min"] = json!(18);
    q["dark_luma_max"] = json!(100);
    let (code, o) = invoke("review-facade", q.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(o[0]["image_regions_not_verified_windows"], true);
    assert!(o[0]["observed_region_count"].as_u64().unwrap() >= 2);
}

#[test]
fn periodic_facade_infers_pitch_and_labels_completion_not_measurement() {
    use sha2::{Digest, Sha256};
    let (w, h) = (120usize, 96usize);
    let mut rgb = vec![180u8; w * h * 3];
    // 6 visible vertical bays, 4 horizontal bands; one intentionally weak
    // cell in the repeating image. Geometry completion must be labeled.
    for row in 0..4 {
        for col in 0..6 {
            if row == 1 && col == 2 {
                continue;
            }
            for y in 8 + 20 * row..17 + 20 * row {
                for x in 4 + 16 * col..14 + 16 * col {
                    rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[25, 25, 25]);
                }
            }
        }
    }
    let hex = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let mut p = synthetic_facade();
    p["width"] = json!(w);
    p["height"] = json!(h);
    p["rgb_hex"] = json!(hex(&rgb));
    p["rgb_sha256"] = json!(hex(&Sha256::digest(&rgb)));
    p["calibration"]["corners_px"] = json!([[0, 0], [119, 0], [119, 95], [0, 95]]);
    p["calibration"]["rectified_width"] = json!(w);
    p["calibration"]["rectified_height"] = json!(h);
    p["periodic_grid"] = json!(true);
    p["dark_luma_max"] = json!(75);
    let (code, o) = invoke("review-facade", p.to_string().as_bytes());
    assert_eq!(code, 0, "{o:?}");
    let s = &o[0]["periodic_grid_summary"];
    assert!((15..=17).contains(&s["inferred_pitch_px"].as_u64().unwrap()));
    assert_eq!(s["not_measured_grid"], true);
    assert!(s["repeated_inferred_regions"].as_u64().unwrap() >= 1);
    assert_eq!(o[0]["execution_authorized"], false);
}

#[test]
fn recognized_rich_reference_prompt_enters_source_stage_not_local_window_edit() {
    let prompt = "请根据公开资料把马赛公寓建成可编辑建筑，保留架空柱、楼层、窗洞和屋顶构筑物。";
    let request = json!({"schema":"tomoai.reference-session/1","prompt":prompt});
    let (code, o) = invoke("plan-reference", request.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(o[0]["state"], "needs_evidence_adapter");
    assert_eq!(o[0]["model_calls"], 0);
    assert_eq!(o[0]["network_calls"], 0);
    assert_eq!(o[0]["execution_authorized"], false);
    assert_eq!(
        o[0]["route"]["outcome"]["goal"]["goalKind"],
        "reference_reconstruction"
    );
}
fn reference_data_packet() -> Value {
    let mut facade = synthetic_facade();
    facade["facade"]["origin_mm"] = json!([0, 0, 3250]);
    facade["facade"]["width_mm"] = json!(3200);
    facade["facade"]["height_mm"] = json!(3200);
    json!({"schema":"tomoai.reference-session/1","prompt":"根据公开资料重建参考建筑的可编辑模型","evidence":{
          "subject":"generic independent reference study",
          "frame":{"origin_mm":[0,0,0],"length_mm":3200,"depth_mm":3000,"platform_z_mm":3000,"platform_thickness_mm":250,"roof_z_mm":6450,"roof_thickness_mm":250,"slab_elevations_mm":[5000],"slab_thickness_mm":250,"parapet_height_mm":500,"parapet_thickness_mm":125,
            "supports":{"first_origin_mm":[0,500,0],"count_x":2,"count_y":2,"pitch_x_mm":2000,"pitch_y_mm":1500,"top_width_mm":1000,"bottom_width_mm":500,"depth_mm":500,"height_mm":3000},
            "claims":[{"id":"concept","basis":"explicit_concept_assumption","reference":"controlled study","statement":"Assumed source measurements and frame layout."}],"claim_refs":["concept"]},
          "facades":[facade]}})
}
#[test]
fn reference_session_derives_frame_and_actual_facade_commands_without_family_input() {
    let p = reference_data_packet();
    let (code, o) = invoke("plan-reference", p.to_string().as_bytes());
    assert_eq!(code, 0, "{o:?}");
    let v = &o[0];
    assert_eq!(v["state"], "partial_isolated_plan");
    assert_eq!(v["stage_reports"]["frame_components"], 11);
    assert_eq!(v["recess_protection_mm"]["front"], 625);
    let cs = v["batches"][0]["commands"].as_array().unwrap();
    let slab = cs
        .iter()
        .find(|c| c["id"] == "frame-slab-000-000-000")
        .unwrap();
    assert_eq!(slab["placement"]["origin"]["y"], 0.625);
    assert_eq!(slab["depth"], 2.375);
    assert!(cs.iter().any(|c| c["id"] == "front-fa-pane-0000-000-000"));
    assert_eq!(v["execution_authorized"], false);
    assert_eq!(v["actual_geometry_generated"], false);
    let mut invalid = p.clone();
    invalid["evidence"]["facades"][0]["facade"]["origin_mm"][2] = json!(3100);
    assert_eq!(
        invoke("plan-reference", invalid.to_string().as_bytes()).0,
        2
    );
    let mut invalid = p.clone();
    invalid["evidence"]["facades"]
        .as_array_mut()
        .unwrap()
        .push(p["evidence"]["facades"][0].clone());
    assert_eq!(
        invoke("plan-reference", invalid.to_string().as_bytes()).0,
        2
    );
    let mut invalid = p.clone();
    invalid["evidence"]["raw_commands"] = json!([]);
    assert_eq!(
        invoke("plan-reference", invalid.to_string().as_bytes()).0,
        2
    );
}
#[test]
fn operator_native_runner_wrong_pin_never_creates_output() {
    let p = reference_data_packet();
    let dir = std::env::temp_dir().join(format!("tomo-ai-never-run-{}", std::process::id()));
    assert!(!dir.exists());
    let executable = std::path::Path::new(env!("CARGO_BIN_EXE_tomoai"));
    let mut child = Command::new(executable)
        .arg("run-reference-isolated")
        .arg("--native-cli")
        .arg(executable)
        .args(["--native-sha256", &"0".repeat(64), "--out"])
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(p.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(!dir.exists());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], false);
}

#[test]
fn reference_skill_selected_and_loaded_by_real_cli_and_mcp_without_authority() {
    let p = "根据这三张参考图把参考建筑建成可编辑的模型，并尽可能还原立面和架空层。";
    let (code, out) = invoke("ask", p.as_bytes());
    assert_eq!(code, 0);
    let a = &out[0];
    assert_eq!(a["skill"]["id"], "reference-architecture-modeling");
    assert_eq!(a["skill"]["executionAuthorized"], false);
    assert_eq!(a["modelCalls"], 0);
    for p in [
        "把选中的柱沿X轴移动2米",
        "从OSM下载数据给这个场地做白模",
        "解释一下这张照片",
    ] {
        let (code, out) = invoke("ask", p.as_bytes());
        assert_eq!(code, 0);
        assert!(out[0].get("skill").is_none(), "{p}: {:?}", out[0]);
    }
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_ask","arguments":{"input":p}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_get_skill","arguments":{"id":a["skill"]["id"]}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"tomoai_get_skill","arguments":{"id":"third-party-arbitrary-skill"}}}),
        json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"tomoai_get_skill","arguments":{"id":"reference-architecture-modeling","executionAuthorized":true}}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (_, out) = invoke("mcp", data.as_bytes());
    let read = |i: usize| {
        serde_json::from_str::<Value>(out[i]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap()
    };
    let asked = read(1);
    assert_eq!(asked["skill"], a["skill"]);
    let loaded = read(2);
    assert_eq!(loaded["descriptor"], a["skill"]);
    assert_eq!(loaded["stages"].as_array().unwrap().len(), 6);
    assert_eq!(loaded["descriptor"]["version"], "13");
    assert!(loaded["instructions"]
        .as_str()
        .unwrap()
        .contains("TExplode/FJDX"));
    assert!(loaded["instructions"].as_str().unwrap().contains(
        include_str!(
            "../skills/reference-architecture-modeling/references/construction-relationships.md"
        )
        .trim()
    ));
    assert!(loaded["references"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["name"] == "construction-knowledge-schema.md"));
    assert_eq!(
        loaded["stages"][3]["detail_skill"],
        "architectural-detail-modeling"
    );
    assert!(loaded["stages"][3]["detail_validation_required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "actual_support_and_contact"));
    assert_eq!(loaded["execution_authorized"], false);
    assert_eq!(loaded["actual_model_calls"], 0);
    for i in [3, 4] {
        assert!(out[i]["result"]["isError"] == true || out[i]["error"].is_object());
    }
}

#[test]
fn concept_grid_mapping_repositions_geometry_not_observed_pixels() {
    let mut q = synthetic_facade();
    let (_, base) = invoke("review-facade", q.to_string().as_bytes());
    q["facade"]["horizontal_concept_mapping"] = json!({"basis":"source_compatible_grid_concept_not_survey","active_end_px":16,"mapped_active_end_mm":2200});
    let (code, updated) = invoke("review-facade", q.to_string().as_bytes());
    assert_eq!(code, 0, "{updated:?}");
    assert_eq!(base[0]["regions"], updated[0]["regions"]);
    assert_eq!(
        base[0]["candidate_opening_pixels"],
        updated[0]["candidate_opening_pixels"]
    );
    let cmd = updated[0]["assembly"]["batches"][0]["commands"]
        .as_array()
        .unwrap();
    let pane = cmd
        .iter()
        .find(|c| c["id"].as_str().unwrap().starts_with("fa-pane-0000"))
        .unwrap();
    assert_eq!(pane["placement"]["origin"]["x"], 0.688);
    assert_eq!(pane["width"], 0.962);
    assert_eq!(updated[0]["execution_authorized"], false);
    q["facade"]["horizontal_concept_mapping"]["mapped_active_end_mm"] = json!(3200);
    let (code, _) = invoke("review-facade", q.to_string().as_bytes());
    assert_ne!(code, 0);
}

#[test]
fn explicit_tall_band_detail_keeps_pixels_and_builds_three_open_slot_parts_per_observed_bay() {
    use sha2::{Digest, Sha256};
    let (w, h) = (120usize, 96usize);
    let mut rgb = vec![180u8; w * h * 3];
    for row in 0..4 {
        for col in 0..6 {
            let row_height = if row == 2 { 12 } else { 9 };
            for y in 8 + 20 * row..8 + 20 * row + row_height {
                for x in 4 + 16 * col..14 + 16 * col {
                    rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].fill(25);
                }
            }
        }
    }
    let hex = |b: &[u8]| b.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let mut q = synthetic_facade();
    q["width"] = json!(w);
    q["height"] = json!(h);
    q["rgb_hex"] = json!(hex(&rgb));
    q["rgb_sha256"] = json!(hex(&Sha256::digest(&rgb)));
    q["calibration"]["corners_px"] = json!([[0, 0], [119, 0], [119, 95], [0, 95]]);
    q["calibration"]["rectified_width"] = json!(w);
    q["calibration"]["rectified_height"] = json!(h);
    q["periodic_grid"] = json!(true);
    q["dark_luma_max"] = json!(75);
    q["facade"]["width_mm"] = json!(24000);
    q["facade"]["height_mm"] = json!(12000);
    q["facade"]["wall_depth_mm"] = json!(800);
    q["facade"]["glass_inset_mm"] = json!(1000);
    q["facade"]["glass_thickness_mm"] = json!(50);
    q["facade"]["horizontal_concept_mapping"] = json!({"basis":"source_compatible_grid_concept_not_survey","active_end_px":96,"mapped_active_end_mm":20000});
    let (code, a) = invoke("review-facade", q.to_string().as_bytes());
    assert_eq!(code, 0, "{a:?}");
    q["facade"]["visual_detail_concept"] = json!({"policy":"tallest_observed_band_concept_only","parapet_height_mm":300,"parapet_depth_mm":100,"web_mm":40});
    let (code, b) = invoke("review-facade", q.to_string().as_bytes());
    assert_eq!(code, 0, "{b:?}");
    assert_eq!(a[0]["regions"], b[0]["regions"]);
    let d = b[0]["concept_detail_rows"].as_array().unwrap();
    // The original periodic detector can discard weak/cropped detections.
    // Detail synthesis must cover exactly the previously admitted tallest
    // row, not fill the sixth unseen hypothetical region.
    let mut rows = std::collections::BTreeMap::<(u64, u64), usize>::new();
    for region in a[0]["regions"].as_array().unwrap() {
        if region["repeated_inferred"] == true {
            continue;
        }
        let t = region["rect"][1].as_u64().unwrap();
        let b = region["rect"][3].as_u64().unwrap();
        *rows.entry((t, b)).or_default() += 1;
    }
    let tallest = rows.keys().map(|(t, b)| b - t).max().unwrap();
    let expected = rows
        .iter()
        .filter(|((t, b), _)| b - t == tallest)
        .map(|(_, n)| *n)
        .max()
        .unwrap();
    assert!((5..=6).contains(&expected));
    assert_eq!(d.len(), expected);
    assert_eq!(
        b[0]["assembly"]["component_count"].as_u64().unwrap()
            - a[0]["assembly"]["component_count"].as_u64().unwrap(),
        3 * expected as u64
    );
    for r in d {
        assert_eq!(
            r["upper_slot_z_mm"].as_i64().unwrap() - r["lower_slot_z_mm"].as_i64().unwrap(),
            220
        );
        assert_eq!(r["parapet_depth_mm"], 100);
        assert!(
            r["left_slot_width_mm"].as_i64().unwrap() > 0
                && r["right_slot_width_mm"].as_i64().unwrap() > 0
        );
    }
    assert_eq!(b[0]["execution_authorized"], false);
    q["facade"]["visual_detail_concept"]["parapet_depth_mm"] = json!(800);
    let (code, _) = invoke("review-facade", q.to_string().as_bytes());
    assert_ne!(code, 0);
}

#[test]
fn real_parametric_wall_cli_and_mcp_share_editable_graph_and_strict_override() {
    let request = json!({"schema":"tomoai.parametric-wall-blueprint/1","name":"room","thickness_controls":[{"key":"wall","min_mm":100,"max_mm":400}],"walls":[{"key":"north","start_mm":[0,0],"end_mm":[6000,0],"base_mm":0,"height_mm":3000,"thickness_key":"wall","levels_mm":[0,3300]}]});
    let (code, out) = invoke(
        "prepare-parametric-wall-blueprint",
        request.to_string().as_bytes(),
    );
    assert_eq!(code, 0);
    assert_eq!(
        out[0]["wall_bindings"][0]["symmetric_offset_each_side_mm"],
        120.
    );
    assert_eq!(out[0]["actual_geometry_generated"], false);
    let mut bad = request.clone();
    bad["overrides_mm"] = json!({"wall":999});
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_prepare_parametric_wall_blueprint","arguments":request}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_prepare_parametric_wall_blueprint","arguments":bad}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (_, mcp) = invoke("mcp", data.as_bytes());
    let graph: Value =
        serde_json::from_str(mcp[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(graph, out[0]);
    assert!(mcp[2]["result"]["isError"] == true || mcp[2]["error"].is_object());
}

#[test]
fn weak_chroma_growth_does_not_change_openings_or_remove_existing_strict_region() {
    let mut p = synthetic_facade();
    let (code, a) = invoke("review-facade", p.to_string().as_bytes());
    assert_eq!(code, 0);
    p["expand_supported_color"] = json!(true);
    let (code, b) = invoke("review-facade", p.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(a[0]["regions"], b[0]["regions"]);
    assert_eq!(
        a[0]["candidate_opening_pixels"],
        b[0]["candidate_opening_pixels"]
    );
    assert_eq!(a[0]["opaque_rectangles"], b[0]["opaque_rectangles"]);
    assert_eq!(
        b[0]["expanded_color_evidence"]["opening_mask_unchanged_by_weak_chroma"],
        true
    );
    for a in a[0]["color_regions"].as_array().unwrap() {
        let x = a["rect"].as_array().unwrap();
        assert!(b[0]["color_regions"].as_array().unwrap().iter().any(|o| {
            let y = o["rect"].as_array().unwrap();
            o["color"] == a["color"]
                && y[0].as_u64() <= x[0].as_u64()
                && y[1].as_u64() <= x[1].as_u64()
                && y[2].as_u64() >= x[2].as_u64()
                && y[3].as_u64() >= x[3].as_u64()
        }));
    }
}

#[test]
fn migrated_provider_counters_cli_and_mcp_agree_without_network() {
    let p = json!({"schema":"tomoai.provider-usage/1","provider":"anthropic","usage":{"input_tokens":10,"cache_read_input_tokens":8,"output_tokens":3}});
    let (code, o) = invoke("review-provider-usage", p.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(
        o[0]["usage"],
        json!({"source":"provider","input":18,"output":3,"total":21})
    );
    assert_eq!(o[0]["actual_model_calls"], 0);
    assert_eq!(o[0]["execution_authorized"], false);
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_review_provider_usage","arguments":p}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_review_provider_usage","arguments":{"schema":"tomoai.provider-usage/1","provider":"openai","usage":{"prompt_tokens":3,"api_key":"bad"}}}}),
    ];
    let data = frames.iter().map(|v| format!("{v}\n")).collect::<String>();
    let (_, m) = invoke("mcp", data.as_bytes());
    let r: Value =
        serde_json::from_str(m[1]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(r, o[0]);
    assert!(m[2]["result"]["isError"] == true || m[2]["error"].is_object());
}

#[test]
fn desktop_plan_real_transport_box_and_compound_parity() {
    let p = json!({"schema":"tomoai.desktop-plan/1","request_id":"box-1","input":"请做一个长方体，宽4米，进深2米，高3米"});
    let (code, out) = invoke("desktop-plan", p.to_string().as_bytes());
    assert_eq!(code, 0);
    assert_eq!(
        out[0]["handoff"],
        "single_box_requires_native_host_admission"
    );
    assert_eq!(
        out[0]["ask"]["outcome"]["intent"],
        json!({"operation":"simple_box","width_m":4.0,"depth_m":2.0,"height_m":3.0})
    );
    let mut compound = p.clone();
    compound["input"] = json!("box 4x2x3m then move it");
    let frames = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tomoai_desktop_plan","arguments":p}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"tomoai_desktop_plan","arguments":compound}}),
    ];
    let wire = frames.iter().map(|f| format!("{f}\n")).collect::<String>();
    let (_, v) = invoke("mcp", wire.as_bytes());
    let decode = |i: usize| {
        serde_json::from_str::<Value>(v[i]["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap()
    };
    assert_eq!(decode(1), out[0]);
    assert_ne!(
        decode(2)["handoff"],
        "single_box_requires_native_host_admission"
    );
}
