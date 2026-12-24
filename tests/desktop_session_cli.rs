//! Exercise actual binary with the pilot host-context proposals. No CAD host.
use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn request(case: &str) -> Value {
    let pilot: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    let prompt = pilot["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == case)
        .unwrap()["prompt"]
        .clone();
    json!({"schema":"tomoai.desktop-session/1","request_id":"session-test","input":prompt,
      "capability":{"protocolMajor":1,"hostVersion":"fixture-owner","operations":["array_linear","move","move_mm"],"maxNew":256,"preview":true,"undo":true,"writeAuthorized":true},
      "snapshot":{"session":"fixture-session","document":"fixture-doc","revision":12,"selectionVersion":3,"planeVersion":1,"selectionCount":1,"selectionEditable":true,"selectionExact":true},
      "selection_scope":{"kind":"loose_body","layer_state":"not_applicable"}})
}
fn cli(v: &Value) -> Value {
    let mut p = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("desktop-session")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(v).unwrap())
        .unwrap();
    let o = p.wait_with_output().unwrap();
    assert!(o.status.success());
    let r: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(r["native_preview_present"], false);
    assert_eq!(r["execution_authorized"], false);
    assert_eq!(r["native_invocations"], 0);
    assert_eq!(r["host_context_authenticated"], false);
    assert_eq!(r["model_calls"], 0);
    r
}
#[test]
fn pilot_array_and_move_are_host_preview_proposals() {
    let r = cli(&request("C1"));
    assert_eq!(r["proposal"]["kind"], "host_preview_required");
    assert_eq!(
        r["proposal"]["intent"]["intent"]["total_including_source"],
        8
    );
    assert_eq!(r["proposal"]["summary"]["newCount"], 7);
    assert_eq!(r["proposal"]["summary"]["stepM"], json!([8., 0., 0.]));
    assert_eq!(r["proposal"]["expected_context"]["revision"], 12);
    let r = cli(&request("C4"));
    assert_eq!(r["proposal"]["kind"], "host_preview_required");
    assert_eq!(
        r["proposal"]["summary"]["displacementM"],
        json!([0.6, 0., 0.])
    );
    assert_eq!(r["proposal"]["summary"]["updatedCount"], 1);
}
#[test]
fn pilot_missing_parameters_and_locked_layers_never_offer_write() {
    assert_eq!(
        cli(&request("N1"))["proposal"]["kind"],
        "clarification_required"
    );
    let mut locked = request("C1");
    locked["selection_scope"]["layer_state"] = json!("locked");
    assert_eq!(
        cli(&locked)["proposal"]["fault"]["code"],
        "selection_locked"
    );
    let mut not_undo = request("C1");
    not_undo["capability"]["undo"] = json!(false);
    assert_eq!(
        cli(&not_undo)["proposal"]["fault"]["code"],
        "incompatible_host"
    );
}

#[test]
fn box_and_window_proposals_are_not_native_operations() {
    let mut b = request("C1");
    b["input"] = json!("请做一个长方体，宽4000毫米，进深200厘米，高3米。");
    b["capability"]["operations"] = json!(["simple_box"]);
    b["snapshot"]["selectionCount"] = json!(0);
    b["snapshot"]["selectionEditable"] = json!(false);
    b["snapshot"]["selectionExact"] = json!(false);
    b["selection_scope"]["kind"] = json!("empty");
    let r = cli(&b);
    assert_eq!(r["proposal"]["kind"], "host_preview_required");
    assert_eq!(
        r["proposal"]["intent"],
        json!({"operation":"simple_box","width_m":4.,"depth_m":2.,"height_m":3.})
    );
    assert_eq!(r["proposal"]["summary"]["newCount"], 1);
    assert_eq!(r["proposal"]["summary"]["placementRequiredByHost"], true);
    let mut blocked = b.clone();
    blocked["capability"]["operations"] = json!([]);
    assert_eq!(cli(&blocked)["proposal"]["fault"]["code"], "unsupported");
    blocked = b.clone();
    blocked["capability"]["maxNew"] = json!(0);
    assert_eq!(cli(&blocked)["proposal"]["fault"]["code"], "limit_exceeded");
    blocked = b.clone();
    blocked["snapshot"]["selectionCount"] = json!(1);
    assert_eq!(
        cli(&blocked)["proposal"]["fault"]["code"],
        "selection_required"
    );

    let mut w = request("C1");
    w["input"] = json!("在选中的墙上开窗洞，左距900mm，底距1200mm，宽1500mm，高1500mm");
    w["capability"]["operations"] = json!(["cut_planar_wall_opening_mm"]);
    let p = cli(&w)["proposal"].clone();
    assert_eq!(p["kind"], "host_preview_required");
    assert_eq!(
        p["intent"],
        json!({"operation":"create_planar_wall_opening_mm","schema":"tomoai.intent/1","source":"single_selected_wall","frame":"host_selected_entry_face_left_bottom","left_mm":900,"bottom_mm":1200,"width_mm":1500,"height_mm":1500})
    );
    assert_eq!(p["summary"]["updatedCount"], 1);
    assert_eq!(p["summary"]["newCount"], 0);
    let mut bad = w.clone();
    bad["capability"]["operations"] = json!(["move_opening"]);
    assert_eq!(cli(&bad)["proposal"]["fault"]["code"], "unsupported");
    for (prompt, field) in [
        ("给现有墙开门窗洞", "opening_kind"),
        ("在选中的墙上开窗洞", "left_mm"),
        ("在选中的墙上开窗洞，左距900mm，底距1200mm", "width_mm"),
    ] {
        bad = w.clone();
        bad["input"] = json!(prompt);
        assert_eq!(cli(&bad)["proposal"]["fields"], json!([field]));
    }
    bad = w.clone();
    bad["snapshot"]["selectionCount"] = json!(0);
    assert_eq!(cli(&bad)["proposal"]["fields"], json!(["wall_selection"]));
    for prompt in [
        "给现有墙开门洞",
        "在选中的墙上开窗洞，左距900mm，底距0mm，宽1500mm，高1500mm",
        "在选中的墙上开窗洞，左距900mm，底距1200mm，宽1500mm，高1500mm，再移动墙",
    ] {
        bad = w.clone();
        bad["input"] = json!(prompt);
        assert_ne!(cli(&bad)["proposal"]["kind"], "host_preview_required");
    }
}

