//! Deterministic array admission and local-only binding to TOMO3D's command
//! wire. The host owns model IDs, geometry, revisions, and confirmation.
use crate::{
    contracts::{validate_context, validate_intent},
    types::{
        ArrayIntent, ArraySummary, Capability, ErrorCode, Fault, Result, Snapshot,
        MAX_SAFE_INTEGER, PILOT_MAX_NEW,
    },
};
use serde::Serialize;
use std::collections::BTreeSet;

fn fault(code: ErrorCode, message: &str) -> Fault {
    Fault::new(code, message)
}

/// Convert count to total including source without rounding, clipping, or
/// imposing a context-dependent cap prematurely.
pub fn count_from_basis(count: u64, basis: &str) -> Result<u64> {
    let total = match basis {
        "total" => count,
        "additional" => count
            .checked_add(1)
            .ok_or_else(|| fault(ErrorCode::InvalidIntent, "含原件总数超出安全整数范围。"))?,
        _ => {
            return Err(fault(
                ErrorCode::InvalidIntent,
                "数量口径必须是含原件总数或新增数。",
            ))
        }
    };
    if !(2..=MAX_SAFE_INTEGER).contains(&total) {
        return Err(fault(
            ErrorCode::InvalidIntent,
            "阵列数量须为安全整数，且至少新增一个实体。",
        ));
    }
    Ok(total)
}

