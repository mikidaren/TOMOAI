//! Independent original pilot acceptance. No external model, CAD or WASM run.
use serde_json::Value;
use tomoai_core::{
    planner::plan,
    semantics::check_intent_against_context,
    types::{ArrayIntent, Capability, ErrorCode, LocalPlan, Snapshot, PILOT_MAX_NEW},
};
fn pilot_case(id: &str) -> Value {
    let p: Value = serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json"))
        .expect("checked-in independent oracle");
    p["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == id)
        .expect("pilot case")
        .clone()
}
fn prompt(c: &Value) -> &str {
    c["prompt"].as_str().unwrap()
}
fn capability() -> Capability {
    Capability {
        protocol_major: 1,
        host_version: "fixture/1".into(),
        operations: vec!["array_linear".into()],
        max_new: PILOT_MAX_NEW,
        preview: true,
        undo: true,
        write_authorized: true,
    }
}
fn snapshot() -> Snapshot {
    Snapshot {
        session: "test".into(),
        document: "doc".into(),
        revision: 1000,
        selection_version: 0,
        plane_version: 0,
        selection_count: 1,
        selection_editable: true,
        selection_exact: true,
    }
}
fn proposal(c: &Value) -> ArrayIntent {
    match plan(prompt(c)) {
        LocalPlan::Proposal {
            intent,
            model_calls,
        } => {
            assert_eq!(model_calls, 0);
            intent
        }
        other => panic!("expected local proposal, got {other:?}"),
    }
}
fn assert_positions(c: &Value, i: &ArrayIntent) {
    let expected = c["copy_min_mm"].as_array().unwrap();
    assert_eq!(
        i.total_including_source - 1,
        c["new_count"].as_u64().unwrap()
    );
    assert_eq!(expected.len() as u64, i.total_including_source - 1);
    assert_eq!(
        (
            i.schema.as_str(),
            i.operation.as_str(),
            i.source.as_str(),
            i.frame.as_str()
        ),
        (
            "tomoai.intent/1",
            "array_linear",
            "single_selected_body",
            "world"
        )
    );
    for (station, target) in expected.iter().enumerate() {
        for axis in 0..3 {
            assert_eq!(
                i.step_mm[axis] * (station + 1) as f64,
                target[axis].as_f64().unwrap(),
                "copy {station} axis {axis}"
            );
        }
    }
    let summary = check_intent_against_context(i, &capability(), &snapshot())
        .expect("admit exact pilot intent");
    assert_eq!(summary.new_count, expected.len() as u64);
    for axis in 0..3 {
        assert_eq!(
            summary.step_m[axis],
            expected[0][axis].as_f64().unwrap() / 1000.0
        );
        assert_eq!(
            summary.last_offset_m[axis],
            expected.last().unwrap()[axis].as_f64().unwrap() / 1000.0
        );
    }
}
#[test]
fn c1_nominal_spacing() {
    let c = pilot_case("C1");
    assert_positions(&c, &proposal(&c));
}
#[test]
fn c2_changed_spacing() {
    let c = pilot_case("C2");
    assert_positions(&c, &proposal(&c));
}
#[test]
fn c3_negative_unicode_axis() {
    let c = pilot_case("C3");
    assert_positions(&c, &proposal(&c));
}
#[test]
fn n1_clarify_without_guess() {
    let c = pilot_case("N1");
    match plan(prompt(&c)) {
        LocalPlan::Clarify {
            mut fields,
            model_calls,
            ..
        } => {
            assert_eq!(model_calls, 0);
            fields.sort();
            assert_eq!(fields, vec!["count", "count_basis", "direction", "step"]);
        }
        other => panic!("n1 should ask, got {other:?}"),
    }
}
#[test]
fn n2_limit_no_truncation() {
    let c = pilot_case("N2");
    match plan(prompt(&c)) {
        LocalPlan::Refuse {
            code, model_calls, ..
        } => {
            assert_eq!(model_calls, 0);
            assert_eq!(code, ErrorCode::LimitExceeded);
        }
        other => panic!("n2 must refuse exact intended count, got {other:?}"),
    }
    let ok = ArrayIntent::new([8000., 0., 0.], 257);
    assert_eq!(
        check_intent_against_context(&ok, &capability(), &snapshot())
            .unwrap()
            .new_count,
        256
    );
    assert_eq!(
        check_intent_against_context(
            &ArrayIntent::new([8000., 0., 0.], 258),
            &capability(),
            &snapshot()
        )
        .unwrap_err()
        .code,
        ErrorCode::LimitExceeded
    );
}
#[test]
fn unsupported_move_and_opening_are_not_array() {
    for id in ["C4", "W1", "W2"] {
        let c = pilot_case(id);
        let out = plan(prompt(&c));
        assert!(
            matches!(
                out,
                LocalPlan::Refuse {
                    code: ErrorCode::Unsupported,
                    model_calls: 0,
                    ..
                }
            ),
            "{id} must not claim production geometry capability: {out:?}"
        );
    }
}
#[test]
fn protected_context_cannot_admit_plan() {
    let c = pilot_case("C1");
    let i = proposal(&c);
    let cap = capability();
    let s = snapshot();
    let mut q = s.clone();
    q.selection_count = 0;
    assert_eq!(
        check_intent_against_context(&i, &cap, &q).unwrap_err().code,
        ErrorCode::SelectionRequired
    );
    q = s.clone();
    q.selection_editable = false;
    assert_eq!(
        check_intent_against_context(&i, &cap, &q).unwrap_err().code,
        ErrorCode::SelectionLocked
    );
    q = s.clone();
    q.selection_exact = false;
    assert!(check_intent_against_context(&i, &cap, &q).is_err());
    let mut cp = cap.clone();
    cp.write_authorized = false;
    assert_eq!(
        check_intent_against_context(&i, &cp, &s).unwrap_err().code,
        ErrorCode::WriteNotAuthorized
    );
    cp = cap.clone();
    cp.protocol_major = 2;
    assert_eq!(
        check_intent_against_context(&i, &cp, &s).unwrap_err().code,
        ErrorCode::IncompatibleHost
    );
    cp = cap.clone();
    cp.max_new = 3;
    assert_eq!(
        check_intent_against_context(&i, &cp, &s).unwrap_err().code,
        ErrorCode::LimitExceeded
    );
}

// A separate, synthetic host with independent geometry/history readback. It
// tests the actual Rust lifecycle; real TOMO3D WASM evidence is separate.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tomoai_core::{
    host::{
        CommitReceipt, CommitStatus, Confirmation, Draft, HostConfirmationEvent, HostLifecycle,
        HostPort, HostState, Inspection, InspectionTarget, RequestRef,
    },
    types::{Fault, Result},
};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct BoxRow {
    min: [f64; 3],
    size: [f64; 3],
    tag: String,
}
type Scene = BTreeMap<String, BoxRow>;
fn original(large: bool) -> Scene {
    let mut o = Scene::new();
    o.insert(
        "C0".into(),
        BoxRow {
            min: [0., 0., 0.],
            size: [500., 500., 3600.],
            tag: "selected".into(),
        },
    );
    if large {
        for j in 0..999 {
            let id = format!("D{}", j + 1);
            o.insert(
                id.clone(),
                BoxRow {
                    min: [8000. * (j % 37) as f64, 8000. * (1 + j / 37) as f64, 0.],
                    size: [500., 500., 3600.],
                    tag: id,
                },
            );
        }
    }
    o
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum FaultMode {
    None,
    WrongCount,
    WrongDirection,
    DuplicateHistory,
    LostReply,
}
struct Fixture {
    scene: Scene,
    undo: Vec<Scene>,
    redo: Vec<Scene>,
    snap: Snapshot,
    selected: String,
    draft: Option<(Draft, Scene)>,
    last: Option<CommitReceipt>,
    mode: FaultMode,
    commits: u64,
    status_calls: u64,
}
impl Fixture {
    fn new(large: bool, mode: FaultMode) -> Self {
        Self {
            scene: original(large),
            undo: vec![],
            redo: vec![],
            snap: Snapshot {
                revision: 0,
                ..snapshot()
            },
            selected: "C0".into(),
            draft: None,
            last: None,
            mode,
            commits: 0,
            status_calls: 0,
        }
    }
    fn undo(&mut self) {
        let prev = self.undo.pop().unwrap();
        self.redo.push(std::mem::replace(&mut self.scene, prev));
        self.snap.revision += 1;
    }
    fn redo(&mut self) {
        let next = self.redo.pop().unwrap();
        self.undo.push(std::mem::replace(&mut self.scene, next));
        self.snap.revision += 1;
    }
    fn human_move(&mut self) {
        self.undo.push(self.scene.clone());
        self.scene.get_mut("C0").unwrap().min[2] += 100.;
        self.snap.revision += 1;
    }
    fn human_select(&mut self) {
        assert!(self.scene.contains_key("D1"));
        self.selected = "D1".into();
        self.snap.selection_version += 1;
    }
}
fn stale() -> Fault {
    Fault::new(ErrorCode::Stale, "fixture stale binding")
}
impl HostPort for Fixture {
    fn capabilities(&mut self) -> Result<Capability> {
        Ok(capability())
    }
    fn snapshot(&mut self) -> Result<Snapshot> {
        Ok(self.snap.clone())
    }
    fn preview(&mut self, i: &ArrayIntent, s: &Snapshot) -> Result<Draft> {
        if s != &self.snap {
            return Err(stale());
        }
        let d = Draft {
            id: "draft-1".into(),
            binding: s.clone(),
            intent: i.clone(),
            selected_body_id: None,
        };
        let mut after = self.scene.clone();
        let src = &self.scene[&self.selected];
        let count = i.total_including_source - 1 - u64::from(self.mode == FaultMode::WrongCount);
        let sign = if self.mode == FaultMode::WrongDirection {
            -1.
        } else {
            1.
        };
        for k in 1..=count {
            let mut b = src.clone();
            for ax in 0..3 {
                b.min[ax] += sign * k as f64 * i.step_mm[ax];
            }
            after.insert(format!("new-{k}"), b);
        }
        self.draft = Some((d.clone(), after));
        Ok(d)
    }
    fn inspect(&mut self, t: &InspectionTarget) -> Result<Inspection> {
        let (id, scene) = match t {
            InspectionTarget::Draft(d) => {
                let Some((actual, s)) = &self.draft else {
                    return Err(stale());
                };
                if actual != d || self.snap != d.binding {
                    return Err(stale());
                }
                (Some(d.id.clone()), s)
            }
            InspectionTarget::Committed(_) => (None, &self.scene),
        };
        Ok(Inspection {
            session: self.snap.session.clone(),
            document: self.snap.document.clone(),
            revision: self.snap.revision,
            draft_id: id,
            facts: serde_json::json!({"scene":scene,"undo":self.undo.len(),"redo":self.redo.len()}),
        })
    }
    fn cancel(&mut self, d: &Draft) -> Result<()> {
        if self.draft.as_ref().map(|v| &v.0) == Some(d) {
            self.draft = None;
        }
        Ok(())
    }
    fn authorize(&mut self, d: &Draft, e: &HostConfirmationEvent) -> Result<Confirmation> {
        if e.token != "fixture-human"
            || self.snap != d.binding
            || self.draft.as_ref().map(|v| &v.0) != Some(d)
        {
            return Err(stale());
        }
        Ok(Confirmation {
            request_id: "request-1".into(),
            draft_id: d.id.clone(),
        })
    }
    fn commit(&mut self, d: &Draft, c: &Confirmation) -> Result<CommitStatus> {
        self.commits += 1;
        if let Some(r) = &self.last {
            return Ok(CommitStatus::Committed { receipt: r.clone() });
        }
        if self.snap != d.binding
            || c.draft_id != d.id
            || c.request_id != "request-1"
            || self.draft.as_ref().map(|v| &v.0) != Some(d)
        {
            return Err(stale());
        }
        let (_, after) = self.draft.take().unwrap();
        let created = after
            .keys()
            .filter(|id| !self.scene.contains_key(*id))
            .cloned()
            .collect();
        self.undo.push(self.scene.clone());
        if self.mode == FaultMode::DuplicateHistory {
            self.undo.push(self.scene.clone());
        }
        let base = self.snap.revision;
        self.scene = after;
        self.redo.clear();
        self.snap.revision += 1;
        let receipt = CommitReceipt {
            request_id: c.request_id.clone(),
            session: self.snap.session.clone(),
            document: self.snap.document.clone(),
            base_revision: base,
            revision: self.snap.revision,
            history_id: "history-1".into(),
            created,
            updated: vec![],
            removed: vec![],
        };
        self.last = Some(receipt.clone());
        if self.mode == FaultMode::LostReply {
            return Err(Fault::new(
                ErrorCode::Unknown,
                "simulated lost reply after commit",
            ));
        }
        Ok(CommitStatus::Committed { receipt })
    }
    fn status(&mut self, r: &RequestRef) -> Result<CommitStatus> {
        self.status_calls += 1;
        Ok(match &self.last {
            Some(x)
                if x.request_id == r.request_id
                    && x.session == r.session
                    && x.document == r.document =>
            {
                CommitStatus::Committed { receipt: x.clone() }
            }
            _ => CommitStatus::Unknown,
        })
    }
}
fn verify_scene(c: &Value, before: &Scene, after: &Scene) -> bool {
    let Some(expected) = c["copy_min_mm"].as_array() else {
        return false;
    };
    if after.len() != before.len() + expected.len()
        || before.iter().any(|(k, v)| after.get(k) != Some(v))
    {
        return false;
    }
    let mut remaining: Vec<_> = expected
        .iter()
        .map(|p| {
            [
                p[0].as_f64().unwrap(),
                p[1].as_f64().unwrap(),
                p[2].as_f64().unwrap(),
            ]
        })
        .collect();
    let size = [
        c["new_size_mm"][0].as_f64().unwrap(),
        c["new_size_mm"][1].as_f64().unwrap(),
        c["new_size_mm"][2].as_f64().unwrap(),
    ];
    for (id, b) in after.iter().filter(|(id, _)| !before.contains_key(*id)) {
        if b.size != size || b.tag != before["C0"].tag {
            return false;
        }
        let Some(idx) = remaining.iter().position(|x| *x == b.min) else {
            return false;
        };
        remaining.remove(idx);
        if after.iter().any(|(other, v)| {
            other != id
                && (0..3)
                    .all(|a| b.min[a] < v.min[a] + v.size[a] && v.min[a] < b.min[a] + b.size[a])
        }) {
            return false;
        }
    }
    remaining.is_empty()
}
fn sim(id: &str, large: bool, mode: FaultMode) {
    let c = pilot_case(id);
    let expect = if id.starts_with('N') || id == "C5" {
        pilot_case("C1")
    } else {
        c.clone()
    };
    let initial = original(large);
    let before = initial.clone();
    let oracle = expect.clone();
    let mut h = HostLifecycle::new(
        Fixture::new(large, mode),
        move |inspection: &Inspection,
              _intent: &ArrayIntent,
              _s: &Snapshot,
              t: &InspectionTarget| {
            let actual: Scene = serde_json::from_value(inspection.facts["scene"].clone())
                .map_err(|e| Fault::new(ErrorCode::InvalidIntent, e.to_string()))?;
            let depth = if matches!(t, InspectionTarget::Committed(_)) {
                1
            } else {
                0
            };
            if !verify_scene(&oracle, &before, &actual)
                || inspection.facts["undo"] != depth
                || inspection.facts["redo"] != 0
            {
                return Err(Fault::new(
                    ErrorCode::InvalidIntent,
                    "independent readback mismatch",
                ));
            }
            Ok(())
        },
    );
    let i = proposal(&c);
    let p = h.preview(&i);
    let event = HostConfirmationEvent {
        token: "fixture-human".into(),
    };
    if matches!(mode, FaultMode::WrongCount | FaultMode::WrongDirection) {
        assert_eq!(p.unwrap_err().code, ErrorCode::InvalidIntent);
        assert_eq!(h.host().scene, initial);
        assert!(h.host().undo.is_empty());
        assert_eq!(h.host().commits, 0);
        return;
    }
    assert!(matches!(p.unwrap(), HostState::AwaitingConfirmation { .. }));
    assert_eq!(h.host().scene, initial);
    assert!(h.host().undo.is_empty());
    if id == "N3" {
        assert_eq!(h.cancel().unwrap(), HostState::Cancelled);
        assert_eq!(h.host().scene, initial);
        assert!(h.host().undo.is_empty());
        assert_eq!(h.host().commits, 0);
        return;
    }
    if id == "N4" || id == "N5" {
        let mut expected = initial;
        if id == "N4" {
            h.host_mut().human_move();
            expected.get_mut("C0").unwrap().min[2] += 100.;
        } else {
            h.host_mut().human_select();
        }
        let depth = usize::from(id == "N4");
        assert_eq!(h.confirm(&event).unwrap_err().code, ErrorCode::Stale);
        assert_eq!(h.host().scene, expected);
        assert_eq!(h.host().undo.len(), depth);
        assert_eq!(h.host().commits, 0);
        return;
    }
    let committed = h.confirm(&event).unwrap();
    if mode == FaultMode::DuplicateHistory {
        assert!(matches!(
            committed,
            HostState::Committed {
                verified: false,
                ..
            }
        ));
        return;
    }
    assert!(matches!(
        committed,
        HostState::Committed { verified: true, .. }
    ));
    if id == "C5" {
        assert_eq!(h.confirm(&event).unwrap(), committed);
        assert_eq!(h.host().status_calls, 1);
    }
    assert_eq!(h.host().commits, 1);
    assert_eq!(h.host().undo.len(), 1);
    let after = h.host().scene.clone();
    assert!(verify_scene(&expect, &initial, &after));
    h.host_mut().undo();
    assert_eq!(h.host().scene, initial);
    assert_eq!(h.host().undo.len(), 0);
    h.host_mut().redo();
    assert_eq!(h.host().scene, after);
    assert_eq!(h.host().undo.len(), 1);
    assert!(h.host().redo.is_empty());
}
#[test]
fn simulated_original_geometry_and_controls() {
    for id in ["C1", "C2", "C3"] {
        sim(id, false, FaultMode::None);
        sim(id, true, FaultMode::None)
    }
}
#[test]
fn simulated_cancel_and_stale_user_changes() {
    for id in ["N3", "N4", "N5"] {
        sim(id, true, FaultMode::None)
    }
}
#[test]
fn simulated_lost_reply_does_not_replay() {
    sim("C5", true, FaultMode::LostReply)
}
#[test]
fn independent_rejects_wrong_geometry_preview() {
    sim("C1", true, FaultMode::WrongCount);
    sim("C1", true, FaultMode::WrongDirection)
}
#[test]
fn independent_rejects_duplicate_history_after_write() {
    sim("C1", true, FaultMode::DuplicateHistory)
}
