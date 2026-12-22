use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use tomoai_core::{
    associated_wall::{advance, seal, NativeWallCli, WallAction},
    parametric_wall_blueprint::prepare,
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "tomoai-wall-association-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn cp(v: &Value) -> Value {
    serde_json::from_str(v["native_checkpoint"].as_str().unwrap()).unwrap()
}
fn body_raw<'a>(v: &'a Value, id: &str) -> &'a str {
    v["current"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| v["snapshots"][i.as_u64().unwrap() as usize]["archive"].as_str())
        .find(|a| serde_json::from_str::<Value>(a).unwrap()["id"] == id)
        .unwrap()
}
fn body(v: &Value, id: &str) -> Value {
    serde_json::from_str(body_raw(v, id)).unwrap()
}
fn slider(v: &Value, id: &str) -> i64 {
    v["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap()["params"]["value"]["value"]
        .as_f64()
        .unwrap() as i64
}
fn action(t: i64) -> WallAction {
    WallAction::SetThickness {
        control_key: "outer".into(),
        to_mm: t,
    }
}
fn wall_args() -> Value {
    json!({
        "schema":"tomoai.parametric-wall-blueprint/1","name":"walls",
        "thickness_controls":[{"key":"outer","min_mm":100,"max_mm":400,"value_mm":200},{"key":"interior","min_mm":100,"max_mm":400,"value_mm":200}],
        "walls":[
            {"key":"north","start_mm":[6000,0],"end_mm":[0,0],"base_mm":0,"height_mm":3000,"thickness_key":"outer","levels_mm":[0,3300]},
            {"key":"east","start_mm":[9000,1000],"end_mm":[9000,5000],"base_mm":0,"height_mm":3000,"thickness_key":"interior","levels_mm":[0]}
        ]
    })
}
fn native_cli() -> NativeWallCli {
    let path = PathBuf::from(
        std::env::var("TOMOAI_TEST_NATIVE_CLI").expect("set TOMOAI_TEST_NATIVE_CLI to #895 binary"),
    )
    .canonicalize()
    .unwrap();
    NativeWallCli {
        sha256: digest(&fs::read(&path).unwrap()),
        path,
    }
}
fn setup(t: &Temp) -> (Value, Value, String, NativeWallCli) {
    let candidate = prepare(&serde_json::to_vec(&wall_args()).unwrap()).unwrap();
    let native = native_cli();
    let plan = t.file("bake-levels.json");
    let checkpoint = t.file("bake.checkpoint.json");
    fs::write(&plan, candidate["native_bake_plan"].to_string()).unwrap();
    let r = Command::new(&native.path)
        .args(["kernel", "bake-levels"])
        .arg(&plan)
        .arg("--checkpoint-out")
        .arg(&checkpoint)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let receipt = serde_json::from_slice(&r.stdout).unwrap();
    (
        candidate,
        receipt,
        fs::read_to_string(checkpoint).unwrap(),
        native,
    )
}
const DOCUMENT: &str = "0f000000-0000-4010-8010-100000000001";
const INCARNATION: &str = "0f000000-0000-4010-8010-100000000002";
const NORTH: [&str; 2] = ["wall-north-level-00", "wall-north-level-01"];
const PEER: &str = "wall-east-level-00";

#[test]
#[ignore = "requires TOMOAI_TEST_NATIVE_CLI pinned #895"]
fn one_atomic_slider_changes_real_existing_walls_and_cold_history() {
    let t = Temp::new();
    let (candidate, bake, seed, native) = setup(&t);
    let a = t.file("attached.json");
    let c0 = seal(&candidate, &bake, &seed, DOCUMENT, INCARNATION, &native, &a).unwrap();
    let x0 = read(&a);
    let p0 = cp(&x0);
    assert_eq!(c0.epoch, 0);
    assert_eq!(c0.native_revision, 1);
    assert_eq!(slider(&x0, "thickness-outer"), 200);
    let b = t.file("wider.json");
    let c1 = advance(&a, &c0, action(240), &native, &b).unwrap();
    let x1 = read(&b);
    let p1 = cp(&x1);
    assert_eq!(c1.document_id, DOCUMENT);
    assert_eq!(c1.incarnation, INCARNATION);
    assert_eq!(c1.epoch, 1);
    assert_eq!(c1.native_revision, 2);
    assert_eq!(c1.model_calls, 0);
    assert!(!c1.live_desktop_verified);
    assert_eq!(p1["cursor"], 2);
    assert_eq!(p1["edits"][1]["records"].as_array().unwrap().len(), 2);
    assert_eq!(slider(&x1, "thickness-outer"), 240);
    assert_eq!(slider(&x1, "thickness-interior"), 200);
    assert_eq!(body_raw(&p0, PEER), body_raw(&p1, PEER));
    for id in NORTH {
        assert_ne!(body_raw(&p0, id), body_raw(&p1, id));
        let old = body(&p0, id);
        let new = body(&p1, id);
        assert_eq!(old["placement"], new["placement"]);
        for (v, w) in old["vertices"]
            .as_array()
            .unwrap()
            .iter()
            .zip(new["vertices"].as_array().unwrap())
        {
            assert_eq!(v["id"], w["id"]);
            assert_eq!(v["position"]["y"], w["position"]["y"]);
            assert_eq!(v["position"]["z"], w["position"]["z"]);
            assert_eq!(
                w["position"]["x"],
                if v["position"]["x"] == 0. {
                    json!(-0.02)
                } else {
                    json!(0.22)
                }
            );
        }
    }
    let undo = t.file("undo.json");
    let u = advance(&b, &c1, WallAction::Undo, &native, &undo).unwrap();
    let ux = read(&undo);
    assert_eq!(slider(&ux, "thickness-outer"), 200);
    assert_eq!(u.native_revision, 3);
    let redo = t.file("redo.json");
    let r = advance(&undo, &u, WallAction::Redo, &native, &redo).unwrap();
    let rx = read(&redo);
    assert_eq!(slider(&rx, "thickness-outer"), 240);
    assert_eq!(r.native_revision, 4);
    for id in [NORTH[0], NORTH[1], PEER] {
        assert_eq!(body_raw(&cp(&ux), id), body_raw(&p0, id));
        assert_eq!(body_raw(&cp(&rx), id), body_raw(&p1, id));
    }
    let branch = t.file("branch.json");
    let c = advance(&undo, &u, action(220), &native, &branch).unwrap();
    assert_eq!(slider(&read(&branch), "thickness-outer"), 220);
    let refused = t.file("refused.json");
    assert!(advance(&branch, &c, WallAction::Redo, &native, &refused).is_err());
    assert!(!refused.exists());
    let back = t.file("back.json");
    let _ = advance(&redo, &r, action(200), &native, &back).unwrap();
    let back = cp(&read(&back));
    for id in NORTH {
        assert_eq!(body(&p0, id)["vertices"], body(&back, id)["vertices"]);
    }
    assert_eq!(body_raw(&back, PEER), body_raw(&p0, PEER));
    assert_eq!(digest(&fs::read(a).unwrap()), c0.archive_sha256);
}

#[test]
#[ignore = "requires TOMOAI_TEST_NATIVE_CLI pinned #895"]
fn foreign_stale_unsealed_or_odd_slider_cannot_publish() {
    let t = Temp::new();
    let (candidate, bake, seed, native) = setup(&t);
    let dest = t.file("failed.json");
    let mut malformed = bake.clone();
    malformed["outputs"][0]["body_ids"][0] = json!("unrelated");
    assert!(seal(
        &candidate,
        &malformed,
        &seed,
        DOCUMENT,
        INCARNATION,
        &native,
        &dest
    )
    .is_err());
    assert!(!dest.exists());
    let a = t.file("attached.json");
    let c0 = seal(&candidate, &bake, &seed, DOCUMENT, INCARNATION, &native, &a).unwrap();
    let mut bad = c0.clone();
    bad.incarnation = "0f000000-0000-4010-8010-100000000009".into();
    assert!(advance(&a, &bad, action(240), &native, &dest).is_err());
    assert!(!dest.exists());
    assert!(advance(&a, &c0, action(241), &native, &dest).is_err());
    assert!(!dest.exists());
    assert!(advance(&a, &c0, action(450), &native, &dest).is_err());
    assert!(!dest.exists());
    let mut altered = read(&a);
    altered["graph"]["wires"][0]["from_node"] = json!("bogus");
    let corrupt = t.file("modified.json");
    fs::write(&corrupt, altered.to_string()).unwrap();
    assert!(advance(&corrupt, &c0, action(240), &native, &dest).is_err());
    assert!(!dest.exists());
    fs::write(&dest, b"no clobber").unwrap();
    assert!(advance(&a, &c0, action(240), &native, &dest).is_err());
    assert_eq!(fs::read(&dest).unwrap(), b"no clobber");
}

// The test makes no provider request. Two deterministic local decisions drive
// the real TOMOAI MCP compiler and same-run native isolated draft path.
struct LocalWallHost {
    child: std::process::Child,
    input: std::process::ChildStdin,
    output: std::io::BufReader<std::process::ChildStdout>,
    decisions: usize,
}
impl LocalWallHost {
    fn start() -> Self {
        use std::process::Stdio;
        let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
            .arg("mcp")
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = std::io::BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            decisions: 0,
        }
    }
}
impl Drop for LocalWallHost {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl tomoai_core::agent_loop::LoopHost for LocalWallHost {
    fn mcp(
        &mut self,
        frame: &[u8],
        _: std::time::Instant,
    ) -> tomoai_core::types::Result<Option<Vec<u8>>> {
        use std::io::{BufRead, Write};
        self.input.write_all(frame).unwrap();
        self.input.write_all(b"\n").unwrap();
        self.input.flush().unwrap();
        if serde_json::from_slice::<Value>(frame)
            .unwrap()
            .get("id")
            .is_none()
        {
            return Ok(None);
        }
        let mut r = Vec::new();
        assert!(self.output.read_until(b'\n', &mut r).unwrap() > 0);
        Ok(Some(r))
    }
    fn allow_provider_payload(&mut self, _: &[u8]) -> bool {
        true
    }
    fn infer(
        &mut self,
        frame: &[u8],
        _: std::time::Instant,
        _: usize,
    ) -> tomoai_core::types::Result<Vec<u8>> {
        let turn: Value = serde_json::from_slice(frame).unwrap();
        self.decisions += 1;
        let decision = match self.decisions {
            1 => json!({"type":"call","tool":"parametric_wall_blueprint","arguments":wall_args()}),
            2 => {
                let last = turn["observations"].as_array().unwrap().last().unwrap();
                assert_eq!(last["observation"]["wall_count"], 2);
                json!({"type":"finish","receipt_id":last["receipt_id"]})
            }
            _ => panic!("unexpected provider attempt"),
        };
        Ok(serde_json::to_vec(&decision).unwrap())
    }
}
fn command_json(args: &[&str], input: Option<&Value>) -> (std::process::ExitStatus, Value) {
    use std::{io::Write, process::Stdio};
    let mut run = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = run.stdin.take().unwrap();
    if let Some(v) = input {
        let b = serde_json::to_vec(v).unwrap();
        if let Err(e) = stdin.write_all(&b) {
            // A refused flag can end the process before it reads stdin.
            assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe);
        }
    }
    drop(stdin);
    let out = run.wait_with_output().unwrap();
    let json = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status, json)
}

