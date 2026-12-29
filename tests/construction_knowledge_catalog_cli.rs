//! Actual dedicated local CLI processes; source artifacts are not duplicated
//! in this test. No external provider, native writes, or global MCP tools.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};
use tomoai_core::construction_knowledge::catalog::{
    local_host::HOST_SCHEMA,
    local_mcp::{BIND_TOOL, LOCATE_TOOL, LOOKUP_TOOL},
};

const MCP: &str = "construction-knowledge-catalog-mcp";
const SUMMARY: &str = "construction-knowledge-catalog-summary-local";
const PARAMETER: &str = "construction-knowledge-catalog-parameter-local";
const RELATIONSHIP: &str = "construction-knowledge-catalog-relationship-local";
const APPLICATION: &str = "construction-knowledge-catalog-application-local";
const NATIVE: &str = "construction-knowledge-catalog-native-inspect-local";
const FIRST: &str = "fbc5-veneer-cavity";
const OTHER: &str = "fbc5-shaft-stud";
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn file_pin(p: &Path) -> Value {
    let path = p.canonicalize().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    json!({"path":path,"sha256":digest(&bytes)})
}
fn base() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("knowledge/cards/Fundamentals of Building Construction")
}
struct Scratch(PathBuf);
static NEXT: AtomicU64 = AtomicU64::new(0);
impl Scratch {
    fn new() -> Self {
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let prefix = format!("tomoai-catalog-cli-test-{}-{stamp}", std::process::id());
        Self::reserve(&parent, &prefix, || NEXT.fetch_add(1, Ordering::Relaxed))
    }
    fn reserve(parent: &Path, prefix: &str, mut nonce: impl FnMut() -> u64) -> Self {
        assert!(parent.is_absolute());
        // Windows clock granularity is not a unique allocation token.
        // Only own a directory after create_dir succeeds; never delete a collision.
        for _ in 0..128 {
            let p = parent.join(format!("{prefix}-{}", nonce()));
            match std::fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create private test scratch: {e}"),
            }
        }
        panic!("private scratch allocation collision budget exhausted");
    }
    fn manifest(&self, name: &str, h: &Value) -> (PathBuf, String) {
        let p = self.0.join(name);
        let raw = serde_json::to_vec(h).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .unwrap();
        f.write_all(&raw).unwrap();
        (p, digest(&raw))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.0.is_absolute()
            && std::fs::symlink_metadata(&self.0)
                .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
            && std::fs::canonicalize(&self.0).is_ok_and(|p| p == self.0)
        {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
#[test]
fn parallel_scratch_allocation_never_reuses_or_cleans_an_occupied_directory() {
    use std::sync::{Arc, Barrier};
    let parent = Scratch::new();
    let occupied = parent.0.join("collision-1");
    std::fs::create_dir(&occupied).unwrap();
    let sentinel = occupied.join("sentinel");
    std::fs::write(&sentinel, b"must not be overwritten or cleaned").unwrap();
    let mut nonces = [1u64, 2].into_iter();
    let chosen = Scratch::reserve(&parent.0, "collision", || nonces.next().unwrap());
    assert_eq!(chosen.0, parent.0.join("collision-2"));
    drop(chosen);
    assert_eq!(
        std::fs::read(&sentinel).unwrap(),
        b"must not be overwritten or cleaned"
    );
    let barrier = Arc::new(Barrier::new(8));
    let workers = (0..8)
        .map(|_| {
            let root = parent.0.clone();
            let ready = Arc::clone(&barrier);
            std::thread::spawn(move || {
                ready.wait();
                Scratch::reserve(&root, "parallel", || NEXT.fetch_add(1, Ordering::Relaxed))
            })
        })
        .collect::<Vec<_>>();
    let dirs = workers
        .into_iter()
        .map(|t| t.join().unwrap())
        .collect::<Vec<_>>();
    let names = dirs
        .iter()
        .map(|d| d.0.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(names.len(), 8);
    assert!(names.iter().all(|p| p.is_dir()));
    drop(dirs);
    assert!(names.iter().all(|p| !p.exists()));
    assert_eq!(
        std::fs::read(&sentinel).unwrap(),
        b"must not be overwritten or cleaned"
    );
}
fn host() -> Value {
    let b = base();
    let m = file_pin(&b.join("models/manifest.json"));
    json!({"schema":HOST_SCHEMA,"batches":[file_pin(&b.join("cards-01.jsonl"))],"visible_card_ids":[FIRST,OTHER],"detail_selected_card_ids":[FIRST],"model_selections":[{"card_id":FIRST,"manifest":m,"selected_asset":file_pin(&b.join("models/fbc5-veneer-cavity.3dm"))},{"card_id":OTHER,"manifest":m,"selected_asset":null}],"native_inspection":null})
}
fn argv(command: &str, p: &Path, pin: &str, extra: &[&str]) -> Vec<OsString> {
    let mut a = vec![
        command.into(),
        "--host-manifest".into(),
        p.as_os_str().to_owned(),
        "--host-manifest-sha256".into(),
        pin.into(),
    ];
    a.extend(extra.iter().map(|s| OsString::from(*s)));
    a
}
fn invoke(args: &[OsString], input: &[u8]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_empty() {
        c.stdin.take().unwrap().write_all(input).unwrap();
    } else {
        drop(c.stdin.take());
    }
    c.wait_with_output().unwrap()
}
fn good(args: &[OsString]) -> Value {
    let r = invoke(args, b"");
    assert!(
        r.status.success(),
        "expected local CLI success: {}",
        String::from_utf8_lossy(&r.stderr)
    );
    assert!(r.stderr.is_empty());
    serde_json::from_slice(&r.stdout).unwrap()
}
fn refused(args: &[OsString]) -> Value {
    let r = invoke(args, b"");
    assert_eq!(r.status.code(), Some(2));
    let v: Value = serde_json::from_slice(&r.stdout).unwrap();
    assert_eq!(v["ok"], false);
    v
}
fn protocol(method: &str, id: usize, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}
fn frames(calls: Vec<Value>) -> Vec<u8> {
    calls
        .iter()
        .map(|v| format!("{v}\n"))
        .collect::<String>()
        .into_bytes()
}
fn init() -> Vec<Value> {
    vec![
        protocol(
            "initialize",
            1,
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"catalog-cli-fixture","version":"1"}}),
        ),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        protocol("tools/list", 2, json!({})),
    ]
}
fn replies(r: Output) -> Vec<Value> {
    assert!(r.status.success());
    assert!(r.stderr.is_empty());
    std::str::from_utf8(&r.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

#[test]
fn actual_catalog_cli_manifest_and_local_detail_routes_with_scope_refusals() {
    let scratch = Scratch::new();
    let (p, h) = scratch.manifest("host.json", &host());
    let summary = good(&argv(SUMMARY, &p, &h, &[]));
    assert_eq!(summary["card_count"], 49);
    assert_eq!(summary["host_visible_card_count"], 2);
    assert_eq!(summary["model_egress_authorized"], false);
    let app = good(&argv(APPLICATION, &p, &h, &["--card-id", FIRST]));
    assert_eq!(app["host_manifest_sha256"], h);
    assert_eq!(app["construction_order_declared"], false);
    let source = std::fs::read(base().join("cards-01.jsonl")).unwrap();
    let card = source
        .split(|x| *x == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice::<Value>(l).unwrap())
        .find(|c| c["card_id"] == FIRST)
        .unwrap();
    let (role, param) = card["components"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|c| {
            c["parameters"]
                .as_array()
                .unwrap()
                .first()
                .map(|p| (c["role"].as_str().unwrap(), p))
        })
        .unwrap();
    let param = good(&argv(
        PARAMETER,
        &p,
        &h,
        &[
            "--card-id",
            FIRST,
            "--role",
            role,
            "--parameter",
            param["key"].as_str().unwrap(),
        ],
    ));
    assert!(param["quantity"].is_object());
    assert_eq!(param["project_parameter_value"], Value::Null);
    let r = &card["relations"][0];
    let rel = good(&argv(
        RELATIONSHIP,
        &p,
        &h,
        &[
            "--card-id",
            FIRST,
            "--from-role",
            r["from_role"].as_str().unwrap(),
            "--to-role",
            r["to_role"].as_str().unwrap(),
            "--kind",
            r["kind"].as_str().unwrap(),
        ],
    ));
    assert_eq!(rel["relationship"], *r);
    assert_eq!(rel["support_verified"], false);
    assert_eq!(
        refused(&argv(APPLICATION, &p, &h, &["--card-id", OTHER]))["code"],
        "write_not_authorized"
    );
    assert_eq!(
        refused(&argv(NATIVE, &p, &h, &["--card-id", FIRST]))["code"],
        "write_not_authorized"
    );
    refused(&argv(SUMMARY, &p, &"0".repeat(64), &[]));
    refused(&argv(
        APPLICATION,
        &p,
        &h,
        &["--card-id", FIRST, "--approve", "true"],
    ));
}

#[test]
fn actual_dedicated_mcp_stdout_is_bounded_protocol_and_never_global_discovery() {
    let scratch = Scratch::new();
    let h = host();
    let (p, pin) = scratch.manifest("host.json", &h);
    let mut f = init();
    f.push(protocol(
        "tools/call",
        3,
        json!({"name":LOCATE_TOOL,"arguments":{"card_id":FIRST}}),
    ));
    f.push(protocol("tools/call",4,json!({"name":BIND_TOOL,"arguments":{"card_id":FIRST,"asset_sha256":h["model_selections"][0]["selected_asset"]["sha256"]}})));
    f.push(protocol(
        "tools/call",
        5,
        json!({"name":LOOKUP_TOOL,"arguments":{"card_id":FIRST,"path":"model-injected-path"}}),
    ));
    let out = replies(invoke(&argv(MCP, &p, &pin, &[]), &frames(f)));
    assert_eq!(out.len(), 5);
    assert_eq!(out[1]["result"]["tools"].as_array().unwrap().len(), 4);
    assert_eq!(
        out[2]["result"]["structuredContent"]["actual_model_bytes_verified"],
        false
    );
    assert_eq!(
        out[3]["result"]["structuredContent"]["selected_model_sha256"],
        h["model_selections"][0]["selected_asset"]["sha256"]
    );
    assert_eq!(out[4]["result"]["isError"], true);
    let no = invoke(&argv(MCP, &p, &"0".repeat(64), &[]), b"");
    assert_eq!(no.status.code(), Some(2));
    assert!(no.stdout.is_empty());
    assert!(!no.stderr.is_empty());
    let generic = replies(invoke(&["mcp".into()], &frames(init())));
    let tools = generic[1]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().all(|v| !v["name"]
        .as_str()
        .unwrap_or("")
        .starts_with("tomoai_local_catalog_")));
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "explicit pinned actual local native executable needed"]
fn actual_opt_in_native_catalog_cli_stays_read_only() {
    let scratch = Scratch::new();
    let mut h = host();
    let exe = PathBuf::from(
        std::env::var_os("TOMOAI_NATIVE_INSPECTION_EXE").expect("explicit native executable"),
    )
    .canonicalize()
    .unwrap();
    let pin = std::env::var("TOMOAI_NATIVE_INSPECTION_PIN").expect("explicit native pin");
    let output = scratch.0.join("native-inspection");
    h["native_inspection"] = json!({"card_id":FIRST,"executable":{"path":exe,"sha256":pin},"new_private_scratch":output});
    let (p, h) = scratch.manifest("native-host.json", &h);
    assert!(!output.exists());
    assert_eq!(
        refused(&argv(NATIVE, &p, &h, &["--card-id", OTHER]))["code"],
        "write_not_authorized"
    );
    assert!(!output.exists());
    let r = good(&argv(NATIVE, &p, &h, &["--card-id", FIRST]));
    assert_eq!(r["native_import_verified"], false);
    assert_eq!(r["actual_checkpoint_generated"], false);
    assert_eq!(
        r["inspections"][2]["diagnostic_class"],
        "unsupported_standard_user_string_geometry_owner_class"
    );
    assert_eq!(r["host_manifest_sha256"], h);
    refused(&argv(NATIVE, &p, &h, &["--card-id", FIRST]));
}

#[test]
fn parallel_cli_scratch_allocates_distinct_owned_directories() {
    let workers = 8;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(workers));
    let jobs = (0..workers)
        .map(|_| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                let scratch = Scratch::new();
                let marker = scratch.0.join("owner");
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(marker)
                    .unwrap();
                scratch
            })
        })
        .collect::<Vec<_>>();
    let dirs = jobs
        .into_iter()
        .map(|j| j.join().unwrap())
        .collect::<Vec<_>>();
    let paths = dirs
        .iter()
        .map(|d| d.0.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(paths.len(), workers);
    assert!(dirs.iter().all(|d| d.0.join("owner").is_file()));
}