#[test]
fn desktop_move_mm_and_actionable_selection_context() {
    let mut q = request("C4");
    let p = cli(&q)["proposal"].clone();
    assert_eq!(
        p["summary"]["nativeBinding"],
        json!({"command":"move_mm","world_displacement_mm":[600,0,0],"body_binding":"host_selected_body","required_owner_operation":"move_mm","fallback_allowed":false})
    );
    q["capability"]["operations"] = json!(["move"]);
    assert_eq!(cli(&q)["proposal"]["fault"]["code"], "unsupported");
    for n in [0, 2] {
        let mut q = request("C1");
        q["snapshot"]["selectionCount"] = json!(n);
        if n == 0 {
            q["selection_scope"]["kind"] = json!("empty");
        }
        let p = cli(&q)["proposal"].clone();
        assert_eq!(p["kind"], "refused");
        assert_eq!(p["fault"]["code"], "selection_required");
        assert!(p["fault"]["message"].as_str().unwrap().contains(if n == 0 {
            "先选择"
        } else {
            "取消其余"
        }));
    }
    let p = cli(&request("N1"))["proposal"].clone();
    assert!(!p["fields"].as_array().unwrap().is_empty());
    assert_eq!(p["next_action"], "resubmit_complete_request");
}

#[test]
fn isolated_parameters_are_review_only_for_ordinary_desktop_host() {
    for (prompt, intent, availability, next) in [
        (
            "把当前隔离建筑墙厚改为200mm",
            json!({"parameter":"wall_thickness","target_mm":200}),
            "isolated_parameter_review_required",
            "inspect_bound_isolated_building_controls",
        ),
        (
            "把当前隔离建筑立面变体2窗洞宽度改为1500毫米",
            json!({"parameter":"opening_width","variant_1based":2,"target_mm":1500}),
            "isolated_parameter_review_required",
            "inspect_bound_isolated_building_controls",
        ),
        (
            "把当前隔离建筑层高改为3125mm",
            json!({"parameter":"floor_to_floor_height","target_mm":3125}),
            "isolated_parameter_review_required",
            "inspect_bound_isolated_building_controls",
        ),
        (
            "把当前隔离建筑开间改为4250mm",
            json!({"parameter":"bay_width","target_mm":4250}),
            "isolated_parameter_review_required",
            "inspect_bound_isolated_building_controls",
        ),
    ] {
        let mut q = request("C4");
        q["input"] = json!(prompt);
        let p = cli(&q)["proposal"].clone();
        assert_eq!(p["kind"], "review_only");
        assert_eq!(p["next_action"], next);
        assert_eq!(
            p["ask"]["outcome"]["intent"],
            json!({"operation":"building_parameter","intent":intent})
        );
        assert_eq!(p["ask"]["outcome"]["availability"], availability);
        assert_eq!(p["ask"]["modelCalls"], 0);
        assert_eq!(p["ask"]["networkCalls"], 0);
        assert_eq!(p["ask"]["hostCalls"], 0);
        assert_eq!(p["ask"]["writeAttempted"], false);
        assert!(p.get("requires").is_none() && p.get("expected_context").is_none());
    }
}
