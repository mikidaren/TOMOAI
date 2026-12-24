//! Real CLI entry. Opt-in actual native binary is explicitly pinned.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn recipe(t: i64) -> Value {
    json!({"schema":"tomoai.parametric-building/1","building_key":"generic","basis":"explicit_concept_assumption","unit_centerline_mm":[4000,5000],"wall_thickness_mm":t,"max_wall_thickness_mm":400,"wall_height_mm":2750,"slab_mm":250,"roof_mm":250,"unit_stations_mm":[0,4400],"floors":[[0,1],[1,0]],"variants":[{"opening_x_mm":1250,"opening_width_mm":1250,"opening_sill_mm":0,"opening_height_mm":2000,"rgb":[160,50,70]},{"opening_x_mm":1000,"opening_width_mm":1750,"opening_sill_mm":500,"opening_height_mm":1750,"rgb":[60,90,180]}],"frame_stations_mm":[125,4375,8250],"frame_height_mm":3000,"post_mm":250,"beam_height_mm":250,"deck_mm":250})
}
fn call(mut c: Command, raw: &[u8]) -> Output {
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("actual tomoai CLI");
    let _ = child.stdin.take().unwrap().write_all(raw);
    child.wait_with_output().unwrap()
}
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tomoai"))
}
fn value(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|_| panic!("bad CLI receipt {:?}", String::from_utf8_lossy(&o.stdout)))
}
fn run(raw: &[u8], native: &Path, pin: &str, out: &Path, allow: bool) -> Output {
    let mut c = cli();
    c.arg("run-parametric-building")
        .arg("--native-cli")
        .arg(native)
        .arg("--native-sha256")
        .arg(pin)
        .arg("--out")
        .arg(out);
    if allow {
        c.arg("--allow-isolated-draft");
    }
    call(c, raw)
}
#[test]
fn cli_plan_is_read_only_and_missing_permission_refuses() {
    let raw = serde_json::to_vec(&recipe(240)).unwrap();
    let mut c = cli();
    c.arg("prepare-parametric-building");
    let o = call(c, &raw);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    let v = value(&o);
    assert_eq!(v["schema"], "tomoai.parametric-building-plan/1");
    assert_eq!(v["execution_authorized"], false);
    assert_eq!(v["actual_geometry_generated"], false);
    assert_eq!(
        v["component_layout_plan"]["world_components"]
            .as_array()
            .unwrap()
            .len(),
        41
    );
    let mut c = cli();
    c.arg("prepare-parametric-building");
    let mut bad = recipe(240);
    bad["wall_thickness_mm"] = json!(241);
    assert_eq!(
        call(c, &serde_json::to_vec(&bad).unwrap()).status.code(),
        Some(2)
    );
    let temp = std::env::temp_dir().join(format!(
        "tomoai-parametric-no-permit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert!(!temp.exists());
    let o = run(
        &raw,
        &temp.join("unavailable-native"),
        &"0".repeat(64),
        &temp,
        false,
    );
    assert_eq!(o.status.code(), Some(2));
    assert!(!temp.exists());
    assert!(value(&o)["message"]
        .as_str()
        .unwrap()
        .contains("--allow-isolated-draft"));
}
#[test]
#[ignore = "requires explicit trusted local native CLI binary pin and fresh evidence directory"]
fn actual_parametric_native_cli_two_isolated_builds() {
    let native = PathBuf::from(
        std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").expect("explicit pinned native CLI"),
    );
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").expect("explicit SHA256");
    let root = PathBuf::from(
        std::env::var_os("TOMOAI_BUILDING_WITNESS_OUT").expect("new absolute witness directory"),
    );
    assert!(root.is_absolute() && native.is_absolute() && !root.exists());
    assert_eq!(digest(&std::fs::read(&native).unwrap()), pin);
    std::fs::create_dir(&root).unwrap();
    let raw = serde_json::to_vec(&recipe(240)).unwrap();
    let wrong = root.join("wrong-pin");
    let o = run(&raw, &native, &"0".repeat(64), &wrong, true);
    assert_eq!(o.status.code(), Some(2));
    assert!(!wrong.exists());
    let no = root.join("no-permit");
    let o = run(&raw, &native, &pin, &no, false);
    assert_eq!(o.status.code(), Some(2));
    assert!(!no.exists());
    for t in [240, 200] {
        let raw = serde_json::to_vec(&recipe(t)).unwrap();
        let out = root.join(format!("t{t}"));
        let o = run(&raw, &native, &pin, &out, true);
        assert!(
            o.status.success(),
            "actual native CLI {}: {}",
            t,
            String::from_utf8_lossy(&o.stdout)
        );
        let r = value(&o);
        assert_eq!(r["state"], "isolated_native_document_verified");
        assert_eq!(r["recipe_sha256"], digest(&raw));
        assert_eq!(r["native_cli_sha256"], pin);
        assert_eq!(r["model_calls"], 0);
        assert_eq!(r["project_write_authorized"], false);
        let n = &r["native_result"];
        assert_eq!(n["actual_occurrence_bounds_checked"], 41);
        assert_eq!(n["protected_voids_checked"], 8);
        let d = &n["native_document"];
        assert_eq!(d["source_body_archives_byte_identical"], 20);
        assert_eq!(d["native_definition_count"], 5);
        assert_eq!(d["native_instance_count"], 9);
        assert_eq!(d["native_group_count"], 4);
        assert_eq!(d["native_material_count"], 3);
        let checkpoint = out.join("native/document/master.checkpoint.json");
        let before = std::fs::read(&checkpoint).unwrap();
        assert_eq!(d["native_checkpoint_sha256"], digest(&before));
        let frozen = std::fs::read(out.join("result.json")).unwrap();
        let collision = run(&raw, &native, &pin, &out, true);
        assert_eq!(collision.status.code(), Some(2));
        assert_eq!(std::fs::read(&checkpoint).unwrap(), before);
        assert_eq!(std::fs::read(out.join("result.json")).unwrap(), frozen);
    }
}

#[test]
#[ignore = "explicit trusted original native concept draft, native CLI pin and new isolated output required"]
fn actual_wall_edit_regenerates_only_selected_native_leaves() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).expect(k));
    let draft = path("TOMOAI_BUILDING_EDIT_DRAFT");
    let out = path("TOMOAI_BUILDING_EDIT_OUT");
    let native = path("TOMOAI_BUILDING_NATIVE_CLI");
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let plan = std::fs::read(draft.join("building-plan.json")).unwrap();
    let cp = draft.join("native/document/master.checkpoint.json");
    let original = std::fs::read(&cp).unwrap();
    let rev: Value = serde_json::from_slice(&original).unwrap();
    let rev = rev["revision"].as_u64().unwrap().to_string();
    let call_edit = |allow: bool, out: &Path| {
        let mut c = cli();
        c.arg("edit-parametric-wall-thickness")
            .arg("--draft")
            .arg(&draft)
            .arg("--plan-sha256")
            .arg(digest(&plan))
            .arg("--checkpoint-sha256")
            .arg(digest(&original))
            .arg("--revision")
            .arg(&rev)
            .arg("--thickness-mm")
            .arg("200")
            .arg("--native-cli")
            .arg(&native)
            .arg("--native-sha256")
            .arg(&pin)
            .arg("--out")
            .arg(out);
        if allow {
            c.arg("--allow-isolated-draft");
        }
        c.output().unwrap()
    };
    assert!(!out.exists());
    assert_eq!(call_edit(false, &out).status.code(), Some(2));
    assert!(!out.exists());
    let o = call_edit(true, &out);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    let r = value(&o);
    assert_eq!(
        r["state"],
        "isolated_same_history_parameter_successor_verified"
    );
    assert_eq!(r["selected_native_seed_count"], 13);
    assert_eq!(r["retained_seed_count"], 7);
    assert_eq!(r["native_edit_count"], 13);
    assert_eq!(r["world_occurrences_checked"], 41);
    assert_eq!(r["protected_voids_checked"], 8);
    assert_eq!(r["single_undo"], false);
    assert_eq!(r["new_full_document_generated"], false);
    assert_eq!(r["source_checkpoint_sha256"], digest(&original));
    let after = std::fs::read(out.join("successor.checkpoint.json")).unwrap();
    assert_eq!(r["successor_checkpoint_sha256"], digest(&after));
    assert_eq!(std::fs::read(&cp).unwrap(), original);
    assert_eq!(call_edit(true, &out).status.code(), Some(2));
    assert_eq!(
        std::fs::read(out.join("successor.checkpoint.json")).unwrap(),
        after
    );
}

