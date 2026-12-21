#![cfg(feature = "kernel-fixture")]
//! Independent actual checkpoint and derived preview readback gate. Test-only
//! bridge process; no TS planner/lifecycle, no live desktop claim.
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    process::Command,
    time::Duration,
};
use tomoai_core::{
    host::{HostLifecycle, HostState, Inspection, InspectionTarget},
    kernel_bridge::{KernelBridge, KernelObservation},
    planner::plan,
    types::{ArrayIntent, ErrorCode, Fault, LocalPlan, Result, Snapshot},
};
fn case(id: &str) -> Value {
    let v: Value =
        serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap();
    v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap()
        .clone()
}
fn intent(id: &str) -> ArrayIntent {
    match plan(case(id)["prompt"].as_str().unwrap()) {
        LocalPlan::Proposal {
            intent,
            model_calls: 0,
        } => intent,
        x => panic!("expected local Rust proposal: {x:?}"),
    }
}
fn string(v: &Value) -> &str {
    v.as_str().expect("text field")
}
fn list(v: &Value) -> &Vec<Value> {
    v.as_array().expect("list field")
}
fn num(v: &Value) -> f64 {
    let n = v.as_f64().expect("number");
    assert!(n.is_finite());
    n
}
fn vec(v: &Value) -> [f64; 3] {
    [num(&v["x"]), num(&v["y"]), num(&v["z"])]
}
fn arr(v: &Value) -> [f64; 3] {
    assert_eq!(list(v).len(), 3);
    [num(&v[0]), num(&v[1]), num(&v[2])]
}
fn rows(v: &Value, n: usize) -> BTreeMap<&str, &Value> {
    let l = list(v);
    assert_eq!(l.len(), n);
    let m: BTreeMap<_, _> = l.iter().map(|r| (string(&r["id"]), r)).collect();
    assert_eq!(m.len(), n);
    m
}
fn posed(p: [f64; 3], f: &Value) -> [f64; 3] {
    assert_eq!(vec(&f["x_axis"]), [1., 0., 0.]);
    assert_eq!(vec(&f["y_axis"]), [0., 1., 0.]);
    assert_eq!(vec(&f["normal"]), [0., 0., 1.]);
    let o = vec(&f["origin"]);
    std::array::from_fn(|i| 1000. * (o[i] + p[i]))
}
#[derive(Debug, Clone, PartialEq)]
struct Body {
    raw: String,
    min: [f64; 3],
    size: [f64; 3],
}
type Scene = BTreeMap<String, Body>;
fn bounds(p: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    assert!(!p.is_empty());
    let low = std::array::from_fn(|i| p.iter().map(|x| x[i]).fold(f64::INFINITY, f64::min));
    let high: [f64; 3] =
        std::array::from_fn(|i| p.iter().map(|x| x[i]).fold(f64::NEG_INFINITY, f64::max));
    let sz = std::array::from_fn(|i| high[i] - low[i]);
    assert!(sz.iter().all(|x| *x > 0.));
    (low, sz)
}
fn body(raw: &str) -> (String, Body) {
    let b: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(b["schema"], "tomo.brep/2");
    let vertices = rows(&b["vertices"], 8);
    let edges = rows(&b["edges"], 12);
    let coedges = rows(&b["coedges"], 24);
    let loops = rows(&b["loops"], 6);
    let faces = rows(&b["faces"], 6);
    let shells = list(&b["shells"]);
    assert_eq!(shells.len(), 1);
    assert_eq!(shells[0]["kind"], "outer");
    assert_eq!(
        list(&shells[0]["faces"])
            .iter()
            .map(string)
            .collect::<BTreeSet<_>>(),
        faces.keys().copied().collect()
    );
    let mut pairs = BTreeSet::new();
    for e in edges.values() {
        let a = string(&e["start"]);
        let z = string(&e["end"]);
        let p = vec(&vertices[a]["position"]);
        let q = vec(&vertices[z]["position"]);
        assert_eq!(p.iter().zip(q).filter(|(x, y)| **x != *y).count(), 1);
        assert!(pairs.insert(if a < z { (a, z) } else { (z, a) }));
        assert_eq!(e["curve"]["kind"], "line");
        assert_eq!(vec(&e["curve"]["start"]), p);
        assert_eq!(vec(&e["curve"]["end"]), q);
    }
    let mut edge_owners = BTreeMap::new();
    for (id, c) in &coedges {
        let e = string(&c["edge"]);
        assert!(edges.contains_key(e));
        *edge_owners.entry(e).or_insert(0) += 1;
        let twin = coedges[string(&c["twin"])];
        assert_eq!(string(&twin["twin"]), *id);
        assert_eq!(twin["edge"], c["edge"]);
        assert!(matches!(string(&c["orientation"]), "forward" | "reversed"));
        assert_ne!(twin["orientation"], c["orientation"]);
    }
    assert!(edge_owners.values().all(|v| *v == 2));
    assert_eq!(edge_owners.len(), 12);
    let mut seen_loops = BTreeSet::new();
    let mut seen_coedges = BTreeSet::new();
    for f in faces.values() {
        assert_eq!(f["surface"]["kind"], "plane");
        assert!(list(&f["inner_loops"]).is_empty());
        let l = string(&f["outer_loop"]);
        assert!(seen_loops.insert(l));
        let cl = list(&loops[l]["coedges"]);
        assert_eq!(cl.len(), 4);
        let frame = &f["surface"]["frame"];
        let o = vec(&frame["origin"]);
        let n = vec(&frame["normal"]);
        let e: Vec<_> = cl
            .iter()
            .map(|v| {
                let k = string(v);
                assert!(seen_coedges.insert(k));
                let c = coedges[k];
                let e = edges[string(&c["edge"])];
                let a = string(&e["start"]);
                let z = string(&e["end"]);
                let p = vec(&vertices[a]["position"]);
                assert!((0..3).map(|i| (p[i] - o[i]) * n[i]).sum::<f64>().abs() < 1e-10);
                if c["orientation"] == "forward" {
                    (a, z)
                } else {
                    (z, a)
                }
            })
            .collect();
        for k in 0..4 {
            assert_eq!(e[k].1, e[(k + 1) % 4].0);
        }
    }
    assert_eq!(seen_loops.len(), 6);
    assert_eq!(seen_coedges.len(), 24);
    let p: Vec<_> = vertices
        .values()
        .map(|v| posed(vec(&v["position"]), &b["placement"]))
        .collect();
    let (low, size) = bounds(&p);
    let high: [f64; 3] =
        std::array::from_fn(|i| p.iter().map(|x| x[i]).fold(f64::NEG_INFINITY, f64::max));
    let corner: BTreeSet<_> = p
        .iter()
        .map(|q| {
            let mut mask = 0;
            for i in 0..3 {
                assert!(q[i] == low[i] || q[i] == high[i]);
                if q[i] == high[i] {
                    mask |= 1 << i;
                }
            }
            mask
        })
        .collect();
    assert_eq!(corner.len(), 8);
    (
        string(&b["id"]).into(),
        Body {
            raw: raw.into(),
            min: low,
            size,
        },
    )
}
fn read(o: &KernelObservation) -> Scene {
    let a: Value = serde_json::from_str(&o.archive).unwrap();
    assert!(matches!(
        string(&a["schema"]),
        "tomo.session-history/1"
            | "tomo.session-history/2"
            | "tomo.session-history/3"
            | "tomo.session-history/4"
    ));
    assert_eq!(a["revision"].as_u64().unwrap(), o.revision);
    assert_eq!(a["cursor"].as_u64().unwrap(), o.undo_depth);
    assert_eq!(list(&a["edits"]).len() as u64 - o.undo_depth, o.redo_depth);
    let snaps = list(&a["snapshots"]);
    let current = list(&a["current"]);
    let mut seen = BTreeSet::new();
    let mut out = Scene::new();
    for i in current {
        let idx = usize::try_from(i.as_u64().unwrap()).unwrap();
        assert!(seen.insert(idx));
        let s = &snaps[idx];
        assert_eq!(s["kind"], "body");
        let (id, b) = body(string(&s["archive"]));
        assert!(out.insert(id, b).is_none());
    }
    out
}
fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= 0.01)
}
fn initial(o: &KernelObservation, large: bool) -> Scene {
    let s = read(o);
    assert_eq!(s.len(), if large { 1000 } else { 1 });
    assert!(near(s["C0"].min, [0., 0., 0.]));
    assert!(near(s["C0"].size, [500., 500., 3600.]));
    if large {
        for j in 0..999 {
            let id = format!("D{}", j + 1);
            assert!(near(
                s[&id].min,
                [8000. * (j % 37) as f64, 8000. * (1 + j / 37) as f64, 0.]
            ));
            assert!(near(s[&id].size, [500., 500., 3600.]));
        }
    }
    s
}
fn expected(c: &Value) -> Vec<[f64; 3]> {
    list(&c["copy_min_mm"]).iter().map(arr).collect()
}
fn verify(c: &Value, before: &Scene, after: &Scene) -> bool {
    let mut positions = expected(c);
    if after.len() != before.len() + positions.len()
        || before.iter().any(|(id, b)| after.get(id) != Some(b))
    {
        return false;
    }
    for (id, b) in after.iter().filter(|(id, _)| !before.contains_key(*id)) {
        if !near(b.size, arr(&c["new_size_mm"])) {
            return false;
        }
        let Some(k) = positions.iter().position(|p| near(*p, b.min)) else {
            return false;
        };
        positions.remove(k);
        if after.iter().any(|(x, v)| {
            x != id
                && (0..3)
                    .all(|i| b.min[i] < v.min[i] + v.size[i] && v.min[i] < b.min[i] + b.size[i])
        }) {
            return false;
        }
    }
    positions.is_empty()
}
fn preview(c: &Value, initial: &Scene, views: &Value) -> bool {
    let mut positions = expected(c);
    let mut source_seen = false;
    let mut ids = BTreeSet::new();
    if list(views).len() != positions.len() + 1 {
        return false;
    }
    for v in list(views) {
        let id = string(&v["entityId"]);
        if !ids.insert(id) {
            return false;
        }
        let d = &v["display"];
        if d["kind"] != "body" || d["status"] != "ready" {
            return false;
        }
        let p: Vec<_> = list(&d["positions"])
            .iter()
            .map(|p| posed(arr(p), &d["placement"]))
            .collect();
        let (min, size) = bounds(&p);
        if id == "C0" {
            source_seen = near(min, initial["C0"].min) && near(size, initial["C0"].size);
            continue;
        }
        if initial.contains_key(id) || !near(size, arr(&c["new_size_mm"])) {
            return false;
        }
        let Some(k) = positions.iter().position(|p| near(*p, min)) else {
            return false;
        };
        positions.remove(k);
    }
    source_seen && positions.is_empty()
}
fn bridge(large: bool) -> KernelBridge {
    let wasm =
        std::env::var("TOMOAI_KERNEL_WASM_JS").expect("opt-in pinned actual WASM path required");
    let mut c = Command::new("node");
    c.current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "benchmarks/runner/kernel-stdio.ts",
            "--scene-size",
            if large { "1000" } else { "1" },
        ])
        .env("TOMOAI_KERNEL_WASM_JS", wasm);
    KernelBridge::spawn(c, Duration::from_secs(180)).expect("actual pinned product bridge setup")
}
fn no_write(a: &KernelObservation, b: &KernelObservation) {
    assert_eq!(a.archive, b.archive);
    assert_eq!(a.revision, b.revision);
    assert_eq!(a.undo_depth, b.undo_depth);
    assert_eq!(a.redo_depth, b.redo_depth);
    assert_eq!(read(a), read(b));
}
fn verify_inspection(
    c: &Value,
    base: &KernelObservation,
    initial: &Scene,
    i: &Inspection,
    t: &InspectionTarget,
) -> Result<()> {
    let check = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let o: KernelObservation = serde_json::from_value(i.facts["committed"].clone())
            .expect("actual committed observation");
        match t {
            InspectionTarget::Draft(_) => {
                assert_eq!(i.facts["scope"], "kernel-preview-display");
                no_write(base, &o);
                assert!(preview(c, initial, &i.facts["previewViews"]));
            }
            InspectionTarget::Committed(r) => {
                assert_eq!(i.facts["scope"], "kernel-committed");
                let s = read(&o);
                assert!(verify(c, initial, &s));
                assert_eq!(o.revision, base.revision + 1);
                assert_eq!(o.undo_depth, base.undo_depth + 1);
                assert_eq!(o.redo_depth, 0);
                let actual = s
                    .keys()
                    .filter(|k| !initial.contains_key(*k))
                    .cloned()
                    .collect::<BTreeSet<_>>();
                assert_eq!(actual, r.created.iter().cloned().collect());
            }
        }
    }));
    if check.is_ok() {
        Ok(())
    } else {
        Err(Fault::new(
            ErrorCode::InvalidIntent,
            "independent actual checkpoint / preview verification failed",
        ))
    }
}
fn actual(id: &str, large: bool, unknown_recovery: bool) {
    actual_with_cold(id, large, unknown_recovery, false)
}
fn actual_with_cold(id: &str, large: bool, unknown_recovery: bool, cold: bool) {
    let mut adapter = bridge(large);
    let base = adapter.read().unwrap();
    let original = initial(&base, large);
    let expected = case(if id.starts_with('N') || id == "C5" {
        "C1"
    } else {
        id
    });
    let vbase = base.clone();
    let voriginal = original.clone();
    let vexpected = expected.clone();
    let mut h = HostLifecycle::new(
        adapter,
        move |i: &Inspection, _intent: &ArrayIntent, _snapshot: &Snapshot, t: &InspectionTarget| {
            verify_inspection(&vexpected, &vbase, &voriginal, i, t)
        },
    );
    let p = h.preview(&intent(id)).expect("actual checked preview");
    let HostState::AwaitingConfirmation { draft } = p else {
        panic!("not awaiting actual fixture confirmation")
    };
    no_write(&base, &h.host_mut().read().unwrap());
    let event = h.host_mut().confirmation_event(&draft).unwrap();
    if id == "N3" {
        assert_eq!(h.cancel().unwrap(), HostState::Cancelled);
        no_write(&base, &h.host_mut().read().unwrap());
        return;
    }
    if id == "N4" || id == "N5" {
        if id == "N4" {
            h.host_mut().human_move("C0", [0., 0., 100.]).unwrap();
        } else {
            h.host_mut().human_select("D1").unwrap();
        }
        let user = h.host_mut().read().unwrap();
        if id == "N4" {
            assert_eq!(user.revision, base.revision + 1);
            assert_eq!(user.undo_depth, base.undo_depth + 1);
            let s = read(&user);
            assert_eq!(s.len(), original.len());
            for (id, b) in &original {
                let a = &s[id];
                if id == "C0" {
                    assert!(near(a.min, [0., 0., 100.]));
                    assert!(near(a.size, b.size));
                } else {
                    assert_eq!(a, b);
                }
            }
        } else {
            no_write(&base, &user);
        }
        assert_eq!(h.confirm(&event).unwrap_err().code, ErrorCode::Stale);
        no_write(&user, &h.host_mut().read().unwrap());
        return;
    }
    if id == "C5" {
        h.host_mut().set_faults(true, unknown_recovery).unwrap();
    }
    let result = h.confirm(&event);
    let committed = if unknown_recovery {
        assert_eq!(result.unwrap_err().code, ErrorCode::Unknown);
        assert!(matches!(h.state(), HostState::Unknown { .. }));
        let after_loss = h.host_mut().read().unwrap();
        assert_eq!(after_loss.revision, base.revision + 1);
        assert!(verify(&expected, &original, &read(&after_loss)));
        assert_eq!(h.confirm(&event).unwrap_err().code, ErrorCode::Unknown);
        no_write(&after_loss, &h.host_mut().read().unwrap());
        h.host_mut().set_faults(false, false).unwrap();
        h.recover().expect("query original request, no replay")
    } else {
        result.expect("actual commit")
    };
    assert!(matches!(
        committed,
        HostState::Committed { verified: true, .. }
    ));
    let after = h.host_mut().read().unwrap();
    let after_scene = read(&after);
    assert!(verify(&expected, &original, &after_scene));
    assert_eq!(after.revision, base.revision + 1);
    assert_eq!(after.undo_depth, base.undo_depth + 1);
    assert_eq!(after.redo_depth, 0);
    if id == "C5" {
        assert_eq!(h.confirm(&event).unwrap(), committed);
        no_write(&after, &h.host_mut().read().unwrap());
    }
    h.host_mut().undo().unwrap();
    let undone = h.host_mut().read().unwrap();
    assert_eq!(undone.revision, after.revision + 1);
    assert_eq!(undone.undo_depth, base.undo_depth);
    assert_eq!(undone.redo_depth, 1);
    assert_eq!(read(&undone), original);
    h.host_mut().redo().unwrap();
    let redone = h.host_mut().read().unwrap();
    assert_eq!(redone.revision, undone.revision + 1);
    assert_eq!(redone.undo_depth, after.undo_depth);
    assert_eq!(redone.redo_depth, 0);
    assert_eq!(read(&redone), after_scene);
    if cold {
        assert_eq!(id, "C1");
        let source_pid = h.host().fixture_process_id();
        let old_document = draft.binding.document.clone();
        drop(h);
        cold_readback("C1", large, source_pid, &old_document, &base, &after);
    }
}
#[test]
#[ignore = "requires pinned actual product-WASM Node fixture"]
fn c1_actual_one() {
    actual("C1", false, false)
}
#[test]
#[ignore = "requires pinned actual product-WASM Node fixture"]
fn c1_actual_1000() {
    actual("C1", true, false)
}
#[test]
#[ignore = "requires pinned actual product-WASM Node fixture"]
fn c2_c3_actual_one() {
    actual("C2", false, false);
    actual("C3", false, false)
}
#[test]
#[ignore = "requires pinned actual product-WASM Node fixture"]
fn n3_n4_actual_one() {
    actual("N3", false, false);
    actual("N4", false, false)
}
#[test]
#[ignore = "requires pinned actual product-WASM Node fixture"]
fn n5_actual_1000() {
    actual("N5", true, false)
}
#[test]
#[ignore = "requires pinned actual product-WASM Node fixture"]
fn c5_actual_lost_reply() {
    actual("C5", false, false);
    actual("C5", false, true)
}