#[test]
#[ignore = "requires TOMOAI_TEST_NATIVE_CLI pinned #895"]
fn published_agent_wall_cli_seals_same_bake_and_confirms_one_edit() {
    use tomoai_core::agent_loop::{run_loop, End, Journal, PrepareTool};

    let t = Temp::new();
    let native = native_cli();
    let draft = t.file("verified-agent-draft");
    let mut journal = Journal::default();
    let mut host = LocalWallHost::start();
    let End::PreparedDraft { receipt_id } = run_loop(
        &mut host,
        "上网搜寻公开资料，根据参考照片重建里斯本罗西奥火车站建筑模型",
        &[PrepareTool::ParametricWallBlueprint],
        &mut journal,
    )
    .unwrap() else {
        panic!("expected a verified compiler plan");
    };
    let report = journal
        .execute_prepared_isolated(receipt_id, &native.path, &native.sha256, &draft)
        .unwrap();
    assert_eq!(host.decisions, 2);
    drop(host);
    assert_eq!(report, read(&draft.join("agent-draft-result.json")));
    assert_eq!(report["state"], "native_wall_blueprint_verified");
    assert_eq!(report["native_receipt"]["created_body_count"], 3);
    assert_eq!(report["binding"]["receipt_id"], receipt_id);
    let cp_path = draft.join("master.checkpoint.json");
    let cp_bytes = fs::read(&cp_path).unwrap();
    assert_eq!(report["checkpoint_sha256"], digest(&cp_bytes));

    let s = |p: &Path| p.to_str().unwrap().to_owned();
    let root = s(&draft);
    let pin = s(&native.path);
    let predecessor = t.file("associated.json");
    let successor = t.file("confirmed.json");
    let pred = s(&predecessor);
    let next = s(&successor);
    let seal_args = [
        "agent-wall-associate",
        "--draft-root",
        &root,
        "--document-id",
        DOCUMENT,
        "--incarnation",
        INCARNATION,
        "--native-cli",
        &pin,
        "--native-sha256",
        &native.sha256,
        "--out",
        &pred,
    ];
    let receipt_path = draft.join("agent-draft-result.json");
    let genuine_receipt = fs::read(&receipt_path).unwrap();
    for digest_key in ["checkpoint_sha256", "plan_sha256"] {
        let mut altered = report.clone();
        if digest_key == "checkpoint_sha256" {
            altered[digest_key] = json!("0".repeat(64));
        } else {
            altered["binding"][digest_key] = json!("0".repeat(64));
        }
        fs::write(&receipt_path, altered.to_string()).unwrap();
        let (status, refused) = command_json(&seal_args, None);
        assert_eq!(status.code(), Some(2), "{digest_key}: {refused}");
        assert!(
            !predecessor.exists(),
            "{digest_key} bypassed native draft binding"
        );
    }
    fs::write(&receipt_path, genuine_receipt).unwrap();
    let (status, claim) = command_json(&seal_args, None);
    assert!(status.success(), "{claim}");
    assert_eq!(claim["document_id"], DOCUMENT);
    assert_eq!(claim["incarnation"], INCARNATION);
    assert_eq!(claim["native_revision"], 1);
    assert_eq!(claim["model_calls"], 0);
    let before_bytes = fs::read(&predecessor).unwrap();
    assert_eq!(claim["archive_sha256"], digest(&before_bytes));
    let before = read(&predecessor);
    assert_eq!(
        before["native_checkpoint"].as_str().unwrap().as_bytes(),
        cp_bytes
    );
    assert_eq!(
        before["graph"],
        read(&draft.join("editable.blueprint.json"))
    );
    assert_eq!(slider(&before, "thickness-outer"), 200);
    let (status, refused) = command_json(&seal_args, None);
    assert_eq!(status.code(), Some(2), "{refused}");
    assert_eq!(fs::read(&predecessor).unwrap(), before_bytes);

    let change = json!({"expected":claim,"action":{"kind":"set_thickness","control_key":"outer","to_mm":240}});
    let mut advance_args = vec![
        "agent-wall-advance",
        "--source",
        &pred,
        "--native-cli",
        &pin,
        "--native-sha256",
        &native.sha256,
        "--out",
        &next,
    ];
    let (status, refused) = command_json(&advance_args, Some(&change));
    assert_eq!(status.code(), Some(2));
    assert!(refused["message"]
        .as_str()
        .unwrap()
        .contains("--confirm-isolated-successor"));
    assert!(!successor.exists());
    assert_eq!(fs::read(&predecessor).unwrap(), before_bytes);

    advance_args.push("--confirm-isolated-successor");
    let (status, updated) = command_json(&advance_args, Some(&change));
    assert!(status.success(), "{updated}");
    assert_eq!(updated["document_id"], claim["document_id"]);
    assert_eq!(updated["incarnation"], claim["incarnation"]);
    assert_eq!(updated["epoch"], 1);
    assert_eq!(updated["native_revision"], 2);
    assert_eq!(updated["model_calls"], 0);
    assert_eq!(updated["live_desktop_verified"], false);
    let successor_bytes = fs::read(&successor).unwrap();
    assert_eq!(updated["archive_sha256"], digest(&successor_bytes));
    let after = read(&successor);
    assert_eq!(slider(&after, "thickness-outer"), 240);
    assert_eq!(slider(&after, "thickness-interior"), 200);
    let (before_native, after_native) = (cp(&before), cp(&after));
    assert_eq!(after_native["cursor"], 2);
    assert_eq!(
        after_native["edits"][1]["records"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        body_raw(&before_native, PEER),
        body_raw(&after_native, PEER)
    );
    for id in NORTH {
        assert_ne!(body_raw(&before_native, id), body_raw(&after_native, id));
        assert_eq!(
            body(&before_native, id)["placement"],
            body(&after_native, id)["placement"]
        );
    }
    let (status, refused) = command_json(&advance_args, Some(&change));
    assert_eq!(status.code(), Some(2), "{refused}");
    assert_eq!(fs::read(&successor).unwrap(), successor_bytes);
    assert_eq!(fs::read(&predecessor).unwrap(), before_bytes);
    assert_eq!(fs::read(&cp_path).unwrap(), cp_bytes);
}

#[test]
#[ignore = "requires pinned native #895"]
fn host_preview_confirm_one_pointer_without_rebuilding_or_replaying() {
    use tomoai_core::wall_ui_session::WallUiSession;
    let t = Temp::new();
    let (c, r, src, n) = setup(&t);
    let seed = t.file("ui-seed.json");
    let a = seal(&c, &r, &src, DOCUMENT, INCARNATION, &n, &seed).unwrap();
    let host =
        WallUiSession::new(&t.file("ui-head"), &seed, a.clone(), n.clone(), [1; 16]).unwrap();
    let other = WallUiSession::new(&t.file("ui-other"), &seed, a.clone(), n, [2; 16]).unwrap();
    let base = host.active_archive().unwrap();
    assert!(host.preview(&a, action(241)).is_err());
    let p = host.preview(&a, action(240)).unwrap();
    assert_eq!(host.active_archive().unwrap(), base);
    assert!(host.preview(&a, action(220)).is_err());
    assert!(other.commit(&p.ticket, &a, true).is_err());
    assert!(host.commit(&p.ticket, &a, false).is_err());
    let candidate = host.preview_archive(&p.ticket, &a).unwrap();
    let results = std::thread::scope(|s| {
        let x = s.spawn(|| host.commit(&p.ticket, &a, true));
        let y = s.spawn(|| host.commit(&p.ticket, &a, true));
        [x.join().unwrap(), y.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    let b = host.active().unwrap();
    assert_eq!(b, p.successor);
    assert_eq!(host.active_archive().unwrap(), candidate);
    assert_eq!(b.document_id, a.document_id);
    assert_eq!(b.incarnation, a.incarnation);
    assert_eq!(b.model_calls, 0);
    assert!(host.preview(&a, action(220)).is_err());
    let xb: Value = serde_json::from_slice(&base).unwrap();
    let yb: Value = serde_json::from_slice(&candidate).unwrap();
    let x = cp(&xb);
    let y = cp(&yb);
    assert_eq!(
        body_raw(&x, "wall-east-level-00"),
        body_raw(&y, "wall-east-level-00")
    );
    let u = host.preview(&b, WallAction::Undo).unwrap();
    let u = host.commit(&u.ticket, &b, true).unwrap();
    let ub: Value = serde_json::from_slice(&host.active_archive().unwrap()).unwrap();
    let rd = host.preview(&u, WallAction::Redo).unwrap();
    let r = host.commit(&rd.ticket, &u, true).unwrap();
    let rb: Value = serde_json::from_slice(&host.active_archive().unwrap()).unwrap();
    for k in [
        "wall-north-level-00",
        "wall-north-level-01",
        "wall-east-level-00",
    ] {
        assert_eq!(body_raw(&cp(&ub), k), body_raw(&x, k));
        assert_eq!(body_raw(&cp(&rb), k), body_raw(&y, k));
    }
    let canceled = host.preview(&r, action(220)).unwrap();
    host.cancel(&canceled.ticket, &r).unwrap();
    assert!(host.commit(&canceled.ticket, &r, true).is_err());
    assert_eq!(host.active().unwrap(), r);
    assert_eq!(other.active_archive().unwrap(), base);
    assert_eq!(fs::read(seed).unwrap(), base);
}