#[test]
fn advance_requires_explicit_operator_pins_and_isolated_destination() {
    let mut c = cli();
    c.arg("advance-parametric-wall-thickness");
    let o = call(c, b"{}");
    assert_eq!(o.status.code(), Some(2));
}
#[test]
#[ignore = "requires prior actual connected native original and first successor, pinned local native, fresh scratch"]
fn actual_connected_wall_parameter_successor_can_cold_advance_twice() {
    let path = |k: &str| PathBuf::from(std::env::var_os(k).expect(k));
    let orig = path("TOMOAI_CHAIN_ORIGINAL").canonicalize().unwrap();
    let prev = path("TOMOAI_CHAIN_PREVIOUS").canonicalize().unwrap();
    let root = path("TOMOAI_CHAIN_OUT");
    std::fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let native = path("TOMOAI_BUILDING_NATIVE_CLI");
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let h = |p: &Path| digest(&std::fs::read(p).unwrap());
    let stage = |dir: &Path, revision: u64| json!({"dir":dir,"plan_sha256":h(&dir.join("next-building-plan.json")),"checkpoint_sha256":h(&dir.join("successor.checkpoint.json")),"receipt_sha256":h(&dir.join("result.json")),"seed_report_sha256":h(&dir.join("selected-seeds/run-report.json")),"revision":revision});
    let anchor = json!({"dir":orig,"recipe_sha256":h(&orig.join("recipe.json")),"plan_sha256":h(&orig.join("building-plan.json")),"receipt_sha256":h(&orig.join("result.json")),"seed_sha256":h(&orig.join("native/geometry/master.checkpoint.json")),"checkpoint_sha256":h(&orig.join("native/document/master.checkpoint.json")),"revision":49});
    let first = stage(&prev, 59);
    let request = json!({"schema":"tomoai.parametric-wall-advance/1","original":anchor,"stages":[first],"thickness_mm":220});
    let advance = |q: &Value, out: &Path, allow: bool| {
        let mut c = cli();
        c.arg("advance-parametric-wall-thickness")
            .arg("--native-cli")
            .arg(&native)
            .arg("--native-sha256")
            .arg(&pin)
            .arg("--out")
            .arg(out);
        if allow {
            c.arg("--allow-isolated-draft");
        }
        call(c, &serde_json::to_vec(q).unwrap())
    };
    let p49 = orig.join("native/document/master.checkpoint.json");
    let p59 = prev.join("successor.checkpoint.json");
    let b49 = std::fs::read(&p49).unwrap();
    let b59 = std::fs::read(&p59).unwrap();
    let old_receipt = std::fs::read(prev.join("result.json")).unwrap();
    let bad_out = root.join("reject");
    assert_eq!(advance(&request, &bad_out, false).status.code(), Some(2));
    assert!(!bad_out.exists());
    let mut wrong = request.clone();
    wrong["stages"][0]["revision"] = json!(58);
    assert_eq!(advance(&wrong, &bad_out, true).status.code(), Some(2));
    assert!(!bad_out.exists());
    let mut duplicate = request.clone();
    duplicate["stages"]
        .as_array_mut()
        .unwrap()
        .push(first.clone());
    assert_eq!(advance(&duplicate, &bad_out, true).status.code(), Some(2));
    assert!(!bad_out.exists());
    let mut capped = request.clone();
    capped["stages"] = json!(vec![first.clone(); 8]);
    let refused = advance(&capped, &bad_out, true);
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(
        value(&refused)["message"],
        "isolated predecessor chain capacity reached"
    );
    assert!(!bad_out.exists());
    let mut noop = request.clone();
    noop["thickness_mm"] = json!(200);
    assert_eq!(advance(&noop, &bad_out, true).status.code(), Some(2));
    assert!(!bad_out.exists());
    let corrupt_stage = root.join("copied-tampered-stage");
    std::fs::create_dir_all(corrupt_stage.join("selected-seeds")).unwrap();
    for f in [
        "next-building-plan.json",
        "result.json",
        "successor.checkpoint.json",
        "source.checkpoint.json",
        "selected-seed-plan.json",
        "successor.batch.json",
        "selected-seeds/master.checkpoint.json",
        "selected-seeds/run-report.json",
    ] {
        std::fs::copy(prev.join(f), corrupt_stage.join(f)).unwrap();
    }
    let mut tampered = request.clone();
    tampered["stages"][0] = stage(&corrupt_stage, 59);
    let fp = corrupt_stage.join("selected-seed-plan.json");
    std::fs::OpenOptions::new()
        .append(true)
        .open(&fp)
        .unwrap()
        .write_all(b"\n")
        .unwrap();
    assert_eq!(advance(&tampered, &bad_out, true).status.code(), Some(2));
    assert!(!bad_out.exists());
    let out = root.join("t220");
    let r = advance(&request, &out, true);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stdout));
    let v = value(&r);
    for (k, n) in [
        ("source_revision", 59),
        ("successor_revision", 69),
        ("selected_native_seed_count", 10),
        ("retained_seed_count", 6),
        ("world_occurrences_checked", 37),
        ("protected_voids_checked", 8),
        ("native_undo_steps", 10),
    ] {
        assert_eq!(v[k], n, "{k}");
    }
    assert_eq!(v["single_undo"], false);
    assert_eq!(v["new_full_document_generated"], false);
    assert_eq!(v["project_write_authorized"], false);
    assert_eq!(
        std::fs::read(out.join("source.checkpoint.json")).unwrap(),
        b59
    );
    let v220: Value =
        serde_json::from_slice(&std::fs::read(out.join("next-building-plan.json")).unwrap())
            .unwrap();
    assert_eq!(v220["recipe"]["wall_thickness_mm"], 220);
    let read_graph = |p: &Path| -> Value {
        let c: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        let k = c["cursor"].as_u64().unwrap() as usize;
        c["edits"].as_array().unwrap()[..k]
            .iter()
            .rev()
            .find_map(|e| e.get("document").cloned())
            .unwrap()
    };
    let graph59 = read_graph(&p59);
    let p69 = out.join("successor.checkpoint.json");
    let graph69 = read_graph(&p69);
    assert_eq!(graph59["instances"], graph69["instances"]);
    assert_eq!(graph59["groups"], graph69["groups"]);
    assert_eq!(graph59["definitions"], graph69["definitions"]);
    let mut again = request.clone();
    again["stages"]
        .as_array_mut()
        .unwrap()
        .push(stage(&out, 69));
    again["thickness_mm"] = json!(240);
    let stored_request = std::fs::read(out.join("advance-request.json")).unwrap();
    assert_eq!(stored_request, serde_json::to_vec(&request).unwrap());
    assert_eq!(v["advance_request_sha256"], digest(&stored_request));
    let bad_stage = root.join("tampered-advanced-copy");
    std::fs::create_dir_all(bad_stage.join("selected-seeds")).unwrap();
    for f in [
        "next-building-plan.json",
        "result.json",
        "successor.checkpoint.json",
        "source.checkpoint.json",
        "selected-seed-plan.json",
        "successor.batch.json",
        "selected-seeds/master.checkpoint.json",
        "selected-seeds/run-report.json",
        "advance-request.json",
    ] {
        std::fs::copy(out.join(f), bad_stage.join(f)).unwrap();
    }
    let req_path = bad_stage.join("advance-request.json");
    let rec_path = bad_stage.join("result.json");
    let original_receipt = std::fs::read(&rec_path).unwrap();
    for kind in 0..4 {
        std::fs::write(&req_path, &stored_request).unwrap();
        std::fs::write(&rec_path, &original_receipt).unwrap();
        let mut rec: Value = serde_json::from_slice(&original_receipt).unwrap();
        match kind {
            0 => {
                let mut modified = stored_request.clone();
                modified.push(b' ');
                std::fs::write(&req_path, modified).unwrap();
            }
            1 => {
                let mut modified: Value = serde_json::from_slice(&stored_request).unwrap();
                modified["thickness_mm"] = json!(200);
                let raw = serde_json::to_vec(&modified).unwrap();
                rec["advance_request_sha256"] = json!(digest(&raw));
                std::fs::write(&req_path, raw).unwrap();
                std::fs::write(&rec_path, serde_json::to_vec(&rec).unwrap()).unwrap();
            }
            2 => {
                rec["verified_predecessor_chain"]["verified_predecessor_count"] = json!(7);
                std::fs::write(&rec_path, serde_json::to_vec(&rec).unwrap()).unwrap();
            }
            _ => {
                std::fs::remove_file(&req_path).unwrap();
                rec.as_object_mut()
                    .unwrap()
                    .remove("advance_request_sha256");
                rec.as_object_mut()
                    .unwrap()
                    .remove("verified_predecessor_chain");
                std::fs::write(&rec_path, serde_json::to_vec(&rec).unwrap()).unwrap();
            }
        }
        let mut q = again.clone();
        q["stages"][1] = stage(&bad_stage, 69);
        let refused = advance(&q, &bad_out, true);
        assert_eq!(refused.status.code(), Some(2), "case {kind}");
        let expected = match kind {
            0 => "pinned predecessor artifact changed",
            1 | 2 => "prior advance request or predecessor metadata differs",
            _ => "advanced predecessor request receipt missing",
        };
        assert_eq!(value(&refused)["message"], expected, "case {kind}");
        assert!(!bad_out.exists());
    }
    let o240 = root.join("t240-return");
    let r = advance(&again, &o240, true);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stdout));
    let w = value(&r);
    assert_eq!(w["source_revision"], 69);
    assert_eq!(w["successor_revision"], 79);
    assert_eq!(w["single_undo"], false);
    assert_eq!(
        read_graph(&o240.join("successor.checkpoint.json")),
        read_graph(&p49)
    );
    let native_history = |input: &Path, base: u64, undo: bool, label: &str| -> PathBuf {
        let batch = root.join(format!("{label}.batch.json"));
        let dest = root.join(format!("{label}.checkpoint.json"));
        let commands = (0..10)
            .map(|_| json!({"type":if undo{"undo"}else{"redo"}}))
            .collect::<Vec<_>>();
        std::fs::write(&batch,serde_json::to_vec(&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":base,"commands":commands})).unwrap()).unwrap();
        let o = Command::new(&native)
            .args(["kernel", "apply", "--commands"])
            .arg(batch)
            .arg("--checkpoint-in")
            .arg(input)
            .arg("--checkpoint-out")
            .arg(&dest)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let v = value(&o);
        assert_eq!(v["revision"], base + 10);
        dest
    };
    let undo = native_history(&p69, 69, true, "undo-to-200");
    assert_eq!(read_graph(&undo), graph59);
    let redo = native_history(&undo, 79, false, "redo-to-220");
    assert_eq!(read_graph(&redo), graph69);
    assert_eq!(std::fs::read(&p49).unwrap(), b49);
    assert_eq!(std::fs::read(&p59).unwrap(), b59);
    assert_eq!(
        std::fs::read(prev.join("result.json")).unwrap(),
        old_receipt
    );
}

#[test]
fn cold_control_inspection_rejects_non_named_or_wrong_schema_before_native() {
    let mut c = cli();
    c.args([
        "inspect-parametric-wall-controls",
        "--native-cli",
        "/not-a-real-carrier",
        "--native-sha256",
        &"0".repeat(64),
    ]);
    let o = call(c, b"{\"schema\":\"wrong\",\"original\":{},\"stages\":[]}");
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(value(&o)["ok"], false);
}
#[test]
#[ignore = "requires actual P10 isolated chain and pinned native carrier"]
fn actual_cold_controls_recover_two_native_revisions_without_writes() {
    let root = PathBuf::from(std::env::var_os("TOMOAI_CONTROLS_CHAIN_ROOT").unwrap())
        .canonicalize()
        .unwrap();
    let native = PathBuf::from(std::env::var_os("TOMOAI_BUILDING_NATIVE_CLI").unwrap());
    let pin = std::env::var("TOMOAI_BUILDING_NATIVE_SHA256").unwrap();
    let h = |p: &Path| digest(&std::fs::read(p).unwrap());
    let inspect = |q: &Value| {
        let mut c = cli();
        c.arg("inspect-parametric-wall-controls")
            .arg("--native-cli")
            .arg(&native)
            .arg("--native-sha256")
            .arg(&pin);
        call(c, &serde_json::to_vec(q).unwrap())
    };
    for (dir, mm, rev) in [("t220", 220, 69), ("t240-return", 240, 79)] {
        let d = root.join(dir);
        let cp = d.join("successor.checkpoint.json");
        let plan = d.join("next-building-plan.json");
        let receipt = d.join("result.json");
        let req = d.join("advance-request.json");
        let pins = [h(&cp), h(&plan), h(&receipt), h(&req)];
        let entries = std::fs::read_dir(&d).unwrap().count();
        let mut q: Value = serde_json::from_slice(&std::fs::read(&req).unwrap()).unwrap();
        q.as_object_mut().unwrap().remove("thickness_mm");
        q["schema"] = json!("tomoai.parametric-wall-controls/1");
        q["stages"].as_array_mut().unwrap().push(json!({"dir":d,"plan_sha256":pins[1],"checkpoint_sha256":pins[0],"receipt_sha256":pins[2],"seed_report_sha256":h(&d.join("selected-seeds/run-report.json")),"revision":rev}));
        let o = inspect(&q);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        let v = value(&o);
        assert_eq!(v["state"], "verified_isolated_control_state");
        assert_eq!(v["revision"], rev);
        assert_eq!(v["wall_thickness_mm"], mm);
        assert_eq!(v["checkpoint_sha256"], pins[0]);
        assert_eq!(v["plan_sha256"], pins[1]);
        assert_eq!(
            v["slider"],
            json!({"key":"wall_thickness_mm","current_mm":mm,"minimum_mm":20,"maximum_mm":400,"step_mm":2})
        );
        assert_eq!(
            v["advance_availability_scope"],
            "stage_count_only_not_preview_or_permission"
        );
        assert_eq!(
            v["controls_request_sha256"],
            digest(&serde_json::to_vec(&q).unwrap())
        );
        assert_eq!(v["execution_authorized_by_status"], false);
        assert_eq!(v["native_invocations"], 0);
        assert_eq!(v["model_calls"], 0);
        assert_eq!(v["project_write_authorized"], false);
        assert_eq!(v["native_associative_graph_persisted"], false);
        assert_eq!(v["single_native_undo"], false);
        let end = q["stages"].as_array().unwrap().len() - 1;
        q["stages"][end]["revision"] = json!(rev - 1);
        let stale = inspect(&q);
        assert_eq!(stale.status.code(), Some(2));
        assert_eq!(
            value(&stale)["message"],
            "pinned stage receipt or recipe differs"
        );
        assert_eq!([h(&cp), h(&plan), h(&receipt), h(&req)], pins);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), entries);
    }
}
