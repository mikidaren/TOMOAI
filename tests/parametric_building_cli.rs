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
