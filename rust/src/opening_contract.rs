//! M3 opening-move intent and eligibility only. The current TOMO3D host
//! cannot provide a certified persistent opening binding. A syntactically
//! admitted intent, or a selected wall, is never a license to edit geometry.
use crate::types::{
    Capability, ErrorCode, Fault, Result, Snapshot, Vec3, INTENT_SCHEMA, MAX_SAFE_INTEGER,
};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use std::{collections::BTreeSet, fmt, marker::PhantomData};

const MAX_INTENT_BYTES: usize = 16 * 1024;
const MAX_OPERATIONS: usize = 4096;

/// W1/W2 pilot: translate one uniquely proven opening along signed world X.
/// Preserve the host wall body, outer boundary, sill, opening dimensions,
/// unrelated topology and all other objects. Those are mandatory semantics,
/// not model-supplied flags. No coordinates, IDs or binding token for an
/// actual opening are present in this proposal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveOpeningIntent {
    pub schema: String,
    pub operation: String,
    pub source: String,
    pub frame: String,
    pub delta_mm: Vec3,
}

impl MoveOpeningIntent {
    pub fn new(delta_mm: Vec3) -> Self {
        Self {
            schema: INTENT_SCHEMA.into(),
            operation: "move_opening".into(),
            source: "single_opening_of_selected_wall".into(),
            frame: "world".into(),
            delta_mm,
        }
    }
}

fn invalid(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn incompatible(message: &str) -> Fault {
    Fault::new(ErrorCode::IncompatibleHost, message)
}

/// Derived serde structs also admit positional arrays. The wire explicitly
/// requires a named object; deserialize directly so duplicates are rejected.
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct NamedVisitor<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for NamedVisitor<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named move-opening intent object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                m: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(m)).map(Named)
            }
        }
        d.deserialize_map(NamedVisitor(PhantomData))
    }
}

pub fn validate_move_opening(intent: &MoveOpeningIntent) -> Result<()> {
    if intent.schema != INTENT_SCHEMA
        || intent.operation != "move_opening"
        || intent.source != "single_opening_of_selected_wall"
        || intent.frame != "world"
    {
        return Err(invalid("不支持或不完整的移动洞口意图字段。"));
    }
    let [x, y, z] = intent.delta_mm;
    if !x.is_finite() || !y.is_finite() || !z.is_finite() || x == 0. || y != 0. || z != 0. {
        return Err(invalid(
            "试点仅允许沿世界 X 的有限非零毫米位移，Y 与 Z 必须为零。",
        ));
    }
    Ok(())
}

pub fn parse_move_opening(raw: &str) -> Result<MoveOpeningIntent> {
    if raw.is_empty() || raw.len() > MAX_INTENT_BYTES {
        return Err(invalid("移动洞口意图为空或超出传输限制。"));
    }
    let Named(intent): Named<MoveOpeningIntent> =
        serde_json::from_str(raw).map_err(|_| invalid("无法读取规范的移动洞口意图数据。"))?;
    validate_move_opening(&intent)?;
    Ok(intent)
}

fn safe(n: u64) -> bool {
    n <= MAX_SAFE_INTEGER
}
fn nonempty(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\0')
}

/// Eligibility check only: an explicit future move_opening capability,
/// compatible host, authorization and a single exact editable selection.
/// This does NOT prove that the selected entity is a wall, that it has a
/// unique through-opening, or that a proposed displacement is feasible.
/// A normal Snapshot contains no such evidence. An ordinary body move,
/// cutting a new hole, and Boolean are not substitutes.
pub fn validate_opening_context(cap: &Capability, snapshot: &Snapshot) -> Result<()> {
    if !safe(cap.protocol_major)
        || !safe(cap.max_new)
        || !nonempty(&cap.host_version)
        || cap.operations.len() > MAX_OPERATIONS
        || !cap.operations.iter().all(|s| nonempty(s))
        || cap.operations.iter().collect::<BTreeSet<_>>().len() != cap.operations.len()
        || !nonempty(&snapshot.session)
        || !nonempty(&snapshot.document)
        || ![
            snapshot.revision,
            snapshot.selection_version,
            snapshot.plane_version,
            snapshot.selection_count,
        ]
        .into_iter()
        .all(safe)
    {
        return Err(incompatible("宿主能力或文档快照不符合协议。"));
    }
    if cap.protocol_major != 1 || !cap.preview || !cap.undo {
        return Err(incompatible("宿主缺少兼容协议或可预览、可撤销保障。"));
    }
    if !cap.operations.iter().any(|op| op == "move_opening") {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "当前宿主未声明精确移动既有洞口能力。",
        ));
    }
    if !cap.write_authorized {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "当前未获得写入授权。",
        ));
    }
    if snapshot.selection_count != 1 {
        return Err(Fault::new(
            ErrorCode::SelectionRequired,
            "需要恰好一个选中的墙体。",
        ));
    }
    if !snapshot.selection_editable {
        return Err(Fault::new(
            ErrorCode::SelectionLocked,
            "选中的实体不可编辑。",
        ));
    }
    if !snapshot.selection_exact {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "选中的实体未声明精确几何能力。",
        ));
    }
    Ok(())
}

