//! Independent raw DXF source witness and isolated native CLI readback.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tomoai_core::{
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::{select_cad_reference_lines, CadReferenceSelection},
    cad_reference_batch::bind_cad_reference_batch,
};
const RAW: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/strict-inspect.json");
const SRC: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/house-plan.dxf");
const SOURCE_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
const REPORT_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";
const CLI_SHA: &str = "10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a";
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn ev() -> CadDiagnosticEvidence<'static> {
    CadDiagnosticEvidence {
        source_sha256: Some(SOURCE_SHA),
        report_sha256: Some(REPORT_SHA),
        source_bytes: Some(SRC),
    }
}
fn keys() -> [CadReferenceSelection; 3] {
    [12, 13, 266].map(|source_ordinal| CadReferenceSelection {
        source_ordinal,
        fragment_index: 0,
    })
}
fn raw_line(pos: usize, handle: &str) -> ([f64; 3], [f64; 3]) {
    let rows: Vec<_> = std::str::from_utf8(SRC).unwrap().lines().collect();
    assert_eq!(rows.len(), 17000);
    let mut pairs = rows[pos - 1..].chunks_exact(2);
    let first = pairs.next().unwrap();
    assert_eq!((first[0].trim(), first[1].trim()), ("0", "LINE"));
    let mut start = [None; 3];
    let mut end = [None; 3];
    let mut found = false;
    for pair in pairs {
        let code: i32 = pair[0].trim().parse().unwrap();
        let val = pair[1].trim();
        if code == 0 {
            break;
        }
        if code == 5 {
            assert_eq!(val, handle);
            found = true;
        }
        match code {
            10 | 20 | 30 => {
                start[(code / 10 - 1) as usize] = Some(val.parse::<f64>().unwrap() * 0.001)
            }
            11 | 21 | 31 => {
                end[(code / 10 - 1) as usize] = Some(val.parse::<f64>().unwrap() * 0.001)
            }
            _ => {}
        }
    }
    assert!(found);
    (start.map(Option::unwrap), end.map(Option::unwrap))
}
fn bits(a: [f64; 3], b: [f64; 3]) {
    assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits))
}
#[test]
fn three_source_lines_independent_raw_group_codes() {
    assert_eq!(digest(SRC), SOURCE_SHA);
    assert_eq!(digest(RAW), REPORT_SHA);
    let p = select_cad_reference_lines(RAW, &ev(), &keys()).unwrap();
    assert_eq!(
        (
            p.selected_fragment_count,
            p.unselected_fragment_count,
            p.source_inventory.len()
        ),
        (3, 439, 278)
    );
    assert_eq!(
        p.source_inventory
            .iter()
            .filter(|r| r.disposition == "omitted")
            .count(),
        67
    );
    for (line, (pos, h)) in p
        .lines
        .iter()
        .zip([(9275, "AB"), (9299, "AC"), (15511, "1DF")])
    {
        assert_eq!(line.source_line, pos);
        assert_eq!(line.source_handle, h);
        assert!(line.occurrence_path.is_empty());
        let (s, e) = raw_line(pos, h);
        bits(line.start_m, s);
        bits(line.end_m, e);
    }
    assert!(!p.executable && !p.native_geometry_imported && !p.three_dimensional_model);
}
fn new(p: &Path, b: &[u8]) {
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .unwrap();
    f.write_all(b).unwrap();
    f.sync_all().unwrap();
}
fn xyz(v: &Value) -> [f64; 3] {
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), 3);
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}
#[test]
#[ignore = "requires pinned actual native CLI and exclusive scratch output directory"]
fn actual_three_reference_lines_native_readback() {
    three_source_lines_independent_raw_group_codes();
    let cli = PathBuf::from(std::env::var("TOMOAI_NATIVE_CLI").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(digest(&fs::read(&cli).unwrap()), CLI_SHA);
    let dir = PathBuf::from(std::env::var("TOMOAI_CAD_REFERENCE_ARTIFACT_DIR").unwrap());
    assert!(dir.is_absolute());
    fs::create_dir(&dir).unwrap();
    let p = select_cad_reference_lines(RAW, &ev(), &keys()).unwrap();
    let plan = bind_cad_reference_batch(RAW, &ev(), &keys(), &p, "fixture-ref").unwrap();
    new(
        &dir.join("proposal.json"),
        &serde_json::to_vec_pretty(&p).unwrap(),
    );
    new(
        &dir.join("bindings.json"),
        &serde_json::to_vec_pretty(plan.bindings()).unwrap(),
    );
    new(
        &dir.join("create.json"),
        plan.batch_json().unwrap().as_bytes(),
    );
    let run = || {
        Command::new(&cli)
            .current_dir(&dir)
            .args([
                "kernel",
                "apply",
                "--commands",
                "create.json",
                "--checkpoint-out",
                "references.checkpoint.json",
            ])
            .output()
            .unwrap()
    };
    let o = run();
    new(&dir.join("create.stdout"), &o.stdout);
    new(&dir.join("create.stderr"), &o.stderr);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let path = dir.join("references.checkpoint.json");
    let raw = fs::read(&path).unwrap();
    let a: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(a["revision"], 3);
    assert_eq!(a["cursor"], 3);
    let snaps = a["snapshots"].as_array().unwrap();
    let current = a["current"].as_array().unwrap();
    let edits = a["edits"].as_array().unwrap();
    assert_eq!((snaps.len(), current.len(), edits.len()), (3, 3, 3));
    let mut ids = BTreeSet::new();
    for index in current {
        let s = &snaps[index.as_u64().unwrap() as usize];
        assert_eq!(s["kind"], "line");
        let id = s["id"].as_str().unwrap();
        assert!(ids.insert(id));
        let b = plan.bindings().iter().find(|b| b.entity_id == id).unwrap();
        let l = p.lines.iter().find(|l| l.selection == b.selection).unwrap();
        let (st, en) = raw_line(l.source_line, &l.source_handle);
        bits(xyz(&s["start"]), st);
        bits(xyz(&s["end"]), en);
    }
    assert_eq!(
        ids,
        plan.bindings()
            .iter()
            .map(|b| b.entity_id.as_str())
            .collect()
    );
    assert!(a["allocated_topology"].as_array().unwrap().is_empty());
    let refusal = run();
    new(&dir.join("no-clobber.stdout"), &refusal.stdout);
    new(&dir.join("no-clobber.stderr"), &refusal.stderr);
    assert!(!refusal.status.success());
    assert_eq!(fs::read(&path).unwrap(), raw);
    let receipt = json!({"scope":"explicit reference line subset only","native_cli_sha256":CLI_SHA,"source_sha256":SOURCE_SHA,"diagnostic_sha256":REPORT_SHA,"checkpoint_sha256":digest(&raw),"checkpoint_bytes":raw.len(),"selected":3,"unselected_fragments":439,"omitted_records":67,"actual_native_curves":3,"actual_native_bodies":0,"history_entries":3,"actual_endpoint_bits_verified":true,"full_import":false,"three_dimensional_model":false});
    new(
        &dir.join("receipt.json"),
        &serde_json::to_vec_pretty(&receipt).unwrap(),
    );
}
