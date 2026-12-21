//! Independent candidate polygon and actual isolated native extrusion gate.
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
use tomoai_core::{
    site_profile::{propose_conceptual_prism, ConceptualPrismProposal, ConceptualScope, LocalGrid},
    site_profile_batch::{
        bind_conceptual_prism, ConceptExtrusionAssumptions, ConceptGroundAssumption,
        ConceptHeightAssumption,
    },
};
const RAW: &str = include_str!("../benchmarks/wish/real-site-marseille/projected-main-ring.json");
const CLI_SHA: &str = "f33816f2a1625ac6d5782d86b67d051787c249df7ab4d072969a8ab3ee089d55";
const ID: &str = "marseille-osm-concept-prism";
fn scope() -> ConceptualScope {
    ConceptualScope {
        grid: LocalGrid::Fine1Over1024M,
        source_ring_count: 1,
        reported_part_count: 0,
        source_geometry_complete: true,
    }
}
fn assumptions() -> ConceptExtrusionAssumptions {
    ConceptExtrusionAssumptions {
        ground: ConceptGroundAssumption::LocalZeroUnknownActualGroundAndPilotis,
        height: ConceptHeightAssumption::ReportedHeightSolidPrismOnly,
    }
}
fn l(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap()
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}
fn num(v: &Value) -> f64 {
    let n = v.as_f64().unwrap();
    assert!(n.is_finite());
    n
}
fn grid(v: &Value, k: &str) -> [i64; 2] {
    [v[k][0].as_i64().unwrap(), v[k][1].as_i64().unwrap()]
}
fn cross(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> i128 {
    (b[0] - a[0]) as i128 * (c[1] - a[1]) as i128 - (b[1] - a[1]) as i128 * (c[0] - a[0]) as i128
}
fn on(a: [i64; 2], b: [i64; 2], c: [i64; 2]) -> bool {
    cross(a, b, c) == 0 && (0..2).all(|i| c[i] >= a[i].min(b[i]) && c[i] <= a[i].max(b[i]))
}
fn contact(a: [i64; 2], b: [i64; 2], c: [i64; 2], d: [i64; 2]) -> bool {
    let x = cross(a, b, c);
    let y = cross(a, b, d);
    let z = cross(c, d, a);
    let w = cross(c, d, b);
    (x.signum() * y.signum() < 0 && z.signum() * w.signum() < 0)
        || on(a, b, c)
        || on(a, b, d)
        || on(c, d, a)
        || on(c, d, b)
}
fn audit(p: &[[i64; 2]]) -> Vec<i128> {
    let n = p.len();
    assert_eq!(n, 35);
    assert_eq!(p.iter().copied().collect::<BTreeSet<_>>().len(), n);
    let mut signs = vec![];
    for i in 0..n {
        let a = p[i];
        let b = p[(i + 1) % n];
        assert_ne!(a, b);
        let t = cross(p[(i + n - 1) % n], a, b).signum();
        assert_ne!(t, 0);
        signs.push(t);
        for j in i + 1..n {
            if j != (i + 1) % n && j != (i + n - 1) % n {
                assert!(!contact(a, b, p[j], p[(j + 1) % n]));
            }
        }
    }
    signs
}
fn candidate() -> (ConceptualPrismProposal, Vec<[i64; 2]>) {
    let d: Value = serde_json::from_str(RAW).unwrap();
    assert_eq!(d["source"]["way_id"], "5051212");
    assert_eq!(d["source"]["way_version"], "26");
    assert_eq!(d["height"]["mapped_tag_m"], 56);
    assert_eq!(
        d["source"]["building_subset_sha256"],
        "de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba"
    );
    let src = l(&d["vertices"]);
    let fine = l(&d["alternative_1_1024m"]["vertices"]);
    assert_eq!(src.len(), 35);
    assert_eq!(fine.len(), 35);
    let proposal = propose_conceptual_prism(RAW, scope()).unwrap();
    assert_eq!(proposal.source_way_id, "5051212");
    assert_eq!(proposal.vertices_m.len(), 35);
    assert_eq!(proposal.source_node_ids.len(), 35);
    assert_eq!(proposal.reported_height_m, 56.);
    assert_eq!(proposal.conceptual_origin_z_m, 0.);
    assert!(!proposal.ground_elevation_known && !proposal.execution_authorized);
    let mut p = vec![];
    let mut coarse = vec![];
    let mut max_error = 0_f64;
    for i in 0..35 {
        assert_eq!(src[i]["node_id"], fine[i]["node_id"]);
        assert_eq!(proposal.source_node_ids[i], text(&src[i]["node_id"]));
        let local = [
            num(&src[i]["local_projected_m"][0]),
            num(&src[i]["local_projected_m"][1]),
        ];
        let q = local.map(|x| (x * 1024.).round_ties_even() as i64);
        assert_eq!(q, grid(&fine[i], "grid_1_1024m_indices"));
        p.push(q);
        let q0 = local.map(|x| (x * 8.).round_ties_even() as i64);
        assert_eq!(q0, grid(&src[i], "grid_125mm_indices"));
        coarse.push(q0);
        let metres = q.map(|x| x as f64 / 1024.);
        assert_eq!(proposal.vertices_m[i], metres);
        max_error = max_error.max((metres[0] - local[0]).hypot(metres[1] - local[1]));
    }
    assert_eq!(proposal.source_node_ids[0], "33955459");
    assert_eq!(
        proposal
            .source_node_ids
            .iter()
            .collect::<BTreeSet<_>>()
            .len(),
        35
    );
    let fine_turns = audit(&p);
    let coarse_turns = audit(&coarse);
    assert_eq!(
        (0..35)
            .filter(|i| fine_turns[*i] != coarse_turns[*i])
            .collect::<Vec<_>>(),
        vec![9, 26]
    );
    let signed: i128 = (0..35)
        .map(|i| {
            p[i][0] as i128 * p[(i + 1) % 35][1] as i128
                - p[i][1] as i128 * p[(i + 1) % 35][0] as i128
        })
        .sum();
    assert_eq!(signed, -6_980_008_564);
    let area = signed.unsigned_abs() as f64 / (2. * 1024. * 1024.);
    assert_eq!(area, 1745002141_f64 / 524288.);
    assert_eq!(proposal.quantized_area_m2, area);
    assert_eq!(area * 56., 12215014987_f64 / 65536.);
    assert!(max_error <= 2_f64.sqrt() / 2048.);
    assert!((proposal.max_quantization_error_m - max_error).abs() < 1e-9);
    (proposal, p)
}
#[test]
fn original_shape_candidate_without_execution() {
    let (p, _) = candidate();
    let b = bind_conceptual_prism(RAW, scope(), &p, ID, assumptions()).unwrap();
    assert_eq!(b.body_id(), ID);
    assert_eq!(b.proposal(), &p);
    let cmd: Value = serde_json::from_str(&b.batch_json().unwrap()).unwrap();
    assert_eq!(cmd["schema"], "tomo.cli.kernel-batch/1");
    assert_eq!(cmd["expected_revision"], 0);
    assert_eq!(l(&cmd["commands"]).len(), 1);
    assert_eq!(cmd["commands"][0]["type"], "extrude_profile_options");
    let mut bad = p.clone();
    bad.vertices_m[0][0] += 1. / 1024.;
    assert!(bind_conceptual_prism(RAW, scope(), &bad, ID, assumptions()).is_err());
    let mut bad = p;
    bad.reported_height_m = 55.;
    assert!(bind_conceptual_prism(RAW, scope(), &bad, ID, assumptions()).is_err());
    let mut s = scope();
    s.grid = LocalGrid::Coarse125Mm;
    assert!(propose_conceptual_prism(RAW, s).is_err());
    s = scope();
    s.reported_part_count = 1;
    assert!(propose_conceptual_prism(RAW, s).is_err());
    s = scope();
    s.source_ring_count = 2;
    assert!(propose_conceptual_prism(RAW, s).is_err());
    s = scope();
    s.source_geometry_complete = false;
    assert!(propose_conceptual_prism(RAW, s).is_err());
    let mut forged: Value = serde_json::from_str(RAW).unwrap();
    forged["alternative_1_1024m"]["vertices"][0]["grid_1_1024m_indices"][0] = json!(0);
    assert!(propose_conceptual_prism(&forged.to_string(), scope()).is_err());
}
fn point(v: &Value) -> [f64; 3] {
    [num(&v["x"]), num(&v["y"]), num(&v["z"])]
}
fn rows(v: &Value, n: usize) -> BTreeMap<&str, &Value> {
    assert_eq!(l(v).len(), n);
    let m: BTreeMap<_, _> = l(v).iter().map(|r| (text(&r["id"]), r)).collect();
    assert_eq!(m.len(), n);
    m
}
type P3 = [i64; 3];
fn pair3(a: P3, b: P3) -> (P3, P3) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}
fn native_body(path: &Path, p: &[[i64; 2]]) -> String {
    let a: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(a["revision"], 1);
    assert_eq!(a["cursor"], 1);
    assert_eq!(l(&a["edits"]).len(), 1);
    assert_eq!(l(&a["current"]).len(), 1);
    let idx = a["current"][0].as_u64().unwrap() as usize;
    let s = &l(&a["snapshots"])[idx];
    assert_eq!(s["kind"], "body");
    let raw = text(&s["archive"]);
    let b: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(b["schema"], "tomo.brep/2");
    assert_eq!(b["id"], ID);
    let f = &b["placement"];
    assert_eq!(point(&f["x_axis"]), [1., 0., 0.]);
    assert_eq!(point(&f["y_axis"]), [0., 1., 0.]);
    assert_eq!(point(&f["normal"]), [0., 0., 1.]);
    let origin = point(&f["origin"]);
    let v = rows(&b["vertices"], 70);
    let e = rows(&b["edges"], 105);
    let co = rows(&b["coedges"], 210);
    let loops = rows(&b["loops"], 37);
    let faces = rows(&b["faces"], 37);
    let sh = l(&b["shells"]);
    assert_eq!(sh.len(), 1);
    assert_eq!(sh[0]["kind"], "outer");
    assert_eq!(l(&sh[0]["faces"]).len(), 37);
    assert_eq!(
        l(&sh[0]["faces"]).iter().map(text).collect::<BTreeSet<_>>(),
        faces.keys().copied().collect()
    );
    let mut actual_points = BTreeMap::new();
    let q3 = |q: [i64; 2], z| [q[0], q[1], z];
    let h = 56 * 1024;
    let want_points: BTreeSet<_> = p.iter().flat_map(|q| [q3(*q, 0), q3(*q, h)]).collect();
    let mut found = BTreeSet::new();
    for (id, x) in &v {
        let q = point(&x["position"]);
        let q = std::array::from_fn(|i| {
            let n = (q[i] + origin[i]) * 1024.;
            assert_eq!(n, n.round());
            n as i64
        });
        assert!(found.insert(q), "duplicate actual vertex");
        actual_points.insert(*id, q);
    }
    assert_eq!(found, want_points);
    let mut want_edges = BTreeSet::new();
    for i in 0..35 {
        let a = p[i];
        let b = p[(i + 1) % 35];
        for z in [0, h] {
            want_edges.insert(pair3(q3(a, z), q3(b, z)));
        }
        want_edges.insert(pair3(q3(a, 0), q3(a, h)));
    }
    assert_eq!(want_edges.len(), 105);
    let mut actual_edges = BTreeSet::new();
    for edge in e.values() {
        let a = text(&edge["start"]);
        let z = text(&edge["end"]);
        assert_eq!(edge["curve"]["kind"], "line");
        assert_eq!(point(&edge["curve"]["start"]), point(&v[a]["position"]));
        assert_eq!(point(&edge["curve"]["end"]), point(&v[z]["position"]));
        assert!(actual_edges.insert(pair3(actual_points[a], actual_points[z])));
    }
    assert_eq!(
        actual_edges, want_edges,
        "source boundary and all 35 vertical rails must be retained"
    );
    let mut owners = BTreeMap::new();
    for (id, c) in &co {
        let edge = text(&c["edge"]);
        assert!(e.contains_key(edge));
        *owners.entry(edge).or_insert(0) += 1;
        let twin = co[text(&c["twin"])];
        assert_eq!(text(&twin["twin"]), *id);
        assert_eq!(twin["edge"], c["edge"]);
        assert!(matches!(text(&c["orientation"]), "forward" | "reversed"));
        assert_ne!(twin["orientation"], c["orientation"]);
    }
    assert_eq!(owners.len(), 105);
    assert!(owners.values().all(|n| *n == 2));
    let mut used_l = BTreeSet::new();
    let mut used_c = BTreeSet::new();
    let mut caps = BTreeSet::new();
    let mut side_count = 0;
    for face in faces.values() {
        assert_eq!(face["surface"]["kind"], "plane");
        assert!(l(&face["inner_loops"]).is_empty());
        let lid = text(&face["outer_loop"]);
        assert!(used_l.insert(lid));
        let cl = l(&loops[lid]["coedges"]);
        let fr = &face["surface"]["frame"];
        let nn = point(&fr["normal"]);
        let oo = point(&fr["origin"]);
        assert!((nn.iter().map(|x| x * x).sum::<f64>() - 1.).abs() < 1e-10);
        let cycle: Vec<_> = cl
            .iter()
            .map(|r| {
                let cid = text(r);
                assert!(used_c.insert(cid));
                let cc = co[cid];
                let edge = e[text(&cc["edge"])];
                let a = text(&edge["start"]);
                let z = text(&edge["end"]);
                for k in [a, z] {
                    let x = point(&v[k]["position"]);
                    assert!(
                        (0..3).map(|j| (x[j] - oo[j]) * nn[j]).sum::<f64>().abs() < 1e-8,
                        "vertex off declared plane"
                    );
                }
                if cc["orientation"] == "forward" {
                    (a, z)
                } else {
                    (z, a)
                }
            })
            .collect();
        for i in 0..cycle.len() {
            assert_eq!(cycle[i].1, cycle[(i + 1) % cycle.len()].0);
        }
        if cl.len() == 35 {
            let z = actual_points[cycle[0].0][2];
            assert!(z == 0 || z == h);
            assert!(caps.insert(z));
            assert!(cycle
                .iter()
                .all(|(a, b)| actual_points[a][2] == z && actual_points[b][2] == z));
            assert_eq!(nn[0], 0.);
            assert_eq!(nn[1], 0.);
            assert_eq!(nn[2].abs(), 1.);
        } else {
            assert_eq!(cl.len(), 4);
            side_count += 1;
            assert_eq!(nn[2], 0.);
        }
    }
    assert_eq!(caps, BTreeSet::from([0, h]));
    assert_eq!(side_count, 35);
    assert_eq!(used_l.len(), 37);
    assert_eq!(used_c.len(), 210);
    raw.into()
}
fn new_file(p: &Path, b: &[u8]) {
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .unwrap();
    f.write_all(b).unwrap();
    f.sync_all().unwrap();
}
fn sha(p: &Path) -> String {
    let r = Command::new("sha256sum").arg(p).output().unwrap();
    assert!(r.status.success());
    String::from_utf8(r.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .into()
}
fn invoke(cli: &Path, dir: &Path, label: &str, args: &[&str]) -> bool {
    let r = Command::new(cli)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    new_file(&dir.join(format!("{label}.stdout")), &r.stdout);
    new_file(&dir.join(format!("{label}.stderr")), &r.stderr);
    println!(
        "{label}: status {:?}, {} {}",
        r.status.code(),
        String::from_utf8_lossy(&r.stdout),
        String::from_utf8_lossy(&r.stderr)
    );
    r.status.success()
}
fn receipt(dir: &Path, name: &str, status: &str, names: &[&str]) {
    let files:BTreeMap<_,_>=names.iter().filter(|n|dir.join(n).is_file()).map(|n|(*n,json!({"sha256":sha(&dir.join(n)),"bytes":fs::metadata(dir.join(n)).unwrap().len()}))).collect();
    new_file(&dir.join(name),&serde_json::to_vec_pretty(&json!({"scope":"reported-height local-zero conceptual flat OSM prism, not actual occupancy, ground or building reconstruction","status":status,"native_cli_sha256":CLI_SHA,"files":files})).unwrap())
}
#[test]
#[ignore = "requires pinned actual native CLI + new scratch output directory"]
fn actual_osm_35_node_native_prism() {
    run_actual_osm(true);
}
#[test]
#[ignore = "requires pinned native CLI and exclusive scratch output; topology-only is not external STEP acceptance"]
fn actual_osm_native_topology_only() {
    run_actual_osm(false);
}
fn run_actual_osm(require_step: bool) {
    let cli = PathBuf::from(std::env::var("TOMOAI_NATIVE_CLI").expect("trusted pinned native CLI"))
        .canonicalize()
        .unwrap();
    assert_eq!(sha(&cli), CLI_SHA);
    let dir =
        PathBuf::from(std::env::var("TOMOAI_SITE_ARTIFACT_DIR").expect("new scratch output dir"));
    assert!(dir.is_absolute());
    fs::create_dir(&dir).expect("exclusive output dir");
    println!("actual OSM artifacts: {}", dir.display());
    let (p, ring) = candidate();
    let plan = bind_conceptual_prism(RAW, scope(), &p, ID, assumptions()).unwrap();
    new_file(&dir.join("source.json"), RAW.as_bytes());
    new_file(
        &dir.join("proposal.json"),
        &serde_json::to_vec_pretty(&p).unwrap(),
    );
    new_file(
        &dir.join("create.json"),
        plan.batch_json().unwrap().as_bytes(),
    );
    let made = invoke(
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
    );
    if !made {
        receipt(
            &dir,
            "blocked-receipt.json",
            "actual_native_extrusion_refused",
            &[
                "source.json",
                "proposal.json",
                "create.json",
                "create.stdout",
                "create.stderr",
                "created.checkpoint.json",
            ],
        );
        assert!(
            !dir.join("created.checkpoint.json").exists(),
            "refusal must not publish checkpoint"
        );
        panic!("native 35-node extrusion genuinely refused; no STEP substitute");
    }
    let path = dir.join("created.checkpoint.json");
    let raw = fs::read(&path).unwrap();
    let b = native_body(&path, &ring);
    new_file(&dir.join("actual-body.json"), b.as_bytes());
    receipt(
        &dir,
        "native-topology-receipt.json",
        "actual_native_topology_verified_external_pending",
        &[
            "source.json",
            "proposal.json",
            "create.json",
            "created.checkpoint.json",
            "actual-body.json",
            "create.stdout",
            "create.stderr",
        ],
    );
    assert!(!invoke(
        &cli,
        &dir,
        "no-clobber",
        &[
            "kernel",
            "apply",
            "--commands",
            "create.json",
            "--checkpoint-out",
            "created.checkpoint.json"
        ]
    ));
    assert_eq!(fs::read(&path).unwrap(), raw);
    if !require_step {
        return;
    }
    let mut exports_ok = true;
    for schema in ["ap214", "ap242"] {
        let name = format!("nominal-{schema}.step");
        let success = invoke(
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
        );
        if success {
            assert!(fs::read(dir.join(&name))
                .unwrap()
                .starts_with(b"ISO-10303-21;"));
        } else {
            assert!(!dir.join(&name).exists());
            exports_ok = false;
        }
    }
    assert_eq!(fs::read(&path).unwrap(), raw);
    receipt(
        &dir,
        "step-export-receipt.json",
        if exports_ok {
            "actual_native_step_files_exported_external_pending"
        } else {
            "actual_step_export_refused_or_partial"
        },
        &[
            "source.json",
            "created.checkpoint.json",
            "actual-body.json",
            "nominal-ap214.step",
            "nominal-ap242.step",
            "export-ap214.stdout",
            "export-ap214.stderr",
            "export-ap242.stdout",
            "export-ap242.stderr",
        ],
    );
    assert!(
        exports_ok,
        "native STEP refusal remains blocked, actual native topology may separately qualify"
    );
}
