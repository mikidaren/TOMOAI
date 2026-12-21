//! Nominal source bounds and real isolated native CLI witness. Not reconstruction.
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tomoai_core::{
    reference_batch::bind_nominal_envelope,
    reference_evidence::{
        parse_reference_evidence, propose_nominal_envelope, EnvelopeAxis, EnvelopeScope,
        EvidenceStatus, MissingDetail, NominalEnvelopeProposal, ReferenceEvidence, SourcePrecision,
    },
};
const RAW: &str = include_str!("../benchmarks/wish/marseille-reference.json");
const FLC:&str="https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/";
const CLI_SHA: &str = "f33816f2a1625ac6d5782d86b67d051787c249df7ab4d072969a8ab3ee089d55";
const ID: &str = "marseille-nominal-envelope";
fn evidence() -> (ReferenceEvidence, NominalEnvelopeProposal) {
    let e = parse_reference_evidence(RAW).expect("checked-in descriptive source record");
    let p = propose_nominal_envelope(&e).expect("nominal reported dimensions");
    assert!(e.subject.to_lowercase().contains("marseille"));
    assert_eq!(p.subject, e.subject);
    assert_eq!(p.dimensions_mm, [135000, 24000, 56000]);
    assert_eq!(p.scope, EnvelopeScope::ConceptualRectangularEnvelope);
    for (axis, mm, id) in [
        (EnvelopeAxis::Length, 135000, &p.claim_ids[0]),
        (EnvelopeAxis::Width, 24000, &p.claim_ids[1]),
        (EnvelopeAxis::Height, 56000, &p.claim_ids[2]),
    ] {
        let c = e.claims.iter().find(|c| &c.claim_id == id).unwrap();
        assert_eq!(c.axis, axis);
        assert_eq!(c.value_mm, mm);
        assert_eq!(c.precision, SourcePrecision::ReportedNominal);
        assert_eq!(c.status, EvidenceStatus::Reported);
        assert_eq!(c.source.url, FLC);
    }
    for detail in [
        MissingDetail::ActualForm,
        MissingDetail::MeasurementDatum,
        MissingDetail::BuildingLevels,
        MissingDetail::InteriorDimensions,
        MissingDetail::Facade,
        MissingDetail::ColumnGrid,
        MissingDetail::Openings,
        MissingDetail::SourceRights,
    ] {
        assert!(p.missing_details.contains(&detail));
    }
    assert_eq!(p.missing_details.len(), 8);
    (e, p)
}
#[test]
fn official_nominal_bounds_remain_partial() {
    let (e, p) = evidence();
    let b = bind_nominal_envelope(&e, &p, ID).unwrap();
    assert_eq!(b.dimensions_m(), [135., 24., 56.]);
    assert_eq!(b.body_id(), ID);
    assert_eq!(b.proposal(), &p);
    let v: Value = serde_json::from_str(&b.batch_json().unwrap()).unwrap();
    assert_eq!(v["schema"], "tomo.cli.kernel-batch/1");
    assert_eq!(v["expected_revision"], 0);
    assert_eq!(v["commands"].as_array().unwrap().len(), 1);
    assert_eq!(v["commands"][0]["type"], "box");
    assert_eq!(v["commands"][0]["id"], ID);
    let mut forged = p.clone();
    forged.dimensions_mm.swap(0, 1);
    assert!(bind_nominal_envelope(&e, &forged, ID).is_err());
    let mut forged = p.clone();
    forged.missing_details.clear();
    assert!(bind_nominal_envelope(&e, &forged, ID).is_err());
    let mut incomplete = e.clone();
    incomplete.claims.retain(|c| c.axis != EnvelopeAxis::Height);
    assert!(propose_nominal_envelope(&incomplete).is_err());
    let mut conflict = e.clone();
    let mut bad = conflict
        .claims
        .iter()
        .find(|c| c.axis == EnvelopeAxis::Height)
        .unwrap()
        .clone();
    bad.claim_id = "conflicting-height".into();
    bad.value_mm += 1;
    conflict.claims.push(bad);
    assert!(propose_nominal_envelope(&conflict).is_err());
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}
fn list(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}
fn point(v: &Value) -> [f64; 3] {
    let p = [
        v["x"].as_f64().unwrap(),
        v["y"].as_f64().unwrap(),
        v["z"].as_f64().unwrap(),
    ];
    assert!(p.iter().all(|v| v.is_finite()));
    p
}
fn rows(v: &Value, n: usize) -> BTreeMap<&str, &Value> {
    assert_eq!(list(v).len(), n);
    let m: BTreeMap<_, _> = list(v).iter().map(|r| (text(&r["id"]), r)).collect();
    assert_eq!(m.len(), n);
    m
}
fn exact_body(raw: &str) {
    let b: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(b["schema"], "tomo.brep/2");
    assert_eq!(b["id"], ID);
    let frame = &b["placement"];
    assert_eq!(point(&frame["origin"]), [0., 0., 0.]);
    assert_eq!(point(&frame["x_axis"]), [1., 0., 0.]);
    assert_eq!(point(&frame["y_axis"]), [0., 1., 0.]);
    assert_eq!(point(&frame["normal"]), [0., 0., 1.]);
    let v = rows(&b["vertices"], 8);
    let e = rows(&b["edges"], 12);
    let c = rows(&b["coedges"], 24);
    let l = rows(&b["loops"], 6);
    let f = rows(&b["faces"], 6);
    let s = list(&b["shells"]);
    assert_eq!(s.len(), 1);
    assert_eq!(s[0]["kind"], "outer");
    assert_eq!(
        list(&s[0]["faces"])
            .iter()
            .map(text)
            .collect::<BTreeSet<_>>(),
        f.keys().copied().collect()
    );
    assert_eq!(list(&s[0]["faces"]).len(), 6);
    let mut corners = BTreeSet::new();
    let high = [135., 24., 56.];
    for x in v.values() {
        let q = point(&x["position"]);
        let mut mask = 0;
        for i in 0..3 {
            assert!(q[i] == 0. || q[i] == high[i]);
            if q[i] == high[i] {
                mask |= 1 << i;
            }
        }
        assert!(corners.insert(mask));
    }
    assert_eq!(corners.len(), 8);
    let mut edge_pairs = BTreeSet::new();
    for x in e.values() {
        let a = text(&x["start"]);
        let z = text(&x["end"]);
        let p = point(&v[a]["position"]);
        let q = point(&v[z]["position"]);
        assert_eq!((0..3).filter(|i| p[*i] != q[*i]).count(), 1);
        assert!(edge_pairs.insert(if a < z { (a, z) } else { (z, a) }));
        assert_eq!(x["curve"]["kind"], "line");
        assert_eq!(point(&x["curve"]["start"]), p);
        assert_eq!(point(&x["curve"]["end"]), q);
    }
    let mut owners = BTreeMap::new();
    for (id, x) in &c {
        let eid = text(&x["edge"]);
        assert!(e.contains_key(eid));
        *owners.entry(eid).or_insert(0) += 1;
        let twin = c[text(&x["twin"])];
        assert_eq!(text(&twin["twin"]), *id);
        assert_eq!(twin["edge"], x["edge"]);
        assert!(matches!(text(&x["orientation"]), "forward" | "reversed"));
        assert_ne!(twin["orientation"], x["orientation"]);
    }
    assert_eq!(owners.len(), 12);
    assert!(owners.values().all(|n| *n == 2));
    let mut used_loops = BTreeSet::new();
    let mut used_coedges = BTreeSet::new();
    let mut support = BTreeSet::new();
    for x in f.values() {
        assert_eq!(x["surface"]["kind"], "plane");
        assert!(list(&x["inner_loops"]).is_empty());
        let lid = text(&x["outer_loop"]);
        assert!(used_loops.insert(lid));
        let co = list(&l[lid]["coedges"]);
        assert_eq!(co.len(), 4);
        let fr = &x["surface"]["frame"];
        let normal = point(&fr["normal"]);
        let origin = point(&fr["origin"]);
        let axis = (0..3).find(|i| normal[*i].abs() == 1.).unwrap();
        assert!((0..3).all(|i| i == axis || normal[i] == 0.));
        assert!(origin[axis] == 0. || origin[axis] == high[axis]);
        assert!(support.insert((axis, origin[axis] != 0.)));
        let face_sign = if x["orientation"] == "forward" {
            1.
        } else {
            assert_eq!(x["orientation"], "reversed");
            -1.
        };
        assert_eq!(
            normal[axis] * face_sign,
            if origin[axis] == 0. { -1. } else { 1. }
        );
        let cycle: Vec<_> = co
            .iter()
            .map(|value| {
                let k = text(value);
                assert!(used_coedges.insert(k));
                let z = c[k];
                let edge = e[text(&z["edge"])];
                let a = text(&edge["start"]);
                let b = text(&edge["end"]);
                assert_eq!(point(&v[a]["position"])[axis], origin[axis]);
                assert_eq!(point(&v[b]["position"])[axis], origin[axis]);
                if z["orientation"] == "forward" {
                    (a, b)
                } else {
                    (b, a)
                }
            })
            .collect();
        for i in 0..4 {
            assert_eq!(cycle[i].1, cycle[(i + 1) % 4].0);
        }
    }
    assert_eq!(used_loops.len(), 6);
    assert_eq!(used_coedges.len(), 24);
    assert_eq!(support.len(), 6);
}
fn checkpoint(p: &Path, revision: u64, cursor: u64, count: usize) -> Option<String> {
    let a: Value = serde_json::from_slice(&fs::read(p).unwrap()).unwrap();
    assert!(matches!(
        text(&a["schema"]),
        "tomo.session-history/1"
            | "tomo.session-history/2"
            | "tomo.session-history/3"
            | "tomo.session-history/4"
    ));
    assert_eq!(a["revision"], revision);
    assert_eq!(a["cursor"], cursor);
    assert_eq!(list(&a["edits"]).len(), 1);
    assert_eq!(list(&a["current"]).len(), count);
    if count == 0 {
        return None;
    }
    let idx = a["current"][0].as_u64().unwrap() as usize;
    let s = &list(&a["snapshots"])[idx];
    assert_eq!(s["kind"], "body");
    let raw = text(&s["archive"]);
    exact_body(raw);
    Some(raw.into())
}
fn new_file(p: &Path, bytes: &[u8]) {
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .unwrap();
    f.write_all(bytes).unwrap();
    f.sync_all().unwrap();
}
fn sha(p: &Path) -> String {
    let r = Command::new("sha256sum")
        .arg(p)
        .output()
        .expect("independent sha256sum");
    assert!(r.status.success());
    String::from_utf8(r.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .into()
}
fn invoke(cli: &Path, dir: &Path, label: &str, args: &[&str], success: bool) -> Output {
    let r = Command::new(cli)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    new_file(&dir.join(format!("{label}.stdout")), &r.stdout);
    new_file(&dir.join(format!("{label}.stderr")), &r.stderr);
    assert_eq!(
        r.status.success(),
        success,
        "{label}: {} {}",
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
    r
}
fn batch(path: &Path, revision: u64, command: &str) {
    new_file(path,serde_json::to_vec(&json!({"schema":"tomo.cli.kernel-batch/1","expected_revision":revision,"commands":[{"type":command}]})).unwrap().as_slice())
}
#[test]
#[ignore = "requires explicit pinned native CLI and exclusive scratch artifact directory"]
fn actual_marseille_nominal_envelope_cli() {
    let cli =
        PathBuf::from(std::env::var("TOMOAI_NATIVE_CLI").expect("set trusted native CLI path"))
            .canonicalize()
            .unwrap();
    assert_eq!(sha(&cli), CLI_SHA);
    let dir = PathBuf::from(
        std::env::var("TOMOAI_REFERENCE_ARTIFACT_DIR")
            .expect("new exclusive scratch output directory"),
    );
    assert!(dir.is_absolute());
    fs::create_dir(&dir).expect("output directory must not yet exist");
    println!("actual witness artifacts: {}", dir.display());
    let (e, p) = evidence();
    let plan = bind_nominal_envelope(&e, &p, ID).unwrap();
    new_file(&dir.join("source-evidence.json"), RAW.as_bytes());
    new_file(
        &dir.join("proposal.json"),
        &serde_json::to_vec_pretty(&p).unwrap(),
    );
    new_file(
        &dir.join("create.json"),
        plan.batch_json().unwrap().as_bytes(),
    );
    invoke(
        &cli,
        &dir,
        "create",
        &[
            "kernel",
            "apply",
            "--commands",
            "create.json",
            "--checkpoint-out",
            "created.checkpoint.json",
        ],
        true,
    );
    let created_path = dir.join("created.checkpoint.json");
    let created_raw = fs::read(&created_path).unwrap();
    let body = checkpoint(&created_path, 1, 1, 1).unwrap();
    new_file(&dir.join("actual-body.json"), body.as_bytes());
    invoke(
        &cli,
        &dir,
        "no-clobber-checkpoint",
        &[
            "kernel",
            "apply",
            "--commands",
            "create.json",
            "--checkpoint-out",
            "created.checkpoint.json",
        ],
        false,
    );
    assert_eq!(fs::read(&created_path).unwrap(), created_raw);
    batch(&dir.join("stale.json"), 99, "undo");
    invoke(
        &cli,
        &dir,
        "stale-undo",
        &[
            "kernel",
            "apply",
            "--commands",
            "stale.json",
            "--checkpoint-in",
            "created.checkpoint.json",
            "--checkpoint-out",
            "stale.checkpoint.json",
        ],
        false,
    );
    assert!(!dir.join("stale.checkpoint.json").exists());
    assert_eq!(fs::read(&created_path).unwrap(), created_raw);
    batch(&dir.join("undo.json"), 1, "undo");
    invoke(
        &cli,
        &dir,
        "undo",
        &[
            "kernel",
            "apply",
            "--commands",
            "undo.json",
            "--checkpoint-in",
            "created.checkpoint.json",
            "--checkpoint-out",
            "undone.checkpoint.json",
        ],
        true,
    );
    assert!(checkpoint(&dir.join("undone.checkpoint.json"), 2, 0, 0).is_none());
    assert_eq!(fs::read(&created_path).unwrap(), created_raw);
    batch(&dir.join("redo.json"), 2, "redo");
    invoke(
        &cli,
        &dir,
        "redo",
        &[
            "kernel",
            "apply",
            "--commands",
            "redo.json",
            "--checkpoint-in",
            "undone.checkpoint.json",
            "--checkpoint-out",
            "redone.checkpoint.json",
        ],
        true,
    );
    assert_eq!(
        checkpoint(&dir.join("redone.checkpoint.json"), 3, 1, 1).unwrap(),
        body
    );
    assert_eq!(fs::read(&created_path).unwrap(), created_raw);
    for schema in ["ap214", "ap242"] {
        let name = format!("nominal-{schema}.step");
        let redone = format!("redone-{schema}.step");
        invoke(
            &cli,
            &dir,
            &format!("export-{schema}"),
            &[
                "kernel",
                "step",
                "created.checkpoint.json",
                "--out",
                &name,
                "--schema",
                schema,
                "--body-id",
                ID,
            ],
            true,
        );
        let first = fs::read(dir.join(&name)).unwrap();
        assert!(first.starts_with(b"ISO-10303-21;"));
        invoke(
            &cli,
            &dir,
            &format!("no-clobber-{schema}"),
            &[
                "kernel",
                "step",
                "created.checkpoint.json",
                "--out",
                &name,
                "--schema",
                schema,
                "--body-id",
                ID,
            ],
            false,
        );
        assert_eq!(fs::read(dir.join(&name)).unwrap(), first);
        invoke(
            &cli,
            &dir,
            &format!("cold-redone-{schema}"),
            &[
                "kernel",
                "step",
                "redone.checkpoint.json",
                "--out",
                &redone,
                "--schema",
                schema,
                "--body-id",
                ID,
            ],
            true,
        );
        assert_eq!(fs::read(dir.join(&redone)).unwrap(), first);
    }
    let files = [
        "source-evidence.json",
        "proposal.json",
        "create.json",
        "created.checkpoint.json",
        "actual-body.json",
        "undo.json",
        "undone.checkpoint.json",
        "redo.json",
        "redone.checkpoint.json",
        "nominal-ap214.step",
        "nominal-ap242.step",
        "redone-ap214.step",
        "redone-ap242.step",
    ];
    let hashes:BTreeMap<_,_>=files.into_iter().map(|name|(name,json!({"bytes":fs::metadata(dir.join(name)).unwrap().len(),"sha256":sha(&dir.join(name))}))).collect();
    let receipt = json!({"scope":"nominal_rectangular_envelope_only","actual_native_cli_sha256":CLI_SHA,"source_scope":"published nominal dimensions, not measured building","external_step_readback":"pending independent reader","files":hashes});
    new_file(
        &dir.join("native-receipt.json"),
        &serde_json::to_vec_pretty(&receipt).unwrap(),
    );
    assert_eq!(sha(&cli), CLI_SHA);
}
