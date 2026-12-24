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
