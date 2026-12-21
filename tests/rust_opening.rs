//! Independent original W1/W2 pilot intake and declared range arithmetic.
//! No host, real opening ownership, B-Rep operation or geometry execution.
use regex::Regex;
use serde_json::{json, Value};
use tomoai_core::{
    opening_contract::{
        parse_move_opening, require_opening_binding, validate_opening_context, MoveOpeningIntent,
        OpeningBindingState,
    },
    opening_evidence::{
        check_opening_move, OpeningBoxMm, OpeningCheck, OpeningEvidence, OpeningEvidenceGrade,
        OpeningOwnerEvidence, OpeningScope, WallBoxMm, WallFrame,
    },
    opening_planner::{plan_move_opening, OpeningPlan},
    types::{Capability, ErrorCode, Snapshot},
};
fn pilot() -> Value {
    serde_json::from_str(include_str!("../benchmarks/pilot/TOMO-AI-pilot.json")).unwrap()
}
fn case(id: &str) -> Value {
    pilot()["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == id)
        .unwrap()
        .clone()
}
fn v3(v: &Value) -> [i64; 3] {
    assert_eq!(v.as_array().unwrap().len(), 3);
    std::array::from_fn(|i| v[i].as_i64().unwrap())
}
fn pair(v: &Value) -> [i64; 2] {
    assert_eq!(v.as_array().unwrap().len(), 2);
    [v[0].as_i64().unwrap(), v[1].as_i64().unwrap()]
}
fn fixture() -> OpeningEvidence {
    let p = pilot();
    let w = &p["setup"]["wall"];
    let min = v3(&w["box"]["min"]);
    let size = v3(&w["box"]["size"]);
    let max = std::array::from_fn(|i| min[i] + size[i]);
    let text = w["opening"].as_str().unwrap();
    assert!(text.contains("贯穿 Y 方向"));
    let re = Regex::new(r"X 从 ([0-9]+) 到 ([0-9]+)，Z 从 ([0-9]+) 到 ([0-9]+)").unwrap();
    let c = re.captures(text).expect("source pilot opening dimensions");
    let n = |i: usize| c[i].parse::<i64>().unwrap();
    OpeningEvidence {
        grade: OpeningEvidenceGrade::SyntheticFixture,
        owner: Some(OpeningOwnerEvidence {
            session: "synthetic-only".into(),
            document: "original-pilot".into(),
            revision: 0,
            selection_version: 0,
            plane_version: 0,
            wall_body_id: w["selected"].as_str().unwrap().into(),
            opening_id: "synthetic-through-opening".into(),
            entry_face_id: "synthetic-entry".into(),
            exit_face_id: "synthetic-exit".into(),
            entry_rim_loop_id: "synthetic-entry-loop".into(),
            exit_rim_loop_id: "synthetic-exit-loop".into(),
            jamb_face_ids: std::array::from_fn(|i| format!("synthetic-reveal-{i}")),
            declared_body_archive_sha256: "0".repeat(64),
        }),
        frame: WallFrame::WorldXzThicknessY,
        wall: Some(WallBoxMm { min, max }),
        opening: Some(OpeningBoxMm {
            x: [n(1), n(2)],
            y: [min[1], max[1]],
            z: [n(3), n(4)],
        }),
        declared_rectangular_wall: true,
        declared_through_opening: true,
        opening_count: Some(1),
    }
}
fn proposal(id: &str) -> MoveOpeningIntent {
    let c = case(id);
    let OpeningPlan::Proposal {
        intent,
        model_calls: 0,
    } = plan_move_opening(c["prompt"].as_str().unwrap())
    else {
        panic!("{id}: typed read-only proposal required")
    };
    assert_eq!(
        (
            &*intent.schema,
            &*intent.operation,
            &*intent.source,
            &*intent.frame
        ),
        (
            "tomoai.intent/1",
            "move_opening",
            "single_opening_of_selected_wall",
            "world"
        )
    );
    assert_eq!(
        parse_move_opening(&serde_json::to_string(&intent).unwrap()).unwrap(),
        intent
    );
    intent
}
fn checked(i: &MoveOpeningIntent, e: &OpeningEvidence) -> OpeningCheck {
    let frozen = e.clone();
    let r = check_opening_move(i, e).unwrap();
    assert_eq!(e, &frozen, "read-only evidence mutated");
    assert!(!r.executable);
    assert!(!r.actual_geometry_verified);
    assert_eq!(r.grade, e.grade);
    r
}
#[test]
fn original_w1_is_conditional_range_only() {
    let c = case("W1");
    let e = fixture();
    let src = e.opening.unwrap();
    let w = e.wall.unwrap();
    let target_x = pair(&c["opening_x_mm"]);
    let target_z = pair(&c["opening_z_mm"]);
    let p = proposal("W1");
    assert_eq!(p.delta_mm, [(target_x[0] - src.x[0]) as f64, 0., 0.]);
    assert_eq!(target_x[1] - src.x[1], target_x[0] - src.x[0]);
    let r = checked(&p, &e);
    let OpeningScope::WithinDeclaredBounds { oracle: o } = r.scope else {
        panic!("conditional range check failed")
    };
    assert_eq!(o.unchanged_wall, w);
    assert_eq!(o.source_opening, src);
    assert_eq!(
        o.target_opening,
        OpeningBoxMm {
            x: target_x,
            y: src.y,
            z: target_z
        }
    );
    assert_eq!(o.width_mm, (src.x[1] - src.x[0]) as u64);
    assert_eq!(o.height_mm, (src.z[1] - src.z[0]) as u64);
    assert_eq!(o.thickness_mm, (w.max[1] - w.min[1]) as u64);
    assert_eq!(o.sill_above_wall_base_mm, (src.z[0] - w.min[2]) as u64);
    let gross = (0..3)
        .map(|i| (w.max[i] - w.min[i]) as u128)
        .product::<u128>();
    let hole = (src.x[1] - src.x[0]) as u128
        * (src.y[1] - src.y[0]) as u128
        * (src.z[1] - src.z[0]) as u128;
    assert_eq!(o.gross_wall_volume_mm3, gross);
    assert_eq!(o.opening_volume_mm3, hole);
    assert_eq!(o.expected_net_volume_mm3, gross - hole);
    assert_eq!(o.expected_net_volume_mm3, 5_310_000_000);
    assert_eq!(
        o.expected_net_volume_mm3 as f64 / 1e9,
        c["net_volume_m3"].as_f64().unwrap()
    );
    assert_eq!(
        o.expected_xz_net_section_area_mm2,
        (gross - hole) / (w.max[1] - w.min[1]) as u128
    );
    assert_eq!(o.expected_xz_net_section_area_mm2, 26_550_000);
    // Analytical probes only. The declared geometry is not actual CAD occupancy.
    let inside = |p: [i64; 3], hole: OpeningBoxMm| {
        (0..3).all(|i| p[i] > w.min[i] && p[i] < w.max[i])
            && !(p[0] > hole.x[0]
                && p[0] < hole.x[1]
                && p[1] > hole.y[0]
                && p[1] < hole.y[1]
                && p[2] > hole.z[0]
                && p[2] < hole.z[1])
    };
    let fill = v3(&c["probe_in_solid_mm"]);
    let cut = v3(&c["probe_in_void_mm"]);
    assert!(!inside(fill, src) && inside(fill, o.target_opening));
    assert!(inside(cut, src) && !inside(cut, o.target_opening));
}
#[test]
fn original_w2_reports_exact_700mm_overrun_not_execution() {
    let c = case("W2");
    let e = fixture();
    let w = e.wall.unwrap();
    let src = e.opening.unwrap();
    let re = Regex::new(r"目标右边界 ([0-9]+) mm 超出墙端 ([0-9]+) mm").unwrap();
    let caps = re.captures(c["event"].as_str().unwrap()).unwrap();
    let endpoint = caps[1].parse::<i64>().unwrap();
    let over = caps[2].parse::<u64>().unwrap();
    let delta = endpoint - src.x[1];
    let i = proposal("W2");
    assert_eq!(i.delta_mm, [delta as f64, 0., 0.]);
    let r = checked(&i, &e);
    let OpeningScope::Conflict {
        target_x_mm: Some(target),
        left_overrun_mm,
        right_overrun_mm,
        touches_wall_end,
        ..
    } = r.scope
    else {
        panic!("W2 must conflict")
    };
    assert_eq!(target, [src.x[0] + delta, endpoint]);
    assert_eq!(left_overrun_mm, 0);
    assert_eq!(right_overrun_mm, over);
    assert_eq!(right_overrun_mm, (endpoint - w.max[0]) as u64);
    assert_eq!(right_overrun_mm, 700);
    assert!(!touches_wall_end);
}
#[test]
fn contact_ambiguity_and_bad_source_do_not_admit_within() {
    let e = fixture();
    let w = e.wall.unwrap();
    let o = e.opening.unwrap();
    for d in [(w.max[0] - o.x[1]) as f64, (w.min[0] - o.x[0]) as f64] {
        let r = checked(&MoveOpeningIntent::new([d, 0., 0.]), &e);
        assert!(matches!(
            r.scope,
            OpeningScope::Conflict {
                touches_wall_end: true,
                left_overrun_mm: 0,
                right_overrun_mm: 0,
                ..
            }
        ));
    }
    let i = proposal("W1");
    let mut bad = e.clone();
    bad.owner = None;
    assert!(matches!(
        checked(&i, &bad).scope,
        OpeningScope::NeedsEvidence { .. }
    ));
    bad = e.clone();
    bad.owner.as_mut().unwrap().jamb_face_ids[0] = "synthetic-entry".into();
    assert!(matches!(
        checked(&i, &bad).scope,
        OpeningScope::NeedsEvidence { .. }
    ));
    bad = e.clone();
    bad.opening_count = Some(2);
    assert!(matches!(
        checked(&i, &bad).scope,
        OpeningScope::Unsupported { .. }
    ));
    bad = e.clone();
    bad.frame = WallFrame::OtherOrUnknown;
    assert!(matches!(
        checked(&i, &bad).scope,
        OpeningScope::Unsupported { .. }
    ));
    bad = e.clone();
    bad.opening.as_mut().unwrap().y[1] -= 1;
    assert!(matches!(
        checked(&i, &bad).scope,
        OpeningScope::Conflict { .. }
    ));
    bad = e.clone();
    bad.opening.as_mut().unwrap().z[0] = w.min[2];
    assert!(matches!(
        checked(&i, &bad).scope,
        OpeningScope::Conflict { .. }
    ));
    bad = e;
    bad.grade = OpeningEvidenceGrade::Unverified;
    assert!(matches!(
        checked(&i, &bad).scope,
        OpeningScope::NeedsEvidence { .. }
    ));
}
#[test]
fn declared_owner_and_claimed_capability_never_create_binding() {
    let mut e = fixture();
    e.grade = OpeningEvidenceGrade::CallerSuppliedOwnerEvidence;
    assert!(matches!(
        checked(&proposal("W1"), &e).scope,
        OpeningScope::WithinDeclaredBounds { .. }
    ));
    let mut cap = Capability {
        protocol_major: 1,
        host_version: "declared-test-only".into(),
        operations: vec![
            "move".into(),
            "array_linear".into(),
            "cut_planar_wall_opening".into(),
        ],
        max_new: 256,
        preview: true,
        undo: true,
        write_authorized: true,
    };
    let s = Snapshot {
        session: "s".into(),
        document: "d".into(),
        revision: 0,
        selection_version: 0,
        plane_version: 0,
        selection_count: 1,
        selection_editable: true,
        selection_exact: true,
    };
    assert_eq!(
        validate_opening_context(&cap, &s).unwrap_err().code,
        ErrorCode::Unsupported
    );
    cap.operations.push("move_opening".into());
    validate_opening_context(&cap, &s).unwrap();
    for state in [
        OpeningBindingState::Unbound,
        OpeningBindingState::Missing,
        OpeningBindingState::Ambiguous,
        OpeningBindingState::Unverified,
    ] {
        assert!(require_opening_binding(state).is_err());
    }
    let mut wire = serde_json::to_value(proposal("W1")).unwrap();
    wire["openingId"] = json!("forged-id");
    assert!(parse_move_opening(&wire.to_string()).is_err());
    assert!(check_opening_move(&MoveOpeningIntent::new([600., 0., 1.]), &e).is_err());
}