/// Reuse the closed-schema contract validation; apply the dynamic host cap
/// and deterministic numeric summary here. No CAD precision certificate is
/// inferred from a successful numeric conversion.
pub fn check_intent_against_context(
    intent: &ArrayIntent,
    cap: &Capability,
    snapshot: &Snapshot,
) -> Result<ArraySummary> {
    validate_intent(intent)?;
    validate_context(cap, snapshot)?;
    let new_count = intent.total_including_source - 1;
    if new_count > PILOT_MAX_NEW.min(cap.max_new) {
        return Err(fault(
            ErrorCode::LimitExceeded,
            "超过当前宿主单次新增上限，不截断或拆批。",
        ));
    }
    let n = new_count as f64;
    if intent
        .step_mm
        .iter()
        .any(|x| x.abs() > MAX_SAFE_INTEGER as f64 / n)
    {
        return Err(fault(
            ErrorCode::LimitExceeded,
            "阵列步长或累计偏移超出安全数值范围。",
        ));
    }
    // Convert each source component from mm to m exactly once; use the
    // represented metre value thereafter, retaining signed direction.
    let step_m = intent.step_mm.map(|x| x / 1000.);
    if step_m
        .iter()
        .zip(intent.step_mm)
        .any(|(m, mm)| !m.is_finite() || (*m == 0. && mm != 0.))
    {
        return Err(fault(
            ErrorCode::InvalidIntent,
            "毫米步长无法安全换算为米。",
        ));
    }
    let last_offset_m = step_m.map(|x| x * n);
    if !last_offset_m.iter().all(|x| x.is_finite()) {
        return Err(fault(
            ErrorCode::LimitExceeded,
            "末端偏移超出有限数值范围。",
        ));
    }
    Ok(ArraySummary {
        new_count,
        step_m,
        last_offset_m,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KernelWorldStep {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Matches TOMO3D KernelCommandV2::ArrayLinear wire (not a geometry model).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum KernelArrayLinear {
    ArrayLinear {
        body: String,
        new_bodies: Vec<String>,
        world_step: KernelWorldStep,
    },
}

const MAX_ID_BYTES: usize = 4096;
fn valid_id(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES && !id.trim().is_empty() && !id.chars().any(char::is_control)
}

/// All IDs originate from trusted local host selection and allocation, not
/// from model intent. Validate explicit cardinality and uniqueness only;
/// actual allocator freshness and geometry/transaction checks remain in the
/// host/kernel. A serializable command is not a permission to write.
pub fn bind_kernel_array(
    intent: &ArrayIntent,
    cap: &Capability,
    snapshot: &Snapshot,
    source_body_id: &str,
    new_body_ids: &[String],
) -> Result<KernelArrayLinear> {
    let summary = check_intent_against_context(intent, cap, snapshot)?;
    if !valid_id(source_body_id) {
        return Err(fault(ErrorCode::InvalidIntent, "宿主选中实体 ID 无效。"));
    }
    if new_body_ids.is_empty()
        || new_body_ids.len() > PILOT_MAX_NEW as usize
        || new_body_ids.len() != summary.new_count as usize
    {
        return Err(fault(
            ErrorCode::InvalidIntent,
            "新增实体 ID 数量须与阵列参数一致。",
        ));
    }
    let mut seen = BTreeSet::from([source_body_id]);
    for id in new_body_ids {
        if !valid_id(id) || !seen.insert(id.as_str()) {
            return Err(fault(
                ErrorCode::InvalidIntent,
                "新增实体 ID 无效、重复或与原件冲突。",
            ));
        }
    }
    let [x, y, z] = summary.step_m;
    Ok(KernelArrayLinear::ArrayLinear {
        body: source_body_id.to_owned(),
        new_bodies: new_body_ids.to_vec(),
        world_step: KernelWorldStep { x, y, z },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cap() -> Capability {
        Capability {
            protocol_major: 1,
            host_version: "actual-kernel".into(),
            operations: vec!["array_linear".into()],
            max_new: 256,
            preview: true,
            undo: true,
            write_authorized: true,
        }
    }
    fn snapshot() -> Snapshot {
        Snapshot {
            session: "S".into(),
            document: "D".into(),
            revision: 1,
            selection_version: 2,
            plane_version: 3,
            selection_count: 1,
            selection_editable: true,
            selection_exact: true,
        }
    }
    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("host/body-{i}")).collect()
    }
    fn check(intent: &ArrayIntent) -> Result<ArraySummary> {
        check_intent_against_context(intent, &cap(), &snapshot())
    }

    #[test]
    fn c1_c2_c3_summaries_preserve_literal_units_and_sign() {
        for (mm, count, new_count, step, last) in [
            ([8000., 0., 0.], 8, 7, [8., 0., 0.], [56., 0., 0.]),
            ([6000., 0., 0.], 8, 7, [6., 0., 0.], [42., 0., 0.]),
            ([-7500., 0., 0.], 5, 4, [-7.5, 0., 0.], [-30., 0., 0.]),
            (
                [-125.5, 250., 1000.],
                3,
                2,
                [-0.1255, 0.25, 1.],
                [-0.251, 0.5, 2.],
            ),
        ] {
            assert_eq!(
                check(&ArrayIntent::new(mm, count)).unwrap(),
                ArraySummary {
                    new_count,
                    step_m: step,
                    last_offset_m: last
                }
            );
        }
    }
    #[test]
    fn count_basis_never_guesses_or_clips() {
        assert_eq!(count_from_basis(8, "total").unwrap(), 8);
        assert_eq!(count_from_basis(8, "additional").unwrap(), 9);
        assert_eq!(count_from_basis(1, "additional").unwrap(), 2);
        for (count, basis) in [
            (0, "total"),
            (1, "total"),
            (0, "additional"),
            (8, "unknown"),
            (MAX_SAFE_INTEGER, "additional"),
            (u64::MAX, "additional"),
        ] {
            assert_eq!(
                count_from_basis(count, basis).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
    }
    #[test]
    fn n2_and_live_cap_are_strict_single_transaction_limits() {
        let mut c = cap();
        let i = ArrayIntent::new([8000., 0., 0.], 257);
        assert_eq!(check(&i).unwrap().new_count, 256);
        c.max_new = 999;
        assert_eq!(
            check_intent_against_context(&ArrayIntent::new([8000., 0., 0.], 258), &c, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::LimitExceeded
        );
        c.max_new = 6;
        let i = ArrayIntent::new([8000., 0., 0.], 8);
        assert_eq!(
            check_intent_against_context(&i, &c, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::LimitExceeded
        );
        c.max_new = 7;
        assert_eq!(
            check_intent_against_context(&i, &c, &snapshot())
                .unwrap()
                .new_count,
            7
        );
    }
    #[test]
    fn host_and_snapshot_fences_and_numeric_failures() {
        let i = ArrayIntent::new([8000., 0., 0.], 8);
        let mut c = cap();
        c.protocol_major = 2;
        assert_eq!(
            check_intent_against_context(&i, &c, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::IncompatibleHost
        );
        c = cap();
        c.preview = false;
        assert_eq!(
            check_intent_against_context(&i, &c, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::IncompatibleHost
        );
        c = cap();
        c.undo = false;
        assert_eq!(
            check_intent_against_context(&i, &c, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::IncompatibleHost
        );
        c = cap();
        c.write_authorized = false;
        assert_eq!(
            check_intent_against_context(&i, &c, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::WriteNotAuthorized
        );
        c = cap();
        c.operations.clear();
        assert_eq!(
            check_intent_against_context(&i, &c, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::Unsupported
        );
        let mut s = snapshot();
        s.selection_count = 2;
        assert_eq!(
            check_intent_against_context(&i, &cap(), &s)
                .unwrap_err()
                .code,
            ErrorCode::SelectionRequired
        );
        s = snapshot();
        s.selection_editable = false;
        assert_eq!(
            check_intent_against_context(&i, &cap(), &s)
                .unwrap_err()
                .code,
            ErrorCode::SelectionLocked
        );
        s = snapshot();
        s.selection_exact = false;
        assert_eq!(
            check_intent_against_context(&i, &cap(), &s)
                .unwrap_err()
                .code,
            ErrorCode::Unsupported
        );
        s = snapshot();
        s.revision = MAX_SAFE_INTEGER + 1;
        assert_eq!(
            check_intent_against_context(&i, &cap(), &s)
                .unwrap_err()
                .code,
            ErrorCode::IncompatibleHost
        );
        for step in [
            [0., 0., 0.],
            [f64::NAN, 0., 0.],
            [f64::INFINITY, 0., 0.],
            [f64::from_bits(1), 0., 0.],
            [MAX_SAFE_INTEGER as f64, 0., 0.],
            [1e300, 0., 0.],
        ] {
            assert!(check(&ArrayIntent::new(step, 8)).is_err());
        }
    }
    #[test]
    fn binder_serializes_real_wire_and_copies_only_host_ids() {
        let i = ArrayIntent::new([8000., 0., 0.], 8);
        let mut allocated = ids(7);
        let wire = bind_kernel_array(&i, &cap(), &snapshot(), "source", &allocated).unwrap();
        let original = allocated.clone();
        allocated[0] = "changed".into();
        assert_eq!(
            serde_json::to_value(&wire).unwrap(),
            json!({"type":"array_linear","body":"source","new_bodies":original,"world_step":{"x":8.0,"y":0.0,"z":0.0}})
        );
        let rev = bind_kernel_array(
            &ArrayIntent::new([-7500., 0., 0.], 5),
            &cap(),
            &snapshot(),
            "源柱",
            &ids(4),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(rev).unwrap()["world_step"],
            json!({"x":-7.5,"y":0.0,"z":0.0})
        );
    }
    #[test]
    fn binder_rejects_id_collisions_and_limit_or_permission() {
        let i = ArrayIntent::new([8000., 0., 0.], 8);
        for source in ["", " ", "\u{85}", "source\n", &"㐀".repeat(1400)] {
            assert!(bind_kernel_array(&i, &cap(), &snapshot(), source, &ids(7)).is_err());
        }
        for n in [0, 6, 8] {
            assert!(bind_kernel_array(&i, &cap(), &snapshot(), "source", &ids(n)).is_err());
        }
        for bad in ["source", "host/body-1", "bad\0", ""] {
            let mut out = ids(7);
            out[0] = bad.into();
            assert!(bind_kernel_array(&i, &cap(), &snapshot(), "source", &out).is_err());
        }
        let mut c = cap();
        c.write_authorized = false;
        assert_eq!(
            bind_kernel_array(&i, &c, &snapshot(), "source", &ids(7))
                .unwrap_err()
                .code,
            ErrorCode::WriteNotAuthorized
        );
        let max = ArrayIntent::new([8000., 0., 0.], 257);
        assert!(bind_kernel_array(&max, &cap(), &snapshot(), "source", &ids(256)).is_ok());
        assert!(bind_kernel_array(
            &ArrayIntent::new([8000., 0., 0.], 258),
            &cap(),
            &snapshot(),
            "source",
            &ids(257)
        )
        .is_err());
    }
    #[test]
    fn forged_model_ids_confirmation_and_unsafe_json_do_not_enter_binding() {
        let base = serde_json::to_value(ArrayIntent::new([8000., 0., 0.], 8)).unwrap();
        for (key, v) in [
            ("body", json!("source")),
            ("objectIds", json!(["source"])),
            ("confirmed", json!(true)),
            ("lease", json!("forged")),
        ] {
            let mut forged = base.clone();
            forged[key] = v;
            assert!(crate::contracts::parse_intent(&forged.to_string()).is_err());
        }
        for v in [
            json!([8000, 0]),
            json!([8000, 0, 0, 0]),
            json!(["8000", 0, 0]),
        ] {
            let mut malformed = base.clone();
            malformed["step_mm"] = v;
            assert!(crate::contracts::parse_intent(&malformed.to_string()).is_err());
        }
    }
}