mod move_gate {
    use super::*;
    use tomoai_core::{
        move_contract::MoveIntent,
        move_planner::{plan_move, MovePlan},
    };
    fn move_bridge(large: bool) -> KernelBridge {
        let wasm = std::env::var("TOMOAI_KERNEL_WASM_JS").expect("explicit pinned artifact");
        let mut c = Command::new("node");
        c.current_dir(env!("CARGO_MANIFEST_DIR"))
            .args([
                "benchmarks/runner/kernel-stdio.ts",
                "--scene-size",
                if large { "1000" } else { "1" },
                "--operation",
                "move",
            ])
            .env("TOMOAI_KERNEL_WASM_JS", wasm);
        KernelBridge::spawn(c, Duration::from_secs(180)).expect("actual move fixture")
    }
    fn move_intent() -> MoveIntent {
        let p = case("C4");
        let MovePlan::Proposal {
            intent,
            model_calls: 0,
        } = plan_move(string(&p["prompt"]))
        else {
            panic!("C4 must be deterministic typed move")
        };
        assert_eq!(intent.delta_mm, arr(&p["min_mm"]));
        assert_eq!(p["new_count"], 0);
        intent
    }
    fn translated(before: &Scene, after: &Scene, target: [f64; 3]) {
        assert_eq!(before.len(), after.len());
        assert_eq!(
            before.keys().collect::<Vec<_>>(),
            after.keys().collect::<Vec<_>>()
        );
        for (id, b) in before {
            let a = &after[id];
            if id != "C0" {
                assert_eq!(
                    a, b,
                    "protected {id} original raw archive or geometry changed"
                );
                continue;
            }
            assert!(near(a.min, target), "C0 target world minimum");
            assert!(near(a.size, b.size), "C0 size");
            let mut old: Value = serde_json::from_str(&b.raw).unwrap();
            let new: Value = serde_json::from_str(&a.raw).unwrap();
            assert_eq!(old["id"], "C0");
            assert_eq!(new["id"], "C0");
            let from = vec(&old["placement"]["origin"]);
            let to = vec(&new["placement"]["origin"]);
            assert_eq!(
                to,
                std::array::from_fn(|i| from[i] + (target[i] - b.min[i]) / 1000.)
            );
            old["placement"]["origin"] = new["placement"]["origin"].clone();
            assert_eq!(
                old, new,
                "C0 raw local B-Rep, masters, topology, ID or nontranslation placement changed"
            );
        }
    }
    fn move_preview(views: &Value, initial: &Scene, target: [f64; 3]) {
        let v = list(views);
        assert_eq!(v.len(), 1, "exactly one updated source view");
        assert_eq!(v[0]["entityId"], "C0");
        let d = &v[0]["display"];
        assert_eq!(d["kind"], "body");
        assert_eq!(d["status"], "ready");
        let p: Vec<_> = list(&d["positions"])
            .iter()
            .map(|p| posed(arr(p), &d["placement"]))
            .collect();
        let (min, size) = bounds(&p);
        assert!(near(min, target));
        assert!(near(size, initial["C0"].size));
    }
    fn checked(
        i: &Inspection,
        t: &InspectionTarget<MoveIntent>,
        base: &KernelObservation,
        original: &Scene,
        target: [f64; 3],
    ) -> Result<()> {
        let v = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let o: KernelObservation =
                serde_json::from_value(i.facts["committed"].clone()).expect("actual observation");
            match t {
                InspectionTarget::Draft(d) => {
                    assert_eq!(d.selected_body_id.as_deref(), Some("C0"));
                    assert_eq!(i.facts["scope"], "kernel-preview-display");
                    no_write(base, &o);
                    move_preview(&i.facts["previewViews"], original, target);
                }
                InspectionTarget::Committed(r) => {
                    assert_eq!(i.facts["scope"], "kernel-committed");
                    assert!(r.created.is_empty() && r.removed.is_empty());
                    assert_eq!(r.updated, vec!["C0"]);
                    assert_eq!(o.revision, base.revision + 1);
                    assert_eq!(o.undo_depth, base.undo_depth + 1);
                    assert_eq!(o.redo_depth, 0);
                    translated(original, &read(&o), target);
                }
            }
        }));
        if v.is_ok() {
            Ok(())
        } else {
            Err(Fault::new(
                ErrorCode::InvalidIntent,
                "independent C4 readback mismatch",
            ))
        }
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Run {
        Commit,
        Cancel,
        UserMove,
        UserSelect,
        Lost,
        Unknown,
    }
    fn actual_move(large: bool, run: Run) {
        actual_move_with_cold(large, run, false)
    }
    fn actual_move_with_cold(large: bool, run: Run, cold: bool) {
        let mut adapter = move_bridge(large);
        let base = adapter.read().unwrap();
        let original = initial(&base, large);
        let target = arr(&case("C4")["min_mm"]);
        let b = base.clone();
        let s = original.clone();
        let mut h = HostLifecycle::new(
            adapter,
            move |i: &Inspection,
                  _: &MoveIntent,
                  _: &Snapshot,
                  t: &InspectionTarget<MoveIntent>| checked(i, t, &b, &s, target),
        );
        let p = h.preview(&move_intent()).expect("verified actual preview");
        let HostState::AwaitingConfirmation { draft } = p else {
            panic!("no reviewed move")
        };
        assert_eq!(draft.selected_body_id.as_deref(), Some("C0"));
        no_write(&base, &h.host_mut().read().unwrap());
        let event = h.host_mut().confirmation_event(&draft).unwrap();
        if run == Run::Cancel {
            assert_eq!(h.cancel().unwrap(), HostState::Cancelled);
            no_write(&base, &h.host_mut().read().unwrap());
            return;
        }
        if matches!(run, Run::UserMove | Run::UserSelect) {
            if run == Run::UserMove {
                h.host_mut().human_move("C0", [0., 0., 100.]).unwrap();
            } else {
                h.host_mut().human_select("D1").unwrap();
            }
            let user = h.host_mut().read().unwrap();
            if run == Run::UserMove {
                translated(&original, &read(&user), [0., 0., 100.]);
                assert_eq!(user.revision, base.revision + 1);
                assert_eq!(user.undo_depth, base.undo_depth + 1);
            } else {
                no_write(&base, &user);
            }
            assert_eq!(h.confirm(&event).unwrap_err().code, ErrorCode::Stale);
            no_write(&user, &h.host_mut().read().unwrap());
            return;
        }
        if matches!(run, Run::Lost | Run::Unknown) {
            h.host_mut().set_faults(true, run == Run::Unknown).unwrap();
        }
        let r = h.confirm(&event);
        let committed = if run == Run::Unknown {
            assert_eq!(r.unwrap_err().code, ErrorCode::Unknown);
            assert!(matches!(h.state(), HostState::Unknown { .. }));
            let loss = h.host_mut().read().unwrap();
            translated(&original, &read(&loss), target);
            assert_eq!(loss.revision, base.revision + 1);
            assert_eq!(loss.undo_depth, base.undo_depth + 1);
            assert_eq!(h.confirm(&event).unwrap_err().code, ErrorCode::Unknown);
            no_write(&loss, &h.host_mut().read().unwrap());
            h.host_mut().set_faults(false, false).unwrap();
            h.recover().expect("original request status only")
        } else {
            r.expect("C4 committed")
        };
        let HostState::Committed {
            receipt,
            verified: true,
            ..
        } = &committed
        else {
            panic!("C4 actual verification failed: {committed:?}")
        };
        assert_eq!(receipt.updated, vec!["C0"]);
        assert!(receipt.created.is_empty() && receipt.removed.is_empty());
        let after = h.host_mut().read().unwrap();
        let after_scene = read(&after);
        translated(&original, &after_scene, target);
        assert_eq!(after.revision, base.revision + 1);
        assert_eq!(after.undo_depth, base.undo_depth + 1);
        assert_eq!(after.redo_depth, 0);
        if matches!(run, Run::Lost | Run::Unknown) {
            assert_eq!(h.confirm(&event).unwrap(), committed);
            no_write(&after, &h.host_mut().read().unwrap());
        }
        h.host_mut().undo().unwrap();
        let undone = h.host_mut().read().unwrap();
        assert_eq!(undone.revision, after.revision + 1);
        assert_eq!(undone.undo_depth, base.undo_depth);
        assert_eq!(undone.redo_depth, 1);
        assert_eq!(read(&undone), original);
        h.host_mut().redo().unwrap();
        let redone = h.host_mut().read().unwrap();
        assert_eq!(redone.revision, undone.revision + 1);
        assert_eq!(redone.undo_depth, after.undo_depth);
        assert_eq!(redone.redo_depth, 0);
        assert_eq!(read(&redone), after_scene);
        if cold {
            assert!(run == Run::Commit);
            let source_pid = h.host().fixture_process_id();
            let old_document = draft.binding.document.clone();
            drop(h);
            cold_readback("C4", large, source_pid, &old_document, &base, &after);
        }
    }
    #[test]
    #[ignore = "requires pinned actual product WASM and fresh separate Node process"]
    fn m4_rust_source_c4_cold_one() {
        actual_move_with_cold(false, Run::Commit, true)
    }
    #[test]
    #[ignore = "requires pinned actual product WASM and fresh separate Node process"]
    fn m4_rust_source_c4_cold_1000() {
        actual_move_with_cold(true, Run::Commit, true)
    }
    #[test]
    #[ignore = "requires pinned actual product-WASM Node fixture"]
    fn c4_actual_one() {
        actual_move(false, Run::Commit)
    }
    #[test]
    #[ignore = "requires pinned actual product-WASM Node fixture"]
    fn c4_actual_1000() {
        actual_move(true, Run::Commit)
    }
    #[test]
    #[ignore = "requires pinned actual product-WASM Node fixture"]
    fn c4_derived_cancel_stale_revision() {
        actual_move(false, Run::Cancel);
        actual_move(false, Run::UserMove)
    }
    #[test]
    #[ignore = "requires pinned actual product-WASM Node fixture"]
    fn c4_derived_stale_selection() {
        actual_move(true, Run::UserSelect)
    }
    #[test]
    #[ignore = "requires pinned actual product-WASM Node fixture"]
    fn c4_derived_lost_reply() {
        actual_move(false, Run::Lost);
        actual_move(false, Run::Unknown)
    }
}

