//! Cold owner case through real native source, staged append, and explicit resume.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn make_drawing(reference: bool) -> Vec<u8> {
    let mut s=String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n9\n");
    for layer in [
        "GRID",
        "G-SHET-NAME",
        "COLU",
        "LEVEL",
        "A-WALL",
        "A-DOOR",
        "A-WINDOW",
        "TABLE",
        "ELEV",
    ] {
        s.push_str(&format!(
            "0\nLAYER\n2\n{layer}\n70\n0\n62\n7\n6\nCONTINUOUS\n"
        ));
    }
    s.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut id = 100;
    let map = |p: [i64; 2], offset: i64| {
        if reference {
            [p[0] + offset, p[1]]
        } else {
            [-p[1] + 25000, p[0] + 18000]
        }
    };
    let offsets: Vec<i64> = if reference { vec![0, 30000] } else { vec![0] };
    for offset in offsets {
        for (a, b, label, lpos) in [
            ([0, -1000], [0, 11000], "1", [0, -1300]),
            ([3000, -1000], [3000, 11000], "2", [3000, -1300]),
            ([7000, -1000], [7000, 11000], "3", [7000, -1300]),
            ([-1000, 0], [8000, 0], "A", [-1300, 0]),
            ([-1000, 4000], [8000, 4000], "B", [-1300, 4000]),
            ([-1000, 10000], [8000, 10000], "C", [-1300, 10000]),
        ] {
            let a = map(a, offset);
            let b = map(b, offset);
            s.push_str(&format!(
                "0\nLINE\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                a[0], a[1], b[0], b[1]
            ));
            id += 1;
            {
                let p = map(lpos, offset);
                s.push_str(&format!(
                    "0\nTEXT\n5\n{id:X}\n8\nGRID\n10\n{}\n20\n{}\n30\n0\n40\n200\n1\n{label}\n",
                    p[0], p[1]
                ));
                id += 1
            }
        }
        let p = map([3000, -2000], offset);
        let title = if reference && offset == 0 {
            "FIRST FLOOR PLAN"
        } else if reference {
            "SECOND FLOOR PLAN"
        } else {
            "FIRST FLOOR COLUMN PLAN"
        };
        s.push_str(&format!(
            "0\nTEXT\n5\n{id:X}\n8\nG-SHET-NAME\n10\n{}\n20\n{}\n30\n0\n40\n200\n1\n{title}\n",
            p[0], p[1]
        ));
        id += 1;
    }
    if !reference {
        // This is independent native source text, never inferred from body bounds.
        for (raw, x, y) in [
            ("Structural level schedule", 41000, -1500),
            ("Main storey number", 40000, 0),
            ("Elevation (m)", 42000, 0),
            ("Structural datum", 42000, 400),
            ("Storey height (m)", 44000, 0),
            ("-0.20", 41500, 1000),
            ("1", 40000, 1500),
            ("2.70", 43500, 1500),
            ("2.50", 41500, 2000),
            ("2", 40000, 2500),
            ("2.8", 43500, 2500),
            ("5.30", 41500, 3000),
        ] {
            s.push_str(&format!(
                "0\nTEXT\n5\n{id:X}\n8\nLEVEL\n10\n{x}\n20\n{y}\n30\n0\n40\n200\n1\n{raw}\n"
            ));
            id += 1;
        }
        for i in 0..6i64 {
            let x = (i % 8) * 750 + 100;
            let y = (i / 8) * 1300 + 100;
            let size = if i == 40 { 100 } else { 100 + i * 10 };
            s.push_str(&format!(
                "0\nLWPOLYLINE\n5\n{id:X}\n8\nCOLU\n90\n4\n70\n1\n"
            ));
            id += 1;
            if i == 0 {
                s.push_str("43\n20\n");
            }
            for p in [[x, y], [x + size, y], [x + size, y + 100], [x, y + 100]] {
                let p = map(p, 0);
                s.push_str(&format!("10\n{}\n20\n{}\n", p[0], p[1]));
            }
        }
    }
    if reference {
        // Independent two source elevation-marker columns and actual scheduled
        // wall jamb gap. All dimensions are authored drawing evidence.
        for x in [48000, 53000] {
            for (raw, z) in [
                ("0.000 (first floor)", 0),
                ("2.700 (second floor)", 2700),
                ("5.500 (roof)", 5500),
            ] {
                s.push_str(&format!(
                    "0\nTEXT\n5\n{id:X}\n8\nELEV\n10\n{x}\n20\n{}\n30\n0\n40\n120\n1\n{raw}\n",
                    10000 + z
                ));
                id += 1;
            }
        }
        for (a, b, l) in [
            ([500, 1000], [1800, 1000], "A-WALL"),
            ([1800, 1000], [1800, 1200], "A-WALL"),
            ([1800, 1200], [500, 1200], "A-WALL"),
            ([500, 1200], [500, 1000], "A-WALL"),
            ([2700, 1000], [4500, 1000], "A-WALL"),
            ([4500, 1000], [4500, 1200], "A-WALL"),
            ([4500, 1200], [2700, 1200], "A-WALL"),
            ([2700, 1200], [2700, 1000], "A-WALL"),
            // Separate window gap with actual jambs and a scheduled width.
            // Its sill is deliberately not present in the source.
            ([500, 3000], [1800, 3000], "A-WALL"),
            ([1800, 3000], [1800, 3200], "A-WALL"),
            ([1800, 3200], [500, 3200], "A-WALL"),
            ([500, 3200], [500, 3000], "A-WALL"),
            ([3000, 3000], [4500, 3000], "A-WALL"),
            ([4500, 3000], [4500, 3200], "A-WALL"),
            ([4500, 3200], [3000, 3200], "A-WALL"),
            ([3000, 3200], [3000, 3000], "A-WALL"),
            ([1800, 3100], [3000, 3100], "A-WINDOW"),
            ([10700, 6700], [14300, 6700], "TABLE"),
            ([10700, 6000], [14300, 6000], "TABLE"),
            ([10700, 5300], [14300, 5300], "TABLE"),
        ] {
            s.push_str(&format!(
                "0\nLINE\n5\n{id:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n",
                a[0], a[1], b[0], b[1]
            ));
            id += 1;
        }
        for (xy, raw, l) in [
            ([2250, 1100], "D1", "A-DOOR"),
            ([2400, 3100], "W1", "A-WINDOW"),
            ([11000, 7000], "TYPE", "TABLE"),
            ([12000, 7000], "MARK", "TABLE"),
            ([13000, 7000], "OPENING SIZE", "TABLE"),
            ([13500, 7000], "(mm)", "TABLE"),
            ([11000, 6300], "DOOR", "TABLE"),
            ([12000, 6300], "D1", "TABLE"),
            ([13000, 6300], "900x2100", "TABLE"),
            ([11000, 5600], "WINDOW", "TABLE"),
            ([12000, 5600], "W1", "TABLE"),
            ([13000, 5600], "1200x1100", "TABLE"),
        ] {
            s.push_str(&format!(
                "0\nTEXT\n5\n{id:X}\n8\n{l}\n10\n{}\n20\n{}\n30\n0\n40\n100\n1\n{raw}\n",
                xy[0], xy[1]
            ));
            id += 1;
        }
    }
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s.into_bytes()
}

