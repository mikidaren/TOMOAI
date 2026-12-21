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
mod height_decision_gate {
    use super::*;
    use tomoai_core::{
        cad_height_decision::{
            decide_cad_height, CadHeightDecision, CadHeightField, CadHeightInput,
        },
        types::ErrorCode,
    };
    #[test]
    fn source_without_height_asks_once_and_does_not_create_a_candidate() {
        let _ = raw_hatch();
        assert_eq!(digest(SOURCE), SRC_SHA);
        assert_eq!(digest(REPORT), RPT_SHA);
        let ev = evidence();
        let result = decide_cad_height(REPORT, &ev, &keys(1), &CadHeightInput::Unknown).unwrap();
        let obj = serde_json::to_value(&result).unwrap();
        assert_eq!(
            obj.as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<std::collections::BTreeSet<_>>(),
            std::collections::BTreeSet::from([
                "kind",
                "question",
                "field",
                "dimensionsMm",
                "omittedRecords"
            ])
        );
        let CadHeightDecision::Clarify {
            question,
            field,
            dimensions_mm,
            omitted_records,
        } = result
        else {
            panic!("unknown height must only ask, never default/build")
        };
        assert_eq!(field, CadHeightField::HeightMm);
        assert_eq!(dimensions_mm, [10000, 8000]);
        assert_eq!(omitted_records, 67);
        assert!(!question.trim().is_empty());
        assert_eq!(
            question.chars().filter(|&c| c == '?' || c == '？').count(),
            1
        );
        for ordinal in [2, 3] {
            assert!(
                decide_cad_height(REPORT, &ev, &keys(ordinal), &CadHeightInput::Unknown).is_err()
            );
        }
    }
    #[test]
    fn explicit_two_heights_keep_the_same_xy_source_but_different_quantities() {
        let raw_xy = raw_hatch();
        let ev = evidence();
        let mut plans = Vec::new();
        for (h, volume, area) in [
            (2500, "200000000000", "250000000"),
            (3500, "280000000000", "286000000"),
        ] {
            let assumption = AssumedHeight {
                height_mm: h,
                basis: HeightBasis::UserExplicitConceptual,
            };
            let CadHeightDecision::Conceptual { proposal: p } = decide_cad_height(
                REPORT,
                &ev,
                &keys(1),
                &CadHeightInput::UserConceptual(assumption),
            )
            .unwrap() else {
                panic!("explicit test assumption must be a concept only")
            };
            assert_eq!(p.height, assumption);
            assert_eq!(p.origin_mm, [0, 0, 0]);
            assert_eq!(p.dimensions_mm, [10000, 8000, h]);
            assert_eq!(p.footprint_mm2, "80000000");
            assert_eq!(p.volume_mm3, volume);
            assert_eq!(p.surface_area_mm2, area);
            assert_eq!(p.twice_centroid_mm, [10000, 8000, h as i64]);
            assert!(!p.executable && !p.actual_brep_verified && !p.actual_building_reconstructed);
            assert_eq!(p.source.diagnostic.omitted_records, 67);
            assert_eq!(p.source.unselected_fragment_count, 438);
            for i in 0..4 {
                let point =
                    |j: usize| [raw_xy[j][0] as f64 / 1000., raw_xy[j][1] as f64 / 1000., 0.];
                let x = &p.source.lines[i];
                assert_eq!(x.selection, keys(1)[i]);
                assert_eq!(x.source_handle, "A0");
                assert_eq!(x.source_line, 8619);
                assert_eq!(x.start_m.map(f64::to_bits), point(i).map(f64::to_bits));
                assert_eq!(
                    x.end_m.map(f64::to_bits),
                    point((i + 1) % 4).map(f64::to_bits)
                );
            }
            let b = bind_isolated_concept_box(REPORT, &ev, &keys(1), &assumption, &p).unwrap();
            let v: Value = serde_json::from_str(&b.batch_json().unwrap()).unwrap();
            assert_eq!(v["commands"].as_array().unwrap().len(), 1);
            assert_eq!(v["commands"][0]["type"], "box");
            assert_eq!(v["commands"][0]["width"].as_f64(), Some(10.));
            assert_eq!(v["commands"][0]["depth"].as_f64(), Some(8.));
            assert_eq!(v["commands"][0]["height"].as_f64(), Some(h as f64 / 1000.));
            plans.push((p, v));
        }
        assert_eq!(plans[0].0.source, plans[1].0.source);
        assert_eq!(plans[0].0.boundary_keys, plans[1].0.boundary_keys);
        let mut lower = plans[0].1.clone();
        lower["commands"][0]["height"] = plans[1].1["commands"][0]["height"].clone();
        assert_eq!(lower, plans[1].1);
        assert_eq!(digest(SOURCE), SRC_SHA);
        assert_eq!(digest(REPORT), RPT_SHA);
    }
    #[test]
    fn conflicts_stale_bytes_and_forged_height_are_refused() {
        let ev = evidence();
        for mode in [
            CadHeightInput::DeclaredSourceHeight,
            CadHeightInput::ConflictingDimensions,
        ] {
            assert_eq!(
                decide_cad_height(REPORT, &ev, &keys(1), &mode)
                    .unwrap_err()
                    .code,
                ErrorCode::Unsupported
            );
        }
        let h = CadHeightInput::UserConceptual(AssumedHeight {
            height_mm: 2500,
            basis: HeightBasis::UserExplicitConceptual,
        });
        assert!(decide_cad_height(REPORT, &ev, &keys(2), &h).is_err());
        let mut changed = SOURCE.to_vec();
        changed[0] ^= 1;
        assert!(decide_cad_height(
            REPORT,
            &CadDiagnosticEvidence {
                source_bytes: Some(&changed),
                ..ev
            },
            &keys(1),
            &h
        )
        .is_err());
        let mut changed = REPORT.to_vec();
        changed.push(b' ');
        assert!(decide_cad_height(&changed, &ev, &keys(1), &h).is_err());
        let mut contradictory: Value = serde_json::from_slice(REPORT).unwrap();
        contradictory["report"]["source_insunits"] = json!(6);
        let raw = serde_json::to_vec(&contradictory).unwrap();
        let bad_sha = digest(&raw);
        assert!(decide_cad_height(
            &raw,
            &CadDiagnosticEvidence {
                report_sha256: Some(&bad_sha),
                ..ev
            },
            &keys(1),
            &h
        )
        .is_err());
        for raw in [
            r#"{"heightMm":2500,"basis":"user_explicit_conceptual","verified":true}"#,
            r#"{"heightMm":2500,"basis":"verified_source"}"#,
        ] {
            assert!(serde_json::from_str::<AssumedHeight>(raw).is_err());
        }
    }
    #[test]
    #[ignore = "requires pinned actual native CLI and new exclusive artifact directory; two real STEP concepts"]
    fn actual_two_explicit_heights_native_step() {
        explicit_two_heights_keep_the_same_xy_source_but_different_quantities();
        let cli = PathBuf::from(std::env::var("TOMOAI_NATIVE_CLI").unwrap())
            .canonicalize()
            .unwrap();
        assert_eq!(digest(&fs::read(&cli).unwrap()), CLI_SHA);
        let dir = PathBuf::from(std::env::var("TOMOAI_CAD_HEIGHT_ARTIFACT_DIR").unwrap());
        assert!(dir.is_absolute());
        fs::create_dir(&dir).unwrap();
        for (h, v, a) in [(2500, 200., 250.), (3500, 280., 286.)] {
            let sub = dir.join(format!("h{h}"));
            fs::create_dir(&sub).unwrap();
            let assumption = AssumedHeight {
                height_mm: h,
                basis: HeightBasis::UserExplicitConceptual,
            };
            let CadHeightDecision::Conceptual { proposal: p } = decide_cad_height(
                REPORT,
                &evidence(),
                &keys(1),
                &CadHeightInput::UserConceptual(assumption),
            )
            .unwrap() else {
                panic!("expected concept")
            };
            let batch =
                bind_isolated_concept_box(REPORT, &evidence(), &keys(1), &assumption, &p).unwrap();
            fs::write(sub.join("batch.json"), batch.batch_json().unwrap()).unwrap();
            let run = |label: &str, args: &[&str]| {
                let o = Command::new(&cli)
                    .current_dir(&sub)
                    .args(args)
                    .output()
                    .unwrap();
                fs::write(sub.join(format!("{label}.stdout")), &o.stdout).unwrap();
                fs::write(sub.join(format!("{label}.stderr")), &o.stderr).unwrap();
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
            assert_eq!(t["rows"][0]["volume_m3"], v);
            assert_eq!(t["rows"][0]["surface_area_m2"]["value"], a);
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
            let hz = h as f64 / 1000.;
            let expected = json!({"scope":"actual isolated source-bound concept only","source_sha256":SRC_SHA,"diagnostic_sha256":RPT_SHA,"native_cli_sha256":CLI_SHA,"height_mm":h,"height_origin":"explicit fixture hypothesis, not observed or user approval","expected_volume_m3":v,"expected_area_m2":a,"expected_centroid_m":[5.,4.,hz/2.],"expected_bounds_m":[[0.,0.,0.],[10.,8.,hz]],"source_handle":"A0","selected_fragments":4,"unselected_fragments":438,"omitted_records":67});
            fs::write(
                sub.join("expected.json"),
                serde_json::to_vec_pretty(&expected).unwrap(),
            )
            .unwrap();
        }
    }
}
#[test]
fn real_cli_cad_review_one_question_and_no_execution() {
    use std::{io::Write, process::Stdio};
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let source = json!({"sourceHex":hex(SOURCE),"reportHex":hex(REPORT),"sourceSha256":SRC_SHA,"reportSha256":RPT_SHA,"selections":keys(1)});
    let run = |h: Value| {
        let payload = serde_json::to_vec(
            &json!({"input":"我给你一份CAD，帮我把这套CAD建模建出来。","source":source,"height":h}),
        )
        .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_tomoai"))
            .arg("cad-review")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&payload).unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.code().unwrap(),
            serde_json::from_slice::<Value>(&out.stdout).unwrap(),
        )
    };
    let (code, v) = run(json!({"state":"unknown"}));
    assert_eq!(code, 0);
    assert_eq!(v["ask"]["outcome"]["kind"], "goal_intake");
    assert_eq!(v["review"]["kind"], "needs_height");
    assert_eq!(v["review"]["footprint"]["areaM2"], "80");
    assert_eq!(v["review"]["footprint"]["omittedRecords"], 67);
    assert_eq!(
        v["review"]["question"]
            .as_str()
            .unwrap()
            .matches('？')
            .count(),
        1
    );
    let (code, v) = run(json!({"state":"user_conceptual","heightMm":2500}));
    assert_eq!(code, 0);
    assert_eq!(v["review"]["kind"], "concept_height_recorded");
    assert_eq!(v["review"]["conceptHeightMm"], 2500);
    assert!(v["review"]["question"].is_null());
    assert!(v["review"]["summary"]
        .as_str()
        .unwrap()
        .contains("尚未生成或提交模型"));
    let (code, v) = run(json!({"state":"conflicting_dimensions"}));
    assert_eq!(code, 0);
    assert_eq!(v["review"]["kind"], "source_blocked");
    let (code, _) = run(json!({"state":"unknown","heightMm":3000}));
    assert_eq!(code, 2);
    let (code, _) = run(json!({"state":"user_conceptual","heightMm":2500,"verified":true}));
    assert_eq!(code, 2);
}