/// Diagnostic states, never authority. There is deliberately no "verified"
/// variant or constructor of an opening binding in this release. Even
/// declared geometric evidence is a read-only diagnosis until the actual
/// host can certify the persistent wall/rim/jamb identities and lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningBindingState {
    Unbound,
    Missing,
    Ambiguous,
    Unverified,
}

/// Explicit stop boundary: ALL current states refuse an actual binding.
/// No ordinary Snapshot, asserted capability, inferred slot or model
/// response can fabricate a verified opening for execution.
pub fn require_opening_binding(state: OpeningBindingState) -> Result<()> {
    match state {
        OpeningBindingState::Missing => Err(Fault::new(
            ErrorCode::SelectionRequired,
            "未找到可绑定的唯一洞口。",
        )),
        OpeningBindingState::Ambiguous => Err(Fault::new(
            ErrorCode::SelectionRequired,
            "存在多个可能洞口，需要明确选择。",
        )),
        OpeningBindingState::Unbound | OpeningBindingState::Unverified => Err(Fault::new(
            ErrorCode::Unsupported,
            "当前尚无真实宿主提供持久洞口身份及精确移动证明，不执行。",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn wire() -> Value {
        serde_json::to_value(MoveOpeningIntent::new([600., 0., 0.])).unwrap()
    }
    fn cap() -> Capability {
        Capability {
            protocol_major: 1,
            host_version: "pilot".into(),
            operations: vec!["move_opening".into()],
            max_new: 0,
            preview: true,
            undo: true,
            write_authorized: true,
        }
    }
    fn snapshot() -> Snapshot {
        Snapshot {
            session: "s".into(),
            document: "d".into(),
            revision: 3,
            selection_version: 2,
            plane_version: 1,
            selection_count: 1,
            selection_editable: true,
            selection_exact: true,
        }
    }
    #[test]
    fn w1_w2_are_proposals_not_geometric_success() {
        assert_eq!(
            wire(),
            json!({"schema":"tomoai.intent/1","operation":"move_opening","source":"single_opening_of_selected_wall","frame":"world","delta_mm":[600.,0.,0.]})
        );
        for x in [600., 6000., -600., 1.25] {
            let intent = MoveOpeningIntent::new([x, 0., -0.]);
            assert_eq!(
                parse_move_opening(&serde_json::to_string(&intent).unwrap()).unwrap(),
                intent
            );
        }
        // Even a hypothetical supported capability and normal single
        // selection is not a verified opening or a bounds determination.
        assert!(validate_opening_context(&cap(), &snapshot()).is_ok());
        for state in [
            OpeningBindingState::Unbound,
            OpeningBindingState::Missing,
            OpeningBindingState::Ambiguous,
            OpeningBindingState::Unverified,
        ] {
            assert!(require_opening_binding(state).is_err());
        }
    }
    #[test]
    fn reject_object_rim_ids_confirmation_bypass_and_other_operation() {
        for (key, value) in [
            ("body", json!("W0")),
            ("openingId", json!("hole")),
            ("entryRim", json!("l0")),
            ("confirmed", json!(true)),
            ("commit", json!(true)),
            ("preserveOuterBoundary", json!(false)),
            ("script", json!("code")),
            ("unit", json!("m")),
            ("frame", json!("local")),
            ("source", json!("single_selected_body")),
            ("schema", json!("tomoai.intent/2")),
            ("operation", json!("move")),
            ("openingVerified", json!(true)),
        ] {
            let mut row = wire();
            row[key] = value;
            assert_eq!(
                parse_move_opening(&row.to_string()).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        let raw = wire().to_string();
        for bad in[
            format!("{{\"operation\":\"move_opening\",{}",&raw[1..]),
            format!("{{\"oper\\u0061tion\":\"move_opening\",{}",&raw[1..]),
            format!("{raw} null"),
            r#"["tomoai.intent/1","move_opening","single_opening_of_selected_wall","world",[600,0,0]]"#.into(),
        ]{assert!(parse_move_opening(&bad).is_err());}
        let mut missing = wire();
        missing.as_object_mut().unwrap().remove("delta_mm");
        assert!(parse_move_opening(&missing.to_string()).is_err());
    }
    #[test]
    fn strictly_horizontal_nonzero_vector() {
        for v in [
            [0., -0., 0.],
            [0., 1., 0.],
            [1., 1., 0.],
            [1., 0., 1.],
            [f64::NAN, 0., 0.],
            [f64::INFINITY, 0., 0.],
            [1., f64::NAN, 0.],
        ] {
            assert_eq!(
                validate_move_opening(&MoveOpeningIntent::new(v))
                    .unwrap_err()
                    .code,
                ErrorCode::InvalidIntent
            );
        }
        for v in [
            json!([1, 0]),
            json!([1, 0, 0, 0]),
            json!(["600", 0, 0]),
            json!([true, 0, 0]),
            json!({"x":600,"y":0,"z":0}),
        ] {
            let mut row = wire();
            row["delta_mm"] = v;
            assert!(parse_move_opening(&row.to_string()).is_err());
        }
        assert!(parse_move_opening(&" ".repeat(MAX_INTENT_BYTES + 1)).is_err());
    }
    #[test]
    fn current_generic_host_capabilities_are_not_opening_capability() {
        let current = Capability {
            operations: vec![
                "move".into(),
                "array_linear".into(),
                "boolean".into(),
                "cut_planar_wall_opening".into(),
            ],
            ..cap()
        };
        assert_eq!(
            validate_opening_context(&current, &snapshot())
                .unwrap_err()
                .code,
            ErrorCode::Unsupported
        );
        for c in [
            Capability {
                protocol_major: 2,
                ..cap()
            },
            Capability {
                preview: false,
                ..cap()
            },
            Capability {
                undo: false,
                ..cap()
            },
            Capability {
                operations: vec!["move_opening".into(), "move_opening".into()],
                ..cap()
            },
            Capability {
                max_new: MAX_SAFE_INTEGER + 1,
                ..cap()
            },
        ] {
            assert_eq!(
                validate_opening_context(&c, &snapshot()).unwrap_err().code,
                ErrorCode::IncompatibleHost
            );
        }
        assert_eq!(
            validate_opening_context(
                &Capability {
                    write_authorized: false,
                    ..cap()
                },
                &snapshot()
            )
            .unwrap_err()
            .code,
            ErrorCode::WriteNotAuthorized
        );
        for n in [0, 2] {
            assert_eq!(
                validate_opening_context(
                    &cap(),
                    &Snapshot {
                        selection_count: n,
                        ..snapshot()
                    }
                )
                .unwrap_err()
                .code,
                ErrorCode::SelectionRequired
            );
        }
        assert_eq!(
            validate_opening_context(
                &cap(),
                &Snapshot {
                    selection_editable: false,
                    ..snapshot()
                }
            )
            .unwrap_err()
            .code,
            ErrorCode::SelectionLocked
        );
        assert_eq!(
            validate_opening_context(
                &cap(),
                &Snapshot {
                    selection_exact: false,
                    ..snapshot()
                }
            )
            .unwrap_err()
            .code,
            ErrorCode::Unsupported
        );
        assert_eq!(
            validate_opening_context(
                &cap(),
                &Snapshot {
                    revision: MAX_SAFE_INTEGER + 1,
                    ..snapshot()
                }
            )
            .unwrap_err()
            .code,
            ErrorCode::IncompatibleHost
        );
    }
    #[test]
    fn binding_blocks_are_distinct_but_none_permit_execution() {
        for state in [OpeningBindingState::Missing, OpeningBindingState::Ambiguous] {
            assert_eq!(
                require_opening_binding(state).unwrap_err().code,
                ErrorCode::SelectionRequired
            );
        }
        for state in [
            OpeningBindingState::Unbound,
            OpeningBindingState::Unverified,
        ] {
            assert_eq!(
                require_opening_binding(state).unwrap_err().code,
                ErrorCode::Unsupported
            );
        }
    }
}
