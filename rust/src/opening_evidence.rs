//! Conditional rectangular opening range arithmetic, never a CAD edit or
//! proof of a real host binding. All coordinates are supplied integral mm.
use crate::{
    opening_contract::{validate_move_opening, MoveOpeningIntent},
    types::{ErrorCode, Fault, Result, MAX_SAFE_INTEGER},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpeningEvidenceGrade {
    Unverified,
    SyntheticFixture,
    CallerSuppliedOwnerEvidence,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WallFrame {
    WorldXzThicknessY,
    OtherOrUnknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningOwnerEvidence {
    pub session: String,
    pub document: String,
    pub revision: u64,
    pub selection_version: u64,
    pub plane_version: u64,
    pub wall_body_id: String,
    pub opening_id: String,
    pub entry_face_id: String,
    pub exit_face_id: String,
    pub entry_rim_loop_id: String,
    pub exit_rim_loop_id: String,
    pub jamb_face_ids: [String; 4],
    /// Declared archive digest, not independently verified.
    pub declared_body_archive_sha256: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallBoxMm {
    pub min: [i64; 3],
    pub max: [i64; 3],
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningBoxMm {
    pub x: [i64; 2],
    pub y: [i64; 2],
    pub z: [i64; 2],
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningEvidence {
    pub grade: OpeningEvidenceGrade,
    pub owner: Option<OpeningOwnerEvidence>,
    pub frame: WallFrame,
    pub wall: Option<WallBoxMm>,
    pub opening: Option<OpeningBoxMm>,
    pub declared_rectangular_wall: bool,
    pub declared_through_opening: bool,
    pub opening_count: Option<u32>,
}

/// Conditional expected invariants, not measured B-Rep properties.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningOracle {
    pub unchanged_wall: WallBoxMm,
    pub source_opening: OpeningBoxMm,
    pub target_opening: OpeningBoxMm,
    pub width_mm: u64,
    pub height_mm: u64,
    pub thickness_mm: u64,
    pub sill_above_wall_base_mm: u64,
    pub gross_wall_volume_mm3: u128,
    pub opening_volume_mm3: u128,
    pub expected_net_volume_mm3: u128,
    pub expected_xz_net_section_area_mm2: u128,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpeningScope {
    WithinDeclaredBounds {
        oracle: OpeningOracle,
    },
    Conflict {
        reason: String,
        target_x_mm: Option<[i64; 2]>,
        left_overrun_mm: u64,
        right_overrun_mm: u64,
        touches_wall_end: bool,
    },
    NeedsEvidence {
        reason: String,
    },
    Unsupported {
        reason: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningCheck {
    pub grade: OpeningEvidenceGrade,
    pub scope: OpeningScope,
    /// Always false: not an authenticated host binding.
    pub executable: bool,
    /// Always false: no B-Rep readback.
    pub actual_geometry_verified: bool,
}

const MAX_DIMENSION_MM: i64 = 1_000_000_000;
fn valid_id(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
}
fn valid_owner(o: &OpeningOwnerEvidence) -> bool {
    if ![
        &o.session,
        &o.document,
        &o.wall_body_id,
        &o.opening_id,
        &o.entry_face_id,
        &o.exit_face_id,
        &o.entry_rim_loop_id,
        &o.exit_rim_loop_id,
    ]
    .iter()
    .all(|s| valid_id(s))
        || !o.jamb_face_ids.iter().all(|s| valid_id(s))
        || [o.revision, o.selection_version, o.plane_version]
            .iter()
            .any(|&v| v > MAX_SAFE_INTEGER)
        || o.entry_rim_loop_id == o.exit_rim_loop_id
        || o.declared_body_archive_sha256.len() != 64
        || !o
            .declared_body_archive_sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        return false;
    }
    let mut faces = BTreeSet::from([o.entry_face_id.as_str(), o.exit_face_id.as_str()]);
    faces.len() == 2 && o.jamb_face_ids.iter().all(|f| faces.insert(f.as_str()))
}
fn safe_coordinate(x: i64) -> bool {
    x.unsigned_abs() <= MAX_SAFE_INTEGER
}
fn width(a: [i64; 2]) -> Option<u64> {
    if !a.iter().all(|&x| safe_coordinate(x)) {
        return None;
    }
    a[1].checked_sub(a[0])
        .filter(|&d| (1..=MAX_DIMENSION_MM).contains(&d))
        .map(|d| d as u64)
}
fn need(reason: &str) -> OpeningScope {
    OpeningScope::NeedsEvidence {
        reason: reason.into(),
    }
}
fn unsupported(reason: &str) -> OpeningScope {
    OpeningScope::Unsupported {
        reason: reason.into(),
    }
}
fn source_conflict(reason: &str) -> OpeningScope {
    OpeningScope::Conflict {
        reason: reason.into(),
        target_x_mm: None,
        left_overrun_mm: 0,
        right_overrun_mm: 0,
        touches_wall_end: false,
    }
}
fn inspect(intent: &MoveOpeningIntent, e: &OpeningEvidence) -> Result<OpeningScope> {
    validate_move_opening(intent)?;
    let d = intent.delta_mm[0];
    if d.abs() > MAX_SAFE_INTEGER as f64 || d.fract() != 0. {
        return Ok(unsupported(
            "当前范围证据仅支持安全整数毫米位移；不能量化或截断。",
        ));
    }
    if e.grade == OpeningEvidenceGrade::Unverified {
        return Ok(need("缺少带有稳定窗口身份的来源证据。"));
    }
    if !e.owner.as_ref().is_some_and(valid_owner) {
        return Ok(need("缺少有效的墙、洞口、双侧环和四个洞壁归属记录。"));
    }
    if e.frame != WallFrame::WorldXzThicknessY {
        return Ok(unsupported("当前证据仅支持世界 XZ 墙面、Y 向厚度。"));
    }
    if !e.declared_rectangular_wall || !e.declared_through_opening {
        return Ok(need("缺少矩形墙与贯穿洞口证据。"));
    }
    match e.opening_count {
        None | Some(0) => return Ok(need("尚未定位唯一实际洞口。")),
        Some(1) => {}
        Some(_) => return Ok(unsupported("多洞口关系不在当前范围证据内。")),
    }
    let (Some(w), Some(o)) = (e.wall, e.opening) else {
        return Ok(need("缺少墙或洞口尺寸与边界证据。"));
    };
    let (wx, wy, wz) = (
        [w.min[0], w.max[0]],
        [w.min[1], w.max[1]],
        [w.min[2], w.max[2]],
    );
    let (
        Some(wall_length),
        Some(thickness),
        Some(wall_height),
        Some(opening_width),
        Some(opening_height),
    ) = (width(wx), width(wy), width(wz), width(o.x), width(o.z))
    else {
        return Ok(source_conflict("原墙或原洞口的尺寸、坐标或数值范围无效。"));
    };
    if o.y != wy || o.x[0] <= wx[0] || o.x[1] >= wx[1] || o.z[0] <= wz[0] || o.z[1] >= wz[1] {
        return Ok(source_conflict(
            "原洞口没有严格位于原墙轮廓内并贯穿整个厚度。",
        ));
    }
    let shift = d as i64;
    let x = [o.x[0].checked_add(shift), o.x[1].checked_add(shift)];
    let (Some(left), Some(right)) = (x[0], x[1]) else {
        return Err(Fault::new(ErrorCode::LimitExceeded, "目标洞口坐标溢出。"));
    };
    if !safe_coordinate(left) || !safe_coordinate(right) {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "目标洞口坐标超出安全范围。",
        ));
    }
    let left_overrun = (wx[0] - left).max(0) as u64;
    let right_overrun = (right - wx[1]).max(0) as u64;
    let touches = left == wx[0] || right == wx[1];
    if left_overrun > 0 || right_overrun > 0 || touches {
        return Ok(OpeningScope::Conflict{
            reason:format!("目标洞口须严格位于原墙端部内；左越界 {left_overrun} mm，右越界 {right_overrun} mm，不裁剪或缩窗。"),
            target_x_mm:Some([left,right]),left_overrun_mm:left_overrun,right_overrun_mm:right_overrun,touches_wall_end:touches,
        });
    }
    let target = OpeningBoxMm {
        x: [left, right],
        ..o
    };
    let gross = wall_length as u128 * thickness as u128 * wall_height as u128;
    let opening = opening_width as u128 * thickness as u128 * opening_height as u128;
    let section =
        wall_length as u128 * wall_height as u128 - opening_width as u128 * opening_height as u128;
    Ok(OpeningScope::WithinDeclaredBounds {
        oracle: OpeningOracle {
            unchanged_wall: w,
            source_opening: o,
            target_opening: target,
            width_mm: opening_width,
            height_mm: opening_height,
            thickness_mm: thickness,
            sill_above_wall_base_mm: (o.z[0] - wz[0]) as u64,
            gross_wall_volume_mm3: gross,
            opening_volume_mm3: opening,
            expected_net_volume_mm3: gross - opening,
            expected_xz_net_section_area_mm2: section,
        },
    })
}

/// Neither a positive scope check nor supplied IDs authorize execution.
pub fn check_opening_move(
    intent: &MoveOpeningIntent,
    evidence: &OpeningEvidence,
) -> Result<OpeningCheck> {
    Ok(OpeningCheck {
        grade: evidence.grade,
        scope: inspect(intent, evidence)?,
        executable: false,
        actual_geometry_verified: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> OpeningEvidence {
        OpeningEvidence {
            grade: OpeningEvidenceGrade::SyntheticFixture,
            owner: Some(OpeningOwnerEvidence {
                session: "synthetic-session".into(),
                document: "synthetic-document".into(),
                revision: 1,
                selection_version: 2,
                plane_version: 3,
                wall_body_id: "synthetic-wall".into(),
                opening_id: "synthetic-opening".into(),
                entry_face_id: "entry".into(),
                exit_face_id: "exit".into(),
                entry_rim_loop_id: "entry-loop".into(),
                exit_rim_loop_id: "exit-loop".into(),
                jamb_face_ids: ["j1".into(), "j2".into(), "j3".into(), "j4".into()],
                declared_body_archive_sha256: "0".repeat(64),
            }),
            frame: WallFrame::WorldXzThicknessY,
            wall: Some(WallBoxMm {
                min: [0, 0, 0],
                max: [8000, 200, 3600],
            }),
            opening: Some(OpeningBoxMm {
                x: [1200, 2700],
                y: [0, 200],
                z: [900, 2400],
            }),
            declared_rectangular_wall: true,
            declared_through_opening: true,
            opening_count: Some(1),
        }
    }
    fn check(delta: f64, e: &OpeningEvidence) -> OpeningCheck {
        check_opening_move(&MoveOpeningIntent::new([delta, 0., 0.]), e).unwrap()
    }
    #[test]
    fn w1_is_only_conditional_exact_scope_oracle() {
        let e = fixture();
        let r = check(600., &e);
        assert_eq!(r.grade, OpeningEvidenceGrade::SyntheticFixture);
        assert!(!r.executable && !r.actual_geometry_verified);
        let OpeningScope::WithinDeclaredBounds { oracle } = r.scope else {
            panic!("unexpected")
        };
        assert_eq!(oracle.unchanged_wall, e.wall.unwrap());
        assert_eq!(oracle.source_opening, e.opening.unwrap());
        assert_eq!(
            oracle.target_opening,
            OpeningBoxMm {
                x: [1800, 3300],
                y: [0, 200],
                z: [900, 2400]
            }
        );
        assert_eq!(
            (
                oracle.width_mm,
                oracle.height_mm,
                oracle.thickness_mm,
                oracle.sill_above_wall_base_mm
            ),
            (1500, 1500, 200, 900)
        );
        assert_eq!(
            (
                oracle.gross_wall_volume_mm3,
                oracle.opening_volume_mm3,
                oracle.expected_net_volume_mm3,
                oracle.expected_xz_net_section_area_mm2
            ),
            (5_760_000_000, 450_000_000, 5_310_000_000, 26_550_000)
        );
    }
    #[test]
    fn w2_and_contact_and_reverse_overrun_are_exact_conflicts() {
        let e = fixture();
        for (d, x, l, r, touch) in [
            (6000., [7200, 8700], 0, 700, false),
            (5300., [6500, 8000], 0, 0, true),
            (-1200., [0, 1500], 0, 0, true),
            (-1201., [-1, 1499], 1, 0, false),
        ] {
            let r0 = check(d, &e);
            assert!(!r0.executable && !r0.actual_geometry_verified);
            assert!(
                matches!(r0.scope,OpeningScope::Conflict{target_x_mm:Some(a),left_overrun_mm:b,right_overrun_mm:c,touches_wall_end:d,..} if a==x&&b==l&&c==r&&d==touch)
            );
        }
        assert_eq!(e, fixture());
    }
    #[test]
    fn missing_owner_or_unverified_grade_cannot_claim_bounds() {
        let mut e = fixture();
        e.owner = None;
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::NeedsEvidence { .. }
        ));
        e = fixture();
        e.grade = OpeningEvidenceGrade::Unverified;
        assert!(matches!(
            check(6000., &e).scope,
            OpeningScope::NeedsEvidence { .. }
        ));
        e = fixture();
        let owner = e.owner.as_mut().unwrap();
        owner.jamb_face_ids[0] = owner.entry_face_id.clone();
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::NeedsEvidence { .. }
        ));
        e = fixture();
        e.opening = None;
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::NeedsEvidence { .. }
        ));
        e = fixture();
        e.grade = OpeningEvidenceGrade::CallerSuppliedOwnerEvidence;
        let r = check(600., &e);
        assert!(!r.executable && !r.actual_geometry_verified);
    }
    #[test]
    fn wrong_axis_multiple_openings_and_unproved_throughness_refuse() {
        let mut e = fixture();
        assert!(check_opening_move(&MoveOpeningIntent::new([600., 1., 0.]), &e).is_err());
        assert!(check_opening_move(&MoveOpeningIntent::new([0., 0., 600.]), &e).is_err());
        e.opening_count = Some(2);
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::Unsupported { .. }
        ));
        e = fixture();
        e.frame = WallFrame::OtherOrUnknown;
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::Unsupported { .. }
        ));
        e = fixture();
        e.declared_through_opening = false;
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::NeedsEvidence { .. }
        ));
        e = fixture();
        e.opening.as_mut().unwrap().y = [0, 100];
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::Conflict { .. }
        ));
        e = fixture();
        e.opening.as_mut().unwrap().z = [0, 1500];
        assert!(matches!(
            check(600., &e).scope,
            OpeningScope::Conflict { .. }
        ));
    }
    #[test]
    fn no_fractional_mm_rounding_or_unsafe_arithmetic() {
        let e = fixture();
        let r = check_opening_move(&MoveOpeningIntent::new([0.5, 0., 0.]), &e);
        assert!(r.is_err() || r.is_ok_and(|r| matches!(r.scope, OpeningScope::Unsupported { .. })));
        let r = check_opening_move(
            &MoveOpeningIntent::new([MAX_SAFE_INTEGER as f64, 0., 0.]),
            &e,
        );
        assert!(r.is_err() || r.is_ok_and(|r| matches!(r.scope, OpeningScope::Unsupported { .. })));
    }
}