/// The source checkpoint comes from the actual Rust-controlled transaction.
/// Source child is dropped before the independent fresh Node/WASM instance.
fn cold_readback(
    id: &str,
    large: bool,
    source_pid: u32,
    old_document: &str,
    base: &KernelObservation,
    after: &KernelObservation,
) {
    use std::{io::Write, process::Stdio};
    let size = if large { 1000 } else { 1 };
    let data = serde_json::to_vec(&serde_json::json!({
      "schema":"tomoai.cold-fixture/1","case":id,"sceneSize":size,"sourcePid":source_pid,
      "oldDocument":old_document,"before":base.archive,"after":after.archive
    }))
    .unwrap();
    assert!(data.len() <= 64 * 1024 * 1024);
    let mut p = Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["benchmarks/runner/kernel-reopen.ts", "reopen"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = p.id();
    assert_ne!(pid, source_pid);
    p.stdin.take().unwrap().write_all(&data).unwrap();
    let out = p.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let r: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(r["sourcePid"], source_pid);
    assert_eq!(r["reopenPid"], pid);
    assert_eq!(r["coldCheckpointByteExact"], true);
    assert_eq!(r["oldDocumentCode"], "documentNotOpen");
    // The Rust bridge encapsulates the lease; no old lease probe claim here.
    assert_eq!(r["staleLeaseCode"], Value::Null);
    assert_eq!(r["durableRequestLedger"], Value::Null);
    let n = size + if id == "C1" { 7 } else { 0 };
    assert_eq!(r["bodyCounts"], serde_json::json!([size, n, size, n]));
    assert_eq!(
        r["historyCursor"],
        serde_json::json!([size, size + 1, size, size + 1])
    );
    assert_eq!(
        r["revisions"],
        serde_json::json!([size, size + 1, size + 2, size + 3])
    );
}
#[test]
#[ignore = "requires pinned actual product WASM and fresh separate Node process"]
fn m4_rust_source_c1_cold_one() {
    actual_with_cold("C1", false, false, true)
}
#[test]
#[ignore = "requires pinned actual product WASM and fresh separate Node process"]
fn m4_rust_source_c1_cold_1000() {
    actual_with_cold("C1", true, false, true)
}

mod optimization_gate {
    use super::*;
    use tomoai_core::{
        optimization::{optimize_column_grid, OptimizationDisposition},
        optimization_evidence::{
            BaselineEvidence, ColumnGridBaseline, ComparisonScope, GridConstraints,
            OptimizationObjective, OptimizationRequest, WorldAxis, OPTIMIZATION_SCHEMA,
        },
    };
    fn request() -> OptimizationRequest {
        OptimizationRequest {
            schema: OPTIMIZATION_SCHEMA.into(),
            objective: OptimizationObjective::CompressSpan,
            baseline: ColumnGridBaseline {
                source: "single_selected_column".into(),
                evidence: BaselineEvidence::CallerDeclared,
                count_including_source: 8,
                axis: WorldAxis::PositiveX,
                spacing_mm: 8000,
                column_width_mm: 500,
            },
            constraints: GridConstraints {
                min_clear_gap_mm: 5500,
                max_span_mm: None,
                preserve_source: true,
                preserve_count: true,
                preserve_column_width: true,
                protect_unselected: true,
            },
        }
    }
    fn actual_grid(i: &ArrayIntent, oracle_id: &str) -> (u32, Scene, Scene) {
        let mut a = bridge(true);
        let pid = a.fixture_process_id();
        let base = a.read().unwrap();
        let source = initial(&base, true);
        let expected = case(oracle_id);
        let vb = base.clone();
        let vs = source.clone();
        let ve = expected.clone();
        let mut h = HostLifecycle::new(
            a,
            move |i: &Inspection, _: &ArrayIntent, _: &Snapshot, t: &InspectionTarget| {
                verify_inspection(&ve, &vb, &vs, i, t)
            },
        );
        let HostState::AwaitingConfirmation { draft } = h.preview(i).unwrap() else {
            panic!("actual independent preview")
        };
        no_write(&base, &h.host_mut().read().unwrap());
        let event = h.host_mut().confirmation_event(&draft).unwrap();
        let committed = h.confirm(&event).unwrap();
        let HostState::Committed {
            receipt,
            verified: true,
            ..
        } = committed
        else {
            panic!("actual independent commit")
        };
        assert_eq!(receipt.created.len(), 7);
        assert!(receipt.updated.is_empty() && receipt.removed.is_empty());
        let o = h.host_mut().read().unwrap();
        let after = read(&o);
        assert!(verify(&expected, &source, &after));
        assert_eq!(
            (o.revision, o.undo_depth, o.redo_depth),
            (base.revision + 1, base.undo_depth + 1, 0)
        );
        assert_eq!(after.len(), 1007);
        h.host_mut().undo().unwrap();
        let u = h.host_mut().read().unwrap();
        assert_eq!(read(&u), source);
        assert_eq!(
            (u.revision, u.undo_depth, u.redo_depth),
            (o.revision + 1, base.undo_depth, 1)
        );
        h.host_mut().redo().unwrap();
        let r = h.host_mut().read().unwrap();
        assert_eq!(read(&r), after);
        assert_eq!(
            (r.revision, r.undo_depth, r.redo_depth),
            (u.revision + 1, o.undo_depth, 0)
        );
        (pid, source, after)
    }
    fn actual_row_metrics(source: &Scene, after: &Scene) -> (f64, f64, f64) {
        let mut row: Vec<_> = after
            .iter()
            .filter(|(id, _)| id.as_str() == "C0" || !source.contains_key(*id))
            .map(|(_, b)| b)
            .collect();
        assert_eq!(row.len(), 8);
        row.sort_by(|a, b| a.min[0].total_cmp(&b.min[0]));
        assert!(row.iter().all(|b| near(b.size, [500., 500., 3600.])
            && (b.min[1].abs() <= 0.01)
            && (b.min[2].abs() <= 0.01)));
        assert_eq!(row[0].raw, source["C0"].raw);
        let first = row.first().unwrap();
        let last = row.last().unwrap();
        let span = last.min[0] + last.size[0] - first.min[0];
        let center_span = (last.min[0] + last.size[0] / 2.) - (first.min[0] + first.size[0] / 2.);
        let gap = row
            .windows(2)
            .map(|p| p[1].min[0] - (p[0].min[0] + p[0].size[0]))
            .fold(f64::INFINITY, f64::min);
        assert!(gap > 0.);
        (span, gap, center_span)
    }
    #[test]
    #[ignore = "requires pinned product-WASM Node fixture"]
    fn actual_optimization_two_isolated_1000_scenes() {
        let out = optimize_column_grid(&request()).unwrap();
        assert_eq!(out.disposition, OptimizationDisposition::Compressed);
        assert_eq!(
            out.comparison.scope,
            ComparisonScope::ConditionalConceptualOnly
        );
        assert!(
            out.isolated_new_source_only
                && !out.execution_authorized
                && !out.existing_array_edit_supported
        );
        let (p1, s1, b) = actual_grid(&out.baseline_intent, "C1");
        let (p2, s2, c) = actual_grid(out.candidate_intent.as_ref().unwrap(), "C2");
        assert_ne!(p1, p2, "independent fixture Node processes");
        assert_eq!(
            s1, s2,
            "identical original geometry and IDs before isolated comparisons"
        );
        let x = actual_row_metrics(&s1, &b);
        let y = actual_row_metrics(&s2, &c);
        for (a, b) in [
            (x.0, 56500.),
            (x.1, 7500.),
            (x.2, 56000.),
            (y.0, 42500.),
            (y.1, 5500.),
            (y.2, 42000.),
            (x.0 - y.0, 14000.),
        ] {
            assert!(
                (a - b).abs() <= 0.01,
                "actual B-Rep row metric {a} expected {b}"
            );
        }
        println!("actual separate fixture PIDs {p1}/{p2}; baseline span/gap/centerSpan {x:?}mm; candidate {y:?}mm; only conceptual single-axis row");
    }
}