fn launch(req: &Value) -> Value {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("dxf-reconstruct-case")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(req).unwrap())
        .unwrap();
    let result = c.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}
#[test]
#[ignore = "real frozen native local carrier"]
fn actual_cold_case_pause_resume() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_RECONSTRUCT_CASE_OUT").unwrap());
    let retained = root.join("pipeline/request.json").is_file();
    let case = root.join("case");
    if !retained {
        fs::create_dir(&root).unwrap();

        fs::create_dir_all(case.join("input")).unwrap();
        for (file, reference) in [("architecture.dxf", true), ("structure.dxf", false)] {
            fs::write(case.join("input").join(file), make_drawing(reference)).unwrap();
        }
        fs::write(case.join("instruction.md"),"Drawing units: mm. Architectural DXF origin: (0, 0) mm. Positive X from axis 1 to axis 3, spacing 7 m. Positive Y from axis A to axis C, spacing 10 m.
First floor plan. Ground finished floor elevation: 0 m.").unwrap();
    }
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let export_native = PathBuf::from(std::env::var_os("TOMOAI_IFC_NATIVE").unwrap());
    let mut req = json!({"schema":"tomoai.dxf-reconstruct-case-request/1","case_root":case,"out":root.join("pipeline"),"native":native,"native_sha256":hash(&native),"axis_match_tolerance_mm":1,"allow_isolated_draft":true,"stop_after_stage":"sources"});
    req["adjustable_window_sill_concept_mm"] = json!(900);
    req["export_native"] = json!(export_native);
    req["export_native_sha256"] = json!(hash(&export_native));
    if !retained {
        let initial = launch(&req);
        fs::write(
            root.join("initial.json"),
            serde_json::to_vec_pretty(&initial).unwrap(),
        )
        .unwrap();
        assert_eq!(
            initial["state"], "case_paused_at_completed_stage",
            "{initial}"
        );
        let pipeline = root.join("pipeline");
        let source_bytes = fs::read(pipeline.join("sources/result.json")).unwrap();
        let replay = launch(&req);
        assert_eq!(replay["state"], "case_paused_at_completed_stage");
        assert_eq!(replay["reused_stage_count"], 1);
        assert_eq!(replay["stages"], initial["stages"]);
        assert!(!pipeline.join("registration.json").exists());
        assert_eq!(
            fs::read(pipeline.join("sources/result.json")).unwrap(),
            source_bytes,
            "replaying a pause must not rerun the source carrier"
        );
        let source_result: Value = serde_json::from_slice(&source_bytes).unwrap();
        assert_eq!(
            source_result["registration_state"],
            "nominal_candidates_ready"
        );
        req["stop_after_stage"] = json!("registration");
        let registered = launch(&req);
        assert_eq!(registered["state"], "case_paused_at_completed_stage");
        assert_eq!(registered["stages"], initial["stages"]);
        assert_eq!(registered["ifc_export_performed"], false);
        assert!(!pipeline.join("vertical-plan.json").exists());
    }
    req.as_object_mut().unwrap().remove("stop_after_stage");
    if root.join("pipeline/ifc.json").is_file() {
        req["retry_failed_ifc"] = json!(true);
    }
    let next = launch(&req);
    fs::write(
        root.join("continued.json"),
        serde_json::to_vec_pretty(&next).unwrap(),
    )
    .unwrap();
    assert!(next["reused_stage_count"].as_u64().unwrap() >= 1);
    assert_eq!(next["state"], "source_bound_partial_ifc_ready", "{next}");
    assert!(
        next["native_head"]["logical_component_count"]
            .as_u64()
            .unwrap()
            >= 6
    );
    assert!(next["ifc"]["receipt"]["actual_ifc_exported"] == true);
    assert_eq!(next["ifc"]["receipt"]["linked_openings"], 1);
    let notices = next["design_confirmation_notices"].as_array().unwrap();
    let notice = notices
        .iter()
        .find(|n| n["kind"] == "adjustable_window_sill_concept")
        .expect("actual source window notice must survive case aggregation");
    assert_eq!(notice["classification"], "evidence_insufficient");
    assert_eq!(notice["nominal_sill_mm"], 900);
    assert_eq!(notice["actual_sill_verified"], false);
    assert_eq!(notice["confirmation_required"], true);
    assert!(notice["actual_instance_label"].is_object());
    assert!(notice["actual_source_schedule"].is_object());
    let source_stage = notice["source_stage"].as_str().unwrap();
    assert!(source_stage.starts_with("concept-"));
    let stage = next["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["stage"] == source_stage)
        .unwrap();
    let stage_path = Path::new(stage["receipt_path"].as_str().unwrap());
    assert_eq!(hash(stage_path), stage["receipt_sha256"].as_str().unwrap());
    let component: Value = serde_json::from_slice(&fs::read(stage_path).unwrap()).unwrap();
    let original = component["design_confirmation_notices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["source_component_candidate_id"] == notice["source_component_candidate_id"])
        .unwrap();
    for (key, value) in original.as_object().unwrap() {
        assert_eq!(&notice[key], value, "raw source notice field {key}");
    }
    let again = launch(&req);
    fs::write(
        root.join("cold-reuse.json"),
        serde_json::to_vec_pretty(&again).unwrap(),
    )
    .unwrap();
    assert_eq!(again["native_head"], next["native_head"]);
    assert_eq!(
        again["design_confirmation_notices"],
        next["design_confirmation_notices"]
    );
    assert_eq!(hash(stage_path), stage["receipt_sha256"].as_str().unwrap());
    assert_eq!(
        again["reused_stage_count"],
        next["stages"].as_array().unwrap().len()
    );
    for row in ["architecture.dxf", "structure.dxf"] {
        assert_eq!(
            fs::read(case.join("input").join(row)).unwrap(),
            make_drawing(row == "architecture.dxf")
        );
    }
}
#[test]
#[ignore = "real frozen native local carrier"]
fn actual_host_bound_case_mcp_start_read_continue() {
    use std::time::{Duration, Instant};
    use tomoai_core::{
        dxf_case_mcp::{DxfCaseBinding, DxfCaseSession, DxfCaseSource, TOOL},
        mcp::LocalAgentMcp,
    };
    let root = PathBuf::from(std::env::var_os("TOMOAI_CASE_AGENT_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let arch = root.join("selected-a.dxf");
    let structure = root.join("selected-b.dxf");
    fs::write(&arch, make_drawing(true)).unwrap();
    fs::write(&structure, make_drawing(false)).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let export_native = PathBuf::from(std::env::var_os("TOMOAI_IFC_NATIVE").unwrap());
    let binding = || {
        DxfCaseBinding {
        architecture: DxfCaseSource { path: arch.clone(), sha256: hash(&arch) },
        structure: DxfCaseSource { path: structure.clone(), sha256: hash(&structure) },
        instruction: "Architectural DXF origin: (0, 0) mm. Positive X from axis 1 to axis 3, spacing 7 m. Positive Y from axis A to axis C, spacing 10 m. First floor plan. Ground finished floor elevation: 0 m.".into(),
        shared_units: Some("mm".into()),
        native: native.clone(), native_sha256: hash(&native),
        export_native: Some((export_native.clone(), hash(&export_native))),
        out: root.join("isolated"), axis_match_tolerance_mm: 1.,
        source_time_budget_seconds: 120,
        adjustable_window_sill_concept_mm: Some(900),
        allow_isolated_draft:true, allow_local_preview:true,
    }
    };
    let rpc = |mcp: &mut LocalAgentMcp, id: u32, method: &str, params: Value| {
        let raw =
            serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
                .unwrap();
        serde_json::from_slice::<Value>(
            &mcp.exchange(&raw, Instant::now() + Duration::from_secs(30))
                .unwrap()
                .unwrap(),
        )
        .unwrap()
    };
    let initialize = |mcp: &mut LocalAgentMcp| {
        rpc(
            mcp,
            1,
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"local-source-case-test","version":"1"}}),
        );
        assert!(mcp
            .exchange(
                br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                Instant::now() + Duration::from_secs(30)
            )
            .unwrap()
            .is_none());
        rpc(mcp, 2, "tools/list", json!({}))
    };
    let mut unbound = LocalAgentMcp::default();
    let list = initialize(&mut unbound);
    assert!(!list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == TOOL));
    let mut mcp = LocalAgentMcp::with_dxf_case(DxfCaseSession::open(binding()).unwrap());
    let list = initialize(&mut mcp);
    assert!(list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == TOOL));
    let call = |mcp: &mut LocalAgentMcp, id, args| {
        rpc(mcp, id, "tools/call", json!({"name":TOOL,"arguments":args}))
    };
    let refused = call(
        &mut mcp,
        3,
        json!({"operation":"start","path":"not-a-host-source"}),
    );
    assert_eq!(refused["result"]["isError"], true);
    let start = call(
        &mut mcp,
        4,
        json!({"operation":"start","stop_after":"sources"}),
    );
    assert_eq!(start["result"]["structuredContent"]["state"], "running");
    let wait = |mcp: &mut LocalAgentMcp, from: u32| {
        let cutoff = Instant::now() + Duration::from_secs(180);
        let mut id = from;
        loop {
            let response = call(mcp, id, json!({"operation":"read"}));
            assert_eq!(response["result"]["isError"], false);
            let v = response["result"]["structuredContent"].clone();
            assert!(!v.to_string().contains("selected-a.dxf"));
            assert!(!v.to_string().contains("checkpoint_path"));
            if v["state"] != "running" {
                return v;
            }
            assert!(Instant::now() < cutoff, "actual local case timed out");
            id += 1;
            std::thread::sleep(Duration::from_millis(250));
        }
    };
    let paused = wait(&mut mcp, 5);
    assert_eq!(
        paused["state"], "case_paused_at_completed_stage",
        "{paused}"
    );
    let old = mcp.dxf_case_host_status().unwrap();
    assert_eq!(old["case_summary"]["native_head"], Value::Null);
    let source = &old["case_summary"]["stages"][0];
    let source_path = PathBuf::from(source["receipt_path"].as_str().unwrap());
    let source_sha = hash(&source_path);
    drop(mcp);
    // New agent session, same owner-bound copies and original stage receipt.
    let mut mcp = LocalAgentMcp::with_dxf_case(DxfCaseSession::open(binding()).unwrap());
    initialize(&mut mcp);
    let resumed = call(&mut mcp, 3, json!({"operation":"continue"}));
    assert_eq!(resumed["result"]["structuredContent"]["state"], "running");
    let done = wait(&mut mcp, 4);
    assert_eq!(done["state"], "source_bound_partial_ifc_ready", "{done}");
    assert_eq!(done["provider_calls"], 0);
    assert!(done["design_confirmation_notices"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["confirmation_required"] == true));
    let host = mcp.dxf_case_host_status().unwrap();
    assert_eq!(host["project_write_authorized"], false);
    assert_eq!(host["append_eligible"], true);
    assert!(host["case_summary"]["reused_stage_count"].as_u64().unwrap() >= 1);
    assert_eq!(hash(&source_path), source_sha);
    assert_eq!(
        hash(
            &root
                .join("isolated")
                .join(host["checkpoint_leaf"].as_str().unwrap())
        ),
        host["checkpoint_sha256"]
    );
    assert_eq!(host["native_preview_state"], "captured", "{host}");
    assert_eq!(
        hash(
            &root
                .join("isolated")
                .join(host["preview_leaf"].as_str().unwrap())
        ),
        host["preview_sha256"]
    );
    assert_eq!(fs::read(&arch).unwrap(), make_drawing(true));
    assert_eq!(fs::read(&structure).unwrap(), make_drawing(false));
    fs::write(
        root.join("host-status.json"),
        serde_json::to_vec_pretty(&host).unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("mcp-result.json"),
        serde_json::to_vec_pretty(&done).unwrap(),
    )
    .unwrap();
}
#[test]
#[ignore = "actual localhost scripted provider and real native carriers"]
fn actual_embedded_provider_dxf_case_and_no_key_fallback() {
    use std::{
        io::{BufRead, BufReader, Read},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    use tomoai_core::{
        agent_provider::compatible::{
            CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider, DxfCaseVisualGrant,
        },
        desktop_agent_embedded::{
            DesktopEmbeddedConfig, DesktopSourceContext, EmbeddedDesktopAgentRun,
        },
        desktop_agent_run::DesktopAgentGrant,
        dxf_case_mcp::{DxfCaseBinding, DxfCaseSession, DxfCaseSource, TOOL},
    };
    let root = PathBuf::from(std::env::var_os("TOMOAI_CASE_PROVIDER_OUT").unwrap());
    fs::create_dir(&root).unwrap();
    let arch = root.join("user-selected-a.dxf");
    let structure = root.join("user-selected-b.dxf");
    fs::write(&arch, make_drawing(true)).unwrap();
    fs::write(&structure, make_drawing(false)).unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_CAD_ARCH_NATIVE").unwrap());
    let export_native = PathBuf::from(std::env::var_os("TOMOAI_IFC_NATIVE").unwrap());
    let curl = PathBuf::from(std::env::var_os("TOMOAI_COMPAT_CURL").unwrap());
    let binding = |leaf: &str| {
        DxfCaseBinding{
        architecture:DxfCaseSource{path:arch.clone(),sha256:hash(&arch)},
        structure:DxfCaseSource{path:structure.clone(),sha256:hash(&structure)},
        instruction:"Architectural DXF origin: (0, 0) mm. Positive X from axis 1 to axis 3, spacing 7 m. Positive Y from axis A to axis C, spacing 10 m. First floor plan. Ground finished floor elevation: 0 m.".into(),
        shared_units:Some("mm".into()),
        native:native.clone(),native_sha256:hash(&native),export_native:Some((export_native.clone(),hash(&export_native))),
        out:root.join(leaf),axis_match_tolerance_mm:1.,source_time_budget_seconds:120,
        adjustable_window_sill_concept_mm:Some(900),allow_isolated_draft:true,allow_local_preview:true
    }
    };
    let prompt = "Build an editable architectural model from these two drawings.";
    let visual = std::env::var_os("TOMOAI_CASE_PROVIDER_VISION_TEST").is_some();
    let wire_root = root.join("agent");
    // Independently decode the actual standard data URI delivered to localhost.
    let decode = |uri: &str| {
        let payload = uri.strip_prefix("data:image/png;base64,").unwrap();
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut bytes = Vec::new();
        let mut acc = 0u32;
        let mut bits = 0u32;
        for c in payload.bytes().take_while(|c| *c != b'=') {
            let value = alphabet.iter().position(|b| *b == c).unwrap() as u32;
            acc = (acc << 6) | value;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                bytes.push((acc >> bits) as u8);
            }
        }
        bytes
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for n in 0..if visual { 8 } else { 7 } {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(60)))
                .unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut length = None;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = Some(v.trim().parse::<usize>().unwrap());
                }
            }
            let mut bytes = vec![0; length.unwrap()];
            reader.read_exact(&mut bytes).unwrap();
            let wire: Value = serde_json::from_slice(&bytes).unwrap();
            let content = &wire["messages"][1]["content"];
            let (text, images) = if let Some(parts) = content.as_array() {
                let text = parts.iter().find(|v| v["type"] == "text").unwrap()["text"]
                    .as_str()
                    .unwrap();
                let images = parts
                    .iter()
                    .filter(|v| v["type"] == "image_url")
                    .collect::<Vec<_>>();
                (text, images)
            } else {
                (content.as_str().unwrap(), vec![])
            };
            let frame: Value = serde_json::from_str(text).unwrap();
            assert_eq!(frame["original"], prompt);
            assert_eq!(frame["offers"][0]["tool"], TOOL);
            for forbidden in [
                "user-selected-a.dxf",
                "checkpoint_path",
                "instruction.md",
                "image_path",
                "inventory_pin",
                "source_sha256",
            ] {
                assert!(!text.contains(forbidden));
            }
            let ops = frame["offers"][0]["inputSchema"]["properties"]["operation"]["enum"]
                .as_array()
                .unwrap();
            let actual = &frame["actual_case_status"];
            assert_eq!(ops.iter().any(|v| v == "start"), n == 0);
            let paused = if visual {
                matches!(n, 1 | 2)
            } else {
                matches!(n, 1 | 2)
            };
            assert_eq!(ops.iter().any(|v| v == "continue"), paused);
            assert_eq!(
                ops.iter().any(|v| v == "source_scope_image"),
                visual && n > 0
            );
            assert_eq!(
                ops.iter().any(|v| v == "native_preview_image"),
                visual && n >= 3
            );
            let latest = &frame["latest_tool_result"];
            let expect_image = visual && matches!(n, 1 | 3);
            assert_eq!(images.len(), if expect_image { 1 } else { 0 });
            if expect_image {
                let observation = &frame["visual_observations"][0];
                let pin = observation["image"]["image_sha256"].as_str().unwrap();
                let name = if n == 1 {
                    "source-roi.png"
                } else {
                    "preview.png"
                };
                let prefix = if n == 1 {
                    "source-scope-visual-"
                } else {
                    "preview-"
                };
                let path = fs::read_dir(&wire_root)
                    .unwrap()
                    .filter_map(|e| e.ok())
                    .find_map(|e| {
                        let p = e.path().join(name);
                        (e.file_name().to_string_lossy().starts_with(prefix)
                            && p.is_file()
                            && hash(&p) == pin)
                            .then_some(p)
                    })
                    .unwrap();
                assert_eq!(
                    decode(images[0]["image_url"]["url"].as_str().unwrap()),
                    fs::read(path).unwrap()
                );
                assert_eq!(observation["provider_delivery_verified"], false);
                assert_eq!(observation["measurement_verified"], false);
                if n == 1 {
                    assert_eq!(observation["image"]["kind"], "source_scope_raster");
                    assert!(
                        observation["image"]["rasterized_curve_count"]
                            .as_u64()
                            .unwrap()
                            > 0
                    );
                    assert!(!observation["image"]["label_legend"]
                        .as_array()
                        .unwrap()
                        .is_empty());
                } else {
                    assert_eq!(observation["image"]["kind"], "native_draft_preview");
                }
            }
            // A scripted localhost model intentionally repeats the actual
            // failed Kimi start action. The stage-aware scheduler should
            // still continue real work when the state allows, then stop
            // rather than pay for another duplicate cycle.
            let answer = if visual {
                match n {
                    0 => {
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"start"}})
                    }
                    1 => {
                        assert_eq!(actual["state"], "case_paused_at_completed_stage");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"start"}})
                    }
                    2 => {
                        assert_eq!(latest["state"], "case_tool_refused");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"continue"}})
                    }
                    3 => {
                        assert_eq!(actual["state"], "source_bound_partial_ifc_ready");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"start"}})
                    }
                    4 => {
                        assert_eq!(latest["state"], "case_tool_refused");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"start"}})
                    }
                    5 => {
                        assert_eq!(latest["state"], "no_new_case_evidence");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"registration_catalog","source_id":"architectural"}})
                    }
                    6 => {
                        assert_eq!(latest["state"], "read_only_source_evidence");
                        assert_eq!(actual["state"], "source_bound_partial_ifc_ready");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"start"}})
                    }
                    _ => {
                        assert_eq!(latest["state"], "no_new_case_evidence");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"start"}})
                    }
                }
            } else {
                match n {
                    0 => {
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"start","stop_after":"sources"}})
                    }
                    1 => {
                        assert_eq!(actual["state"], "case_paused_at_completed_stage");
                        let scope = &actual["registration_review"]["sources"][0]["scope_example"];
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"source_scope_image","source_id":scope["source_id"],"scope_id":scope["scope_id"]}})
                    }
                    2 => {
                        assert_eq!(latest["state"], "case_tool_refused");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"continue"}})
                    }
                    3 => {
                        assert_eq!(actual["state"], "source_bound_partial_ifc_ready");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"native_preview_image"}})
                    }
                    4 => {
                        assert_eq!(latest["state"], "case_tool_refused");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"read"}})
                    }
                    5 => {
                        assert_eq!(latest["state"], "source_bound_partial_ifc_ready");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"read"}})
                    }
                    _ => {
                        assert_eq!(latest["state"], "no_new_case_evidence");
                        json!({"type":"call","tool":TOOL,"arguments":{"operation":"read"}})
                    }
                }
            };
            let chunk = json!({"object":"chat.completion.chunk","id":format!("case-{n}"),"model":"fixture","choices":[{"index":0,"delta":{"content":answer.to_string()},"finish_reason":"stop"}]});
            let usage = json!({"object":"chat.completion.chunk","id":format!("case-{n}"),"model":"fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
            let body = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\n{}",body.len(),body).unwrap();
        }
    });
    let config = DesktopEmbeddedConfig {
        native: native.clone(),
        native_sha: hash(&native),
        curl: curl.clone(),
        curl_sha: hash(&curl),
        provider: CompatibleProvider::Local { port },
        model: "fixture".into(),
        pdf: None,
        timeout_seconds: 180,
        max_task_tokens: Some(200_000),
        max_output_tokens: None,
    };
    let grants = DesktopAgentGrant {
        public_text: true,
        public_research: false,
        researched_concept: false,
        isolated_draft: true,
        preview: true,
    };
    let source = DesktopSourceContext {
        document_id: "generic-owner-doc".into(),
        revision: 7,
        selection_ids: vec![],
    };
    let mut worker = if visual {
        EmbeddedDesktopAgentRun::start_dxf_case_with_vision(
            &config,
            &grants,
            source.clone(),
            binding("agent"),
            prompt,
            true,
            false,
            DxfCaseVisualGrant {
                source_images: true,
                native_preview_images: true,
            },
            None,
        )
    } else {
        EmbeddedDesktopAgentRun::start_dxf_case(
            &config,
            &grants,
            source.clone(),
            binding("agent"),
            prompt,
            true,
            false,
        )
    }
    .unwrap();
    let cutoff = Instant::now() + Duration::from_secs(200);
    let mut saw_progress = false;
    let status = loop {
        let v = worker.poll();
        if v["phase"] == "terminal" {
            break v;
        }
        saw_progress |= v["dxf_case_progress"]["state"] == "running";
        assert!(Instant::now() < cutoff);
        thread::sleep(Duration::from_millis(100));
    };
    server.join().unwrap();
    assert!(saw_progress);
    assert!(worker.source_matches(&source));
    assert_eq!(
        status["state"], "isolated_native_draft_verified",
        "{status}"
    );
    assert_eq!(
        status["cli_reported_state"],
        "source_bound_partial_ifc_ready"
    );
    assert_eq!(
        status["case_agent_state"],
        "case_agent_stopped_no_new_evidence"
    );
    assert_eq!(status["provider_mode"], "loopback_response");
    assert_eq!(
        status["provider_boundary_attempts"],
        if visual { 8 } else { 7 }
    );
    assert_eq!(status["reported_tokens"], if visual { 1040 } else { 910 });
    assert_eq!(status["actual_remote_model_calls"], 0);
    assert_eq!(status["project_write_authorized"], false);
    assert_eq!(status["append_eligible"], true);
    assert_eq!(status["native_preview_state"], "captured");
    assert_eq!(
        hash(
            &root
                .join("agent")
                .join(status["preview_leaf"].as_str().unwrap())
        ),
        status["preview_sha256"]
    );
    let report_path = fs::read_dir(root.join("agent"))
        .unwrap()
        .filter_map(|e| e.ok())
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("case-agent-receipt-")
        })
        .unwrap()
        .path();
    let report: Value = serde_json::from_slice(&fs::read(report_path).unwrap()).unwrap();
    assert!(report["provider_http_receipts"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["state"] == "valid_reply"));
    assert_eq!(
        report["mcp_receipts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["actor"] == "model")
            .count(),
        5
    );
    assert_eq!(
        report["mcp_receipts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["actor"] == "host_progress")
            .count(),
        2
    );
    let scheduler = report["scheduler_events"].as_array().unwrap();
    assert_eq!(
        scheduler.iter().filter(|v| v["terminated"] == true).count(),
        1
    );
    assert_eq!(scheduler.len(), if visual { 4 } else { 2 });
    assert_eq!(
        scheduler
            .iter()
            .filter(|v| v["kind"] == "source_visual_stage_pause"
                && v["actual_stage_boundary"] == "sources")
            .count(),
        if visual { 1 } else { 0 }
    );
    assert_eq!(
        report["mcp_receipts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["actor"] == "host_visual_context")
            .count(),
        if visual { 2 } else { 0 }
    );
    let provider = report["provider_http_receipts"].as_array().unwrap();
    let images = provider
        .iter()
        .filter(|r| r["request_image_count"] == 1)
        .collect::<Vec<_>>();
    assert_eq!(images.len(), if visual { 2 } else { 0 });
    if visual {
        assert_eq!(images[0]["case_visual_kind"], "source_scope_raster");
        assert_eq!(images[1]["case_visual_kind"], "native_draft_preview");
        assert_eq!(
            images[1]["request_image_sha256"][0],
            status["preview_sha256"]
        );
    } else {
        assert_eq!(
            report["mcp_receipts"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| r["is_error"] == true)
                .count(),
            2
        );
        assert!(!fs::read_dir(root.join("agent"))
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e
                .file_name()
                .to_string_lossy()
                .starts_with("source-scope-visual-")));
    }
    assert!(status["design_confirmation_notices"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["confirmation_required"] == true));
    fs::write(
        root.join("embedded-status.json"),
        serde_json::to_vec_pretty(&status).unwrap(),
    )
    .unwrap();

    if !visual {
        // No ambient key, no external request. Explicitly authorized deterministic
        // fallback uses the same real engine, not a simulated provider result.
        let mut no_key = CompatibleHost::new(
            CompatibleConfig::new(CompatibleProvider::DeepSeek, "deepseek-chat", None, 120)
                .unwrap()
                .with_task_time_budget_seconds(180)
                .unwrap(),
            curl.clone(),
            hash(&curl),
            true,
            CancelToken::default(),
        )
        .unwrap();
        let fallback = no_key
            .run_dxf_case_agent(
                prompt,
                DxfCaseSession::open(binding("fallback")).unwrap(),
                true,
                true,
                |_| {},
            )
            .unwrap();
        assert_eq!(
            fallback.receipt["state"],
            "explicit_local_deterministic_fallback"
        );
        assert_eq!(fallback.receipt["mode"], "local_only");
        assert_eq!(fallback.receipt["provider_boundary_attempts"], 0);
        assert_eq!(fallback.receipt["actual_remote_model_calls"], 0);
        assert_eq!(
            fallback.receipt["case_status"]["state"],
            "source_bound_partial_ifc_ready"
        );
        assert_eq!(
            fallback.receipt["case_status"]["native_preview_state"],
            "captured"
        );
        fs::write(
            root.join("fallback-status.json"),
            serde_json::to_vec_pretty(&fallback.receipt).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(fs::read(&arch).unwrap(), make_drawing(true));
    assert_eq!(fs::read(&structure).unwrap(), make_drawing(false));
}