#[test]
fn actual_chinese_tag_selection_and_model_bytes_are_separate_local_steps() {
    const TAGS: &str = "construction-knowledge-catalog-tags-local";
    const LOCATE: &str = "construction-knowledge-catalog-model-locate-local";
    const BIND: &str = "construction-knowledge-catalog-model-bind-local";
    const ID: &str = "building-structures-double-angle-beam";
    let b = Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards/Building Structures");
    let batch = b.join("cards-01.jsonl");
    let original = std::fs::read(&batch).unwrap();
    let rows = original
        .split(|b| *b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_slice::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 25);
    let ids = rows
        .iter()
        .map(|r| r["card_id"].as_str().unwrap())
        .collect::<Vec<_>>();
    let row = rows.iter().find(|r| r["card_id"] == ID).unwrap();
    let scratch = Scratch::new();
    let mut h = json!({"schema":HOST_SCHEMA,"batches":[file_pin(&batch)],"visible_card_ids":ids,"detail_selected_card_ids":[],"model_selections":[],"native_inspection":null});
    let (p, pin) = scratch.manifest("discover.json", &h);
    let mut bad_batch = h.clone();
    bad_batch["batches"][0]["sha256"] = json!("0".repeat(64));
    let (bp, bh) = scratch.manifest("bad-source-pin.json", &bad_batch);
    let duplicate = refused(&argv(
        TAGS,
        &bp,
        &bh,
        &["--limit", "8", "--tag", "角钢", "--tag", " 角钢 "],
    ));
    assert_eq!(duplicate["message"], "duplicate normalized local tag query");
    assert_eq!(
        refused(&argv(TAGS, &bp, &bh, &["--limit", "8", "--tag", "角钢"]))["code"],
        "stale"
    );

    let rights = |r: &Value| {
        assert_eq!(r["rights_status"], "unknown_local_review_only");
        for k in [
            "public_redistribution_authorized",
            "model_egress_authorized",
            "execution_authorized",
        ] {
            assert_eq!(r[k], false, "{k}");
        }
    };
    let tags = good(&argv(TAGS, &p, &pin, &["--limit", "8", "--tag", "角钢"]));
    rights(&tags);
    assert_eq!(tags["total_matches"], 1);
    assert_eq!(tags["detail_selection_authorized"], false);
    assert_eq!(tags["matches"][0]["card_id"], ID);
    assert_eq!(tags["matches"][0]["card_title"], row["title"]);
    assert_eq!(
        tags["matches"][0]["declared_printed_page"],
        row["source"]["printed_page"]
    );
    let detail = ["--card-id", ID];
    for command in [LOCATE, BIND] {
        assert_eq!(
            refused(&argv(command, &p, &pin, &detail))["code"],
            "write_not_authorized"
        );
    }
    assert_eq!(
        refused(&argv(APPLICATION, &p, &pin, &detail))["code"],
        "limit_exceeded"
    );
    h["detail_selected_card_ids"] = json!([ID]);
    h["model_selections"] = json!([{"card_id":ID,"manifest":file_pin(&b.join("models/manifest.json")),"selected_asset":null}]);
    let (q, qp) = scratch.manifest("locate.json", &h);
    let l = good(&argv(LOCATE, &q, &qp, &detail));
    rights(&l);
    assert_eq!(
        l["model_label"],
        "building-structures-double-angle-beam.3dm"
    );
    assert_eq!(l["actual_model_bytes_verified"], false);
    assert_eq!(l["native_readback_verified"], false);
    assert_eq!(
        refused(&argv(BIND, &q, &qp, &detail))["code"],
        "write_not_authorized"
    );
    let asset = b.join("models/building-structures-double-angle-beam.3dm");
    let before = std::fs::read(&asset).unwrap();
    let asset_pin = file_pin(&asset);
    assert_eq!(l["producer_declared_model_sha256"], asset_pin["sha256"]);
    assert_eq!(l["producer_declared_model_bytes"], before.len());
    h["model_selections"][0]["selected_asset"] = asset_pin;
    let (r, rp) = scratch.manifest("bind.json", &h);
    let v = good(&argv(BIND, &r, &rp, &detail));
    rights(&v);
    assert_eq!(
        v["state"],
        "declared_identity_and_selected_model_bytes_matched"
    );
    assert_eq!(
        v["selected_model_sha256"],
        l["producer_declared_model_sha256"]
    );
    assert_eq!(v["selected_model_bytes"], before.len());
    for k in [
        "native_readback_verified",
        "geometry_imported",
        "role_geometry_verified",
    ] {
        assert_eq!(v[k], false, "{k}");
    }
    let other = ids.iter().copied().find(|x| *x != ID).unwrap();
    assert_eq!(
        refused(&argv(BIND, &r, &rp, &["--card-id", other]))["code"],
        "write_not_authorized"
    );
    h["model_selections"][0]["selected_asset"]["sha256"] = json!("0".repeat(64));
    let (w, wp) = scratch.manifest("bad-asset.json", &h);
    let still_locator = good(&argv(LOCATE, &w, &wp, &detail));
    assert_eq!(still_locator["actual_model_bytes_verified"], false);
    refused(&argv(BIND, &w, &wp, &detail));
    refused(&argv(
        BIND,
        &r,
        &rp,
        &["--card-id", ID, "--approve", "true"],
    ));
    assert_eq!(std::fs::read(batch).unwrap(), original);
    assert_eq!(std::fs::read(asset).unwrap(), before);
}

