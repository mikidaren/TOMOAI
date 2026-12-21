//! Actual source group-code ring and native isolated concept box.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, process::Command};
use tomoai_core::{
    architectural_reference_batch::bind_isolated_concept_box,
    architectural_reference_box::{
        propose_architectural_reference_box, AssumedHeight, HeightBasis,
    },
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::CadReferenceSelection,
};
const SOURCE: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/house-plan.dxf");
const REPORT: &[u8] = include_bytes!("../benchmarks/wish/public-cad-followup/strict-inspect.json");
const SRC_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
const RPT_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";
const CLI_SHA: &str = "10e0436833a99fc149a04059e7701a2afc6d3e7b1a6d5fe9944a41994fa1ea2a";
fn evidence() -> CadDiagnosticEvidence<'static> {
    CadDiagnosticEvidence {
        source_sha256: Some(SRC_SHA),
        report_sha256: Some(RPT_SHA),
        source_bytes: Some(SOURCE),
    }
}
fn keys(ordinal: usize) -> [CadReferenceSelection; 4] {
    std::array::from_fn(|i| CadReferenceSelection {
        source_ordinal: ordinal,
        fragment_index: i,
    })
}
fn height() -> AssumedHeight {
    AssumedHeight {
        height_mm: 3000,
        basis: HeightBasis::UserExplicitConceptual,
    }
}
fn raw_hatch() -> [[i64; 2]; 4] {
    let text = std::str::from_utf8(SOURCE).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 17000);
    let p: Vec<(u32, &str)> = lines
        .chunks_exact(2)
        .map(|v| (v[0].trim().parse().unwrap(), v[1].trim()))
        .collect();
    let units = p.windows(2).find(|w| w[0] == (9, "$INSUNITS")).unwrap();
    assert_eq!(units[1], (70, "4"));
    let i = p
        .windows(2)
        .position(|w| w[0] == (0, "HATCH") && w[1] == (5, "A0"))
        .unwrap();
    assert_eq!(i * 2 + 1, 8619);
    let end = (i + 1..p.len()).find(|j| p[*j].0 == 0).unwrap();
    let row = &p[i..end];
    let get = |code| row.iter().find(|x| x.0 == code).unwrap().1;
    assert_eq!(get(8), "A-SLAB");
    for (code, expected) in [
        (10, 0.),
        (20, 0.),
        (30, 0.),
        (210, 0.),
        (220, 0.),
        (230, 1.),
    ] {
        assert_eq!(get(code).parse::<f64>().unwrap(), expected);
    }
    let off = row.iter().position(|x| x.0 == 91).unwrap();
    assert_eq!(
        &row[off..off + 5],
        &[(91, "1"), (92, "3"), (72, "0"), (73, "1"), (93, "4")]
    );
    let ring = std::array::from_fn(|j| {
        let a = row[off + 5 + 2 * j];
        let b = row[off + 6 + 2 * j];
        assert_eq!((a.0, b.0), (10, 20));
        let x = a.1.parse::<f64>().unwrap();
        let y = b.1.parse::<f64>().unwrap();
        assert_eq!(x, x.round());
        assert_eq!(y, y.round());
        [x as i64, y as i64]
    });
    assert_eq!(row[off + 13], (97, "0"));
    assert_eq!(ring, [[0, 0], [10000, 0], [10000, 8000], [0, 8000]]);
    ring
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
#[test]
fn raw_a0_and_candidate_agree_without_height_inference() {
    let ring = raw_hatch();
    let twice_area: i64 = (0..4)
        .map(|i| ring[i][0] * ring[(i + 1) % 4][1] - ring[i][1] * ring[(i + 1) % 4][0])
        .sum();
    assert_eq!(twice_area, 160_000_000);
    let p = propose_architectural_reference_box(REPORT, &evidence(), &keys(1), &height()).unwrap();
    assert_eq!(p.dimensions_mm, [10000, 8000, 3000]);
    assert_eq!(p.volume_mm3, "240000000000");
    assert_eq!(p.surface_area_mm2, "268000000");
    assert_eq!(p.source.unselected_fragment_count, 438);
    assert_eq!(
        p.source
            .source_inventory
            .iter()
            .filter(|r| r.disposition == "omitted")
            .count(),
        67
    );
    assert!(!p.actual_brep_verified && !p.actual_building_reconstructed && !p.executable);
    for i in 0..4 {
        let x = &p.source.lines[i];
        assert_eq!(x.source_handle, "A0");
        assert_eq!(x.source_line, 8619);
        let e = |j: usize| [ring[j][0] as f64 / 1000., ring[j][1] as f64 / 1000., 0.];
        assert_eq!(x.start_m.map(f64::to_bits), e(i).map(f64::to_bits));
        assert_eq!(x.end_m.map(f64::to_bits), e((i + 1) % 4).map(f64::to_bits));
    }
    for ordinal in [2, 3] {
        assert!(propose_architectural_reference_box(
            REPORT,
            &evidence(),
            &keys(ordinal),
            &height()
        )
        .is_err());
    }
    let mut tampered = p.clone();
    tampered.dimensions_mm[0] = 9000;
    assert!(
        bind_isolated_concept_box(REPORT, &evidence(), &keys(1), &height(), &tampered).is_err()
    );
    let mut nonnative = height();
    nonnative.height_mm = 3001;
    let q = propose_architectural_reference_box(REPORT, &evidence(), &keys(1), &nonnative).unwrap();
    assert!(bind_isolated_concept_box(REPORT, &evidence(), &keys(1), &nonnative, &q).is_err());
}
#[test]
#[ignore = "requires pinned native CLI and new exclusive artifact directory"]
fn actual_rust_source_candidate_to_native_step() {
    raw_a0_and_candidate_agree_without_height_inference();
    let cli = PathBuf::from(std::env::var("TOMOAI_NATIVE_CLI").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(digest(&fs::read(&cli).unwrap()), CLI_SHA);
    let dir = PathBuf::from(std::env::var("TOMOAI_CAD_RECTANGLE_ARTIFACT_DIR").unwrap());
    assert!(dir.is_absolute());
    fs::create_dir(&dir).unwrap();
    let p = propose_architectural_reference_box(REPORT, &evidence(), &keys(1), &height()).unwrap();
    let batch = bind_isolated_concept_box(REPORT, &evidence(), &keys(1), &height(), &p).unwrap();
    fs::write(dir.join("batch.json"), batch.batch_json().unwrap()).unwrap();
    fs::write(
        dir.join("proposal.json"),
        serde_json::to_vec_pretty(&p).unwrap(),
    )
    .unwrap();
    let run = |label: &str, args: &[&str]| {
        let o = Command::new(&cli)
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        fs::write(dir.join(format!("{label}.stdout")), &o.stdout).unwrap();
        fs::write(dir.join(format!("{label}.stderr")), &o.stderr).unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        serde_json::from_slice::<Value>(&o.stdout).unwrap()
    };
    let creation = run(
        "create",
        &[
            "kernel",
            "apply",
            "--commands",
            "batch.json",
            "--checkpoint-out",
            "concept.checkpoint.json",
        ],
    );
    assert_eq!(creation["body_count"], 1);
    assert_eq!(creation["curve_count"], 0);
    assert_eq!(creation["revision"], 1);
    let t = run(
        "takeoff",
        &[
            "takeoff",
            "concept.checkpoint.json",
            "--entity-id",
            batch.body_id(),
            "--require-complete",
        ],
    );
    assert_eq!(t["rows"][0]["volume_m3"], 240.0);
    assert_eq!(t["rows"][0]["surface_area_m2"]["value"], 268.0);
    for schema in ["ap214", "ap242"] {
        run(
            schema,
            &[
                "kernel",
                "step",
                "concept.checkpoint.json",
                "--body-id",
                batch.body_id(),
                "--schema",
                schema,
                "--out",
                &format!("{schema}.step"),
            ],
        );
    }
    let expected = json!({"scope":"explicit isolated concept box, not building reconstruction","source_sha256":SRC_SHA,"diagnostic_sha256":RPT_SHA,"native_cli_sha256":CLI_SHA,"height_mm":3000,"height_origin":"explicit fixture hypothesis, not original DXF or actual user approval","expected_volume_m3":240.0,"expected_area_m2":268.0,"expected_centroid_m":[5.,4.,1.5],"expected_bounds_m":[[0.,0.,0.],[10.,8.,3.]],"source_ordinal":1,"source_handle":"A0","selected_fragments":4,"unselected_fragments":438,"omitted_records":67});
    fs::write(
        dir.join("expected.json"),
        serde_json::to_vec_pretty(&expected).unwrap(),
    )
    .unwrap();
}

#[test]
fn actual_large_cad_reference_cli_preserves_inventory() {
    use std::io::Write;
    use std::process::Stdio;
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let payload=serde_json::to_vec(&json!({"sourceHex":hex(SOURCE),"reportHex":hex(REPORT),"sourceSha256":SRC_SHA,"reportSha256":RPT_SHA,"selections":keys(1)})).unwrap();
    assert!(payload.len() > 65536 && payload.len() < 2 * 1024 * 1024);
    let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
        .arg("cad-reference")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&payload).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["selected_fragment_count"], 4);
    assert_eq!(result["unselected_fragment_count"], 438);
    assert_eq!(result["source_inventory"].as_array().unwrap().len(), 278);
    assert_eq!(
        result["source_inventory"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["disposition"] == "omitted")
            .count(),
        67
    );
    assert_eq!(result["native_geometry_imported"], false);
    assert_eq!(result["three_dimensional_model"], false);
}
