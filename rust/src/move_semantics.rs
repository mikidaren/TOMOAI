//! M2/C4 deterministic selected-root displacement admission and exact command
//! binding. No geometry, selection ID allocation, or renderer timing here.
use crate::{
    move_contract::{validate_move, validate_move_context, MoveIntent},
    semantics::KernelWorldStep,
    types::{Capability, ErrorCode, Fault, Result, Snapshot, Vec3, MAX_SAFE_INTEGER},
};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveSummary {
    pub new_count: u64,
    pub updated_count: u64,
    pub displacement_m: Vec3,
    /// Required invariant for the host/independent verifier, not a measured
    /// geometry or buffer-preservation receipt.
    pub preserve_other_entities: bool,
}

fn invalid(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}

pub fn check_move_against_context(
    intent: &MoveIntent,
    cap: &Capability,
    snapshot: &Snapshot,
) -> Result<MoveSummary> {
    validate_move(intent)?;
    validate_move_context(cap, snapshot)?;
    if intent
        .delta_mm
        .iter()
        .any(|x| x.abs() > MAX_SAFE_INTEGER as f64)
    {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "移动距离超出安全数值范围。",
        ));
    }
    // One mm -> m conversion. The real kernel must independently certify
    // exact addition to the selected body's current world placement.
    let displacement_m = intent.delta_mm.map(|x| x / 1000.);
    if displacement_m
        .iter()
        .zip(intent.delta_mm)
        .any(|(m, mm)| !m.is_finite() || (*m == 0. && mm != 0.))
    {
        return Err(invalid("毫米移动向量无法安全换算为米。"));
    }
    Ok(MoveSummary {
        new_count: 0,
        updated_count: 1,
        displacement_m,
        preserve_other_entities: true,
    })
}

/// Actual TOMO3D KernelCommandV2::Move wire. No model-assigned real IDs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KernelMove {
    Move {
        body: String,
        world_displacement: KernelWorldStep,
    },
}

/// Binds the already selected existing source ID provided by a trusted host.
/// Membership, authorization freshness, revision, and actual placement
/// precision are not proven by this serializer.
pub fn bind_kernel_move(
    intent: &MoveIntent,
    cap: &Capability,
    snapshot: &Snapshot,
    source_body_id: &str,
) -> Result<KernelMove> {
    let summary = check_move_against_context(intent, cap, snapshot)?;
    if source_body_id.len() > 4096
        || source_body_id.trim().is_empty()
        || source_body_id.chars().any(char::is_control)
    {
        return Err(invalid("宿主选中实体 ID 无效。"));
    }
    let [x, y, z] = summary.displacement_m;
    Ok(KernelMove::Move {
        body: source_body_id.to_owned(),
        world_displacement: KernelWorldStep { x, y, z },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::move_contract::parse_move;
    use serde_json::json;
    fn cap() -> Capability {
        Capability {
            protocol_major: 1,
            host_version: "actual-kernel".into(),
            operations: vec!["move".into()],
            max_new: 0,
            preview: true,
            undo: true,
            write_authorized: true,
        }
    }
    fn snapshot() -> Snapshot {
        Snapshot {
            session: "session".into(),
            document: "document".into(),
            revision: 1,
            selection_version: 2,
            plane_version: 3,
            selection_count: 1,
            selection_editable: true,
            selection_exact: true,
        }
    }
    #[test]
    fn c4_updates_one_preserves_other_entities_as_required_and_allocates_zero() {
        let i = MoveIntent::new([600., 0., 0.]);
        let v = check_move_against_context(&i, &cap(), &snapshot()).unwrap();
        assert_eq!(
            v,
            MoveSummary {
                new_count: 0,
                updated_count: 1,
                displacement_m: [0.6, 0., 0.],
                preserve_other_entities: true
            }
        );
        let command = bind_kernel_move(&i, &cap(), &snapshot(), "C0").unwrap();
        assert_eq!(
            serde_json::to_value(command).unwrap(),
            json!({"type":"move","body":"C0","world_displacement":{"x":0.6,"y":0.0,"z":0.0}})
        );
        let i = MoveIntent::new([-7500., 250., -125.5]);
        assert_eq!(
            check_move_against_context(&i, &cap(), &snapshot())
                .unwrap()
                .displacement_m,
            [-7.5, 0.25, -0.1255]
        );
    }
    #[test]
    fn all_host_context_fences_and_operation_scope() {
        let i = MoveIntent::new([600., 0., 0.]);
        let mut c = cap();
        let mut s = snapshot();
        c.operations = vec!["array_linear".into()];
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::Unsupported
        );
        c = cap();
        c.protocol_major = 2;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::IncompatibleHost
        );
        c = cap();
        c.preview = false;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::IncompatibleHost
        );
        c = cap();
        c.undo = false;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::IncompatibleHost
        );
        c = cap();
        c.write_authorized = false;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::WriteNotAuthorized
        );
        c = cap();
        s.selection_count = 0;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::SelectionRequired
        );
        s.selection_count = 2;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::SelectionRequired
        );
        s = snapshot();
        s.selection_editable = false;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::SelectionLocked
        );
        s = snapshot();
        s.selection_exact = false;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::Unsupported
        );
        s = snapshot();
        s.revision = MAX_SAFE_INTEGER + 1;
        assert_eq!(
            check_move_against_context(&i, &c, &s).unwrap_err().code,
            ErrorCode::IncompatibleHost
        );
    }
    #[test]
    fn zero_nonfinite_underflow_and_excessive_displacement_refuse() {
        for v in [
            [0., 0., 0.],
            [f64::NAN, 0., 0.],
            [f64::INFINITY, 0., 0.],
            [f64::from_bits(1), 0., 0.],
            [600., f64::from_bits(1), 0.],
        ] {
            assert_eq!(
                check_move_against_context(&MoveIntent::new(v), &cap(), &snapshot())
                    .unwrap_err()
                    .code,
                ErrorCode::InvalidIntent
            );
        }
        assert_eq!(
            check_move_against_context(
                &MoveIntent::new([MAX_SAFE_INTEGER as f64 + 1., 0., 0.]),
                &cap(),
                &snapshot()
            )
            .unwrap_err()
            .code,
            ErrorCode::LimitExceeded
        );
    }
    #[test]
    fn no_model_ids_forged_confirmation_or_allocated_ids_in_command() {
        let i = MoveIntent::new([600., 0., 0.]);
        let wire = serde_json::to_value(&i).unwrap();
        for (key, value) in [
            ("body", json!("C0")),
            ("objectIds", json!(["C0"])),
            ("confirmed", json!(true)),
            ("new_bodies", json!(["new-id"])),
        ] {
            let mut forged = wire.clone();
            forged[key] = value;
            assert!(parse_move(&forged.to_string()).is_err());
        }
        for id in ["", " ", "\u{85}", "bad\n", &"测".repeat(1400)] {
            assert!(bind_kernel_move(&i, &cap(), &snapshot(), id).is_err());
        }
        assert!(bind_kernel_move(&i, &cap(), &snapshot(), "原柱").is_ok());
    }
}