#[test]
fn actual_local_catalog_help_is_bounded_and_needs_no_host_or_source() {
    let cmd = "construction-knowledge-catalog-help-local";
    let r = good(&[cmd.into()]);
    assert_eq!(r["schema"], "tomoai.construction-local-cli-help/1");
    assert_eq!(r["steps"].as_array().unwrap().len(), 7);
    assert!(r["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["command"] == "construction-knowledge-catalog-create-manifest-local"));
    assert_eq!(
        r["steps"][0]["command"],
        "construction-knowledge-catalog-create-manifest-local"
    );
    assert_eq!(
        r["steps"][1]["command"],
        "construction-knowledge-catalog-tags-local"
    );
    for k in [
        "model_egress_authorized",
        "execution_authorized",
        "public_redistribution_authorized",
    ] {
        assert_eq!(r[k], false);
    }
    assert_eq!(
        refused(&[cmd.into(), "--unexpected".into()])["code"],
        "invalid_intent"
    );
}

#[test]
fn actual_local_manifest_maker_uses_explicit_files_and_never_overwrites() {
    const CREATE: &str = "construction-knowledge-catalog-create-manifest-local";
    const TAGS: &str = "construction-knowledge-catalog-tags-local";
    const LOCATE: &str = "construction-knowledge-catalog-model-locate-local";
    const BIND: &str = "construction-knowledge-catalog-model-bind-local";
    const ID: &str = "building-structures-double-angle-beam";
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards");
    let b = root.join("Building Structures");
    let batch = b.join("cards-01.jsonl").canonicalize().unwrap();
    let model = b.join("models/manifest.json").canonicalize().unwrap();
    let asset = b
        .join("models/building-structures-double-angle-beam.3dm")
        .canonicalize()
        .unwrap();
    let wrong = root
        .join("Fundamentals of Building Construction/models/fbc5-veneer-cavity.3dm")
        .canonicalize()
        .unwrap();
    let before = [
        std::fs::read(&batch).unwrap(),
        std::fs::read(&model).unwrap(),
        std::fs::read(&asset).unwrap(),
    ];
    let scratch = Scratch::new();
    let args = |out: &Path| {
        vec![
            OsString::from(CREATE),
            "--out".into(),
            out.as_os_str().to_owned(),
            "--batch".into(),
            batch.as_os_str().to_owned(),
        ]
    };
    let first = scratch.0.join("cli-discover.json");
    let mut a = args(&first);
    a.push("--visible-all-selected-volumes".into());
    let r = good(&a);
    let pin = r["manifest_sha256"].as_str().unwrap();
    assert_eq!(r["counts"]["card_count"], 25);
    assert_eq!(r["counts"]["detail_selected_card_count"], 0);
    assert_eq!(r["rights_status"], "unknown_local_review_only");
    let raw = std::fs::read(&first).unwrap();
    assert_eq!(pin, digest(&raw));
    let hit = good(&argv(TAGS, &first, pin, &["--limit", "8", "--tag", "角钢"]));
    assert_eq!(hit["matches"][0]["card_id"], ID);
    assert_eq!(hit["detail_selection_authorized"], false);
    assert_eq!(
        refused(&argv(LOCATE, &first, pin, &["--card-id", ID]))["code"],
        "write_not_authorized"
    );
    refused(&a);
    assert_eq!(std::fs::read(&first).unwrap(), raw);
    let model_args = |out: &Path, selected: Option<&Path>| {
        let mut a = args(out);
        a.extend([
            "--visible-card".into(),
            ID.into(),
            "--detail-card".into(),
            ID.into(),
            "--model-manifest".into(),
            ID.into(),
            model.as_os_str().to_owned(),
        ]);
        if let Some(p) = selected {
            a.extend(["--model-asset".into(), ID.into(), p.as_os_str().to_owned()]);
        }
        a
    };
    let second = scratch.0.join("cli-locate.json");
    let r = good(&model_args(&second, None));
    let p = r["manifest_sha256"].as_str().unwrap();
    let l = good(&argv(LOCATE, &second, p, &["--card-id", ID]));
    assert_eq!(l["actual_model_bytes_verified"], false);
    assert_eq!(
        refused(&argv(BIND, &second, p, &["--card-id", ID]))["code"],
        "write_not_authorized"
    );
    let bad = scratch.0.join("cli-wrong-asset.json");
    refused(&model_args(&bad, Some(&wrong)));
    assert!(!bad.exists());
    let third = scratch.0.join("cli-bind.json");
    let r = good(&model_args(&third, Some(&asset)));
    let p = r["manifest_sha256"].as_str().unwrap();
    let v = good(&argv(BIND, &third, p, &["--card-id", ID]));
    assert_eq!(v["selected_model_sha256"], digest(&before[2]));
    for k in [
        "native_readback_verified",
        "geometry_imported",
        "role_geometry_verified",
        "model_egress_authorized",
        "execution_authorized",
        "public_redistribution_authorized",
    ] {
        assert_eq!(v[k], false);
    }
    let unsupported = scratch.0.join("cli-unsupported.json");
    let mut a = model_args(&unsupported, Some(&asset));
    a.extend(["--allow-publication".into(), "true".into()]);
    refused(&a);
    assert!(!unsupported.exists());
    let mismatch = scratch.0.join("cli-mismatched-card.json");
    let mut a = model_args(&mismatch, Some(&asset));
    let i = a.iter().position(|x| x == "--model-asset").unwrap();
    a[i + 1] = "building-structures-coped-beam-end".into();
    refused(&a);
    assert!(!mismatch.exists());
    for (p, before) in [&batch, &model, &asset].into_iter().zip(before) {
        assert_eq!(std::fs::read(p).unwrap(), before);
    }
}

#[test]
fn local_manifest_maker_accepts_explicit_real_volumes_and_refuses_stale_copy() {
    use tomoai_core::construction_knowledge::catalog::local_host::manifest_builder::{
        prepare_manifest_from_local_selection, SelectedCatalogFiles, VisibleSelection,
    };
    // Frozen published corpus; new parametric topics are tested separately.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("knowledge/cards");
    let mut paths: Vec<_> = [
        "Architects Data/cards-01.jsonl",
        "Architects Handbook of Construction Detailing/cards-01.jsonl",
        "Architectural Detailing/cards-01.jsonl",
        "Architectural Material Detail Structure/cards-01.jsonl",
        "Building Construction Illustrated/cards-01.jsonl",
        "Building Openings Construction Manual/cards-01.jsonl",
        "Building Openings Construction Manual/cards-02.jsonl",
        "Building Structures/cards-01.jsonl",
        "Constructing Architecture/cards-01.jsonl",
        "DETAIL/2022-06/cards-01.jsonl",
        "DETAIL/2024-11/cards-01.jsonl",
        "DETAIL/2025-01-02/cards-01.jsonl",
        "Facade Construction Manual/cards-01.jsonl",
        "Fundamentals of Building Construction/cards-01.jsonl",
        "Interior Detailing/cards-01.jsonl",
        "Structure Systems/cards-01.jsonl",
        "Structure as Architecture/cards-01.jsonl",
        "Structure as Space/cards-01.jsonl",
        "建筑构造设计-上/cards-01.jsonl",
        "构造设计-下/cards-01.jsonl",
    ]
    .iter()
    .map(|p| root.join(p).canonicalize().unwrap())
    .collect();
    paths.sort();
    assert_eq!(paths.len(), 20);
    let s = SelectedCatalogFiles {
        batch_paths: paths,
        visible: VisibleSelection::AllSelectedVolumesExplicitly,
        detail_ids: vec![],
        model_choices: vec![],
    };
    let scratch = Scratch::new();
    let p = scratch.0.join("all-explicit-volumes.json");
    let r = prepare_manifest_from_local_selection(&s)
        .unwrap()
        .publish_new(&p)
        .unwrap();
    assert_eq!(r["counts"]["card_count"], 568);
    assert_eq!(r["counts"]["visible_card_count"], 568);
    assert_eq!(r["counts"]["detail_selected_card_count"], 0);
    assert_eq!(r["model_egress_authorized"], false);
    for (tag, total) in [
        ("角钢", 1),
        ("地坪分格", 1),
        ("钢楼梯踏步", 1),
        ("木屋面", 2),
    ] {
        let h = good(&argv(
            "construction-knowledge-catalog-tags-local",
            &p,
            r["manifest_sha256"].as_str().unwrap(),
            &["--limit", "8", "--tag", tag],
        ));
        assert_eq!(h["total_matches"], total);
        assert_eq!(h["detail_selection_authorized"], false);
    }
    let orig = root
        .join("Building Structures/cards-01.jsonl")
        .canonicalize()
        .unwrap();
    let source = std::fs::read(&orig).unwrap();
    let copy = scratch.0.join("copied-card.jsonl");
    std::fs::write(&copy, &source).unwrap();
    let mut one = SelectedCatalogFiles {
        batch_paths: vec![copy.clone()],
        visible: VisibleSelection::AllSelectedVolumesExplicitly,
        detail_ids: vec![],
        model_choices: vec![],
    };
    let p = scratch.0.join("copied-manifest.json");
    let r = prepare_manifest_from_local_selection(&one)
        .unwrap()
        .publish_new(&p)
        .unwrap();
    let pin = r["manifest_sha256"].as_str().unwrap();
    let out = good(&argv(
        "construction-knowledge-catalog-tags-local",
        &p,
        pin,
        &["--limit", "8", "--tag", "角钢"],
    ));
    assert_eq!(out["total_matches"], 1);
    one.batch_paths.push(copy.clone());
    assert!(prepare_manifest_from_local_selection(&one).is_err());
    one.batch_paths.pop();
    let mut changed = vec![b' '];
    changed.extend_from_slice(&source);
    std::fs::write(&copy, changed).unwrap();
    let f = refused(&argv(
        "construction-knowledge-catalog-tags-local",
        &p,
        pin,
        &["--limit", "8", "--tag", "角钢"],
    ));
    assert_eq!(f["code"], "stale");
    assert_eq!(std::fs::read(orig).unwrap(), source);
}
