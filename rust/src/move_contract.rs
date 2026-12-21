//! Exact movement intent for one selected body. This is a proposal, never
//! an object binding, authorization, geometry operation or commitment.
use crate::types::{
    Capability, ErrorCode, Fault, Result, Snapshot, Vec3, INTENT_SCHEMA, MAX_SAFE_INTEGER,
};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use std::{collections::BTreeSet, fmt, marker::PhantomData};

const MAX_MOVE_BYTES: usize = 16 * 1024;
const MAX_OPERATIONS: usize = 4096;

/// SI conversion occurs only at the local host binding. World displacement
/// is authored in mm; the source identity is not a model-provided field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveIntent {
    pub schema: String,
    pub operation: String,
    pub source: String,
    pub frame: String,
    pub delta_mm: Vec3,
}

impl MoveIntent {
    pub fn new(delta_mm: Vec3) -> Self {
        Self {
            schema: INTENT_SCHEMA.into(),
            operation: "move".into(),
            source: "single_selected_body".into(),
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

/// Do not use JSON Value before validation: duplicate keys could disappear.
/// Serde's struct decoder also accepts positional arrays; the wire does not.
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct NamedVisitor<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for NamedVisitor<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named move intent object")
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

pub fn validate_move(intent: &MoveIntent) -> Result<()> {
    if intent.schema != INTENT_SCHEMA
        || intent.operation != "move"
        || intent.source != "single_selected_body"
        || intent.frame != "world"
    {
        return Err(invalid("不支持或不完整的移动意图字段。"));
    }
    if !intent.delta_mm.iter().all(|x| x.is_finite()) || intent.delta_mm.iter().all(|&x| x == 0.) {
        return Err(invalid("世界位移须为三个有限毫米分量，且不能为零向量。"));
    }
    Ok(())
}

pub fn parse_move(raw: &str) -> Result<MoveIntent> {
    if raw.is_empty() || raw.len() > MAX_MOVE_BYTES {
        return Err(invalid("移动意图数据为空或超出传输限制。"));
    }
    let Named(intent): Named<MoveIntent> =
        serde_json::from_str(raw).map_err(|_| invalid("无法读取规范的移动意图数据。"))?;
    validate_move(&intent)?;
    Ok(intent)
}

fn counter(n: u64) -> bool {
    n <= MAX_SAFE_INTEGER
}
fn nonempty(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\0')
}

/// Explicit move support, not implied by array support. A move creates no
/// objects, so max_new=0 is valid. Actual placement precision, object
/// identity, current locks and snapshot freshness require host admission.
pub fn validate_move_context(cap: &Capability, snapshot: &Snapshot) -> Result<()> {
    if !counter(cap.protocol_major)
        || !counter(cap.max_new)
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
        .all(counter)
    {
        return Err(incompatible("宿主能力或文档快照不符合协议。"));
    }
    if cap.protocol_major != 1 || !cap.preview || !cap.undo {
        return Err(incompatible("宿主缺少兼容协议或可预览、可撤销保障。"));
    }
    if !cap.operations.iter().any(|op| op == "move") {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "当前宿主未声明精确移动能力。",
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
            "需要恰好一个选中的源实体。",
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn wire() -> Value {
        serde_json::to_value(MoveIntent::new([600., 0., 0.])).unwrap()
    }
    fn cap() -> Capability {
        Capability {
            protocol_major: 1,
            host_version: "pilot".into(),
            operations: vec!["move".into()],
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
    fn c4_named_wire_and_sign_fraction_variants() {
        let expected = json!({"schema":"tomoai.intent/1","operation":"move","source":"single_selected_body","frame":"world","delta_mm":[600.,0.,0.]});
        assert_eq!(wire(), expected);
        assert_eq!(
            parse_move(&expected.to_string()).unwrap(),
            MoveIntent::new([600., 0., 0.])
        );
        let other = MoveIntent::new([-1.25, 0., 4.]);
        assert_eq!(
            parse_move(&serde_json::to_string(&other).unwrap()).unwrap(),
            other
        );
        assert!(validate_move_context(&cap(), &snapshot()).is_ok());
    }
    #[test]
    fn rejects_array_intent_and_forged_commit_object_or_units() {
        for (key, value) in [
            ("body", json!("C0")),
            ("objectId", json!("C0")),
            ("confirmed", json!(true)),
            ("commit", json!(true)),
            ("authorization", json!(true)),
            ("script", json!("code")),
            ("units", json!("m")),
            ("total_including_source", json!(8)),
            ("step_mm", json!([600, 0, 0])),
            ("schema", json!("tomoai.intent/2")),
            ("operation", json!("array_linear")),
            ("source", json!("C0")),
            ("frame", json!("local")),
        ] {
            let mut row = wire();
            row[key] = value;
            assert_eq!(
                parse_move(&row.to_string()).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        let raw = wire().to_string();
        for bad in [
            format!("{{\"operation\":\"move\",{}", &raw[1..]),
            format!("{{\"oper\\u0061tion\":\"move\",{}", &raw[1..]),
            format!("{raw} null"),
            r#"["tomoai.intent/1","move","single_selected_body","world",[600,0,0]]"#.into(),
        ] {
            assert_eq!(parse_move(&bad).unwrap_err().code, ErrorCode::InvalidIntent);
        }
        let mut row = wire();
        row.as_object_mut().unwrap().remove("delta_mm");
        assert!(parse_move(&row.to_string()).is_err());
    }
    #[test]
    fn rejects_nonfinite_zero_malformed_and_oversized() {
        for delta in [
            [0., -0., 0.],
            [f64::NAN, 0., 0.],
            [0., f64::INFINITY, 0.],
            [0., 0., f64::NEG_INFINITY],
        ] {
            assert_eq!(
                validate_move(&MoveIntent::new(delta)).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        for delta in [
            json!([1, 0]),
            json!([1, 0, 0, 0]),
            json!(["600", 0, 0]),
            json!([true, 0, 0]),
            json!({"0":1,"1":0,"2":0}),
            json!(null),
        ] {
            let mut row = wire();
            row["delta_mm"] = delta;
            assert_eq!(
                parse_move(&row.to_string()).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        assert!(parse_move(r#"{"schema":"tomoai.intent/1","operation":"move","source":"single_selected_body","frame":"world","delta_mm":[1e999,0,0]}"#).is_err());
        assert!(parse_move(&" ".repeat(MAX_MOVE_BYTES + 1)).is_err());
    }
    #[test]
    fn move_requires_its_own_capability_and_compatible_host() {
        assert_eq!(
            validate_move_context(
                &Capability {
                    operations: vec!["array_linear".into()],
                    ..cap()
                },
                &snapshot()
            )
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
                operations: vec!["move".into(), "move".into()],
                ..cap()
            },
            Capability {
                max_new: MAX_SAFE_INTEGER + 1,
                ..cap()
            },
        ] {
            assert_eq!(
                validate_move_context(&c, &snapshot()).unwrap_err().code,
                ErrorCode::IncompatibleHost
            );
        }
        assert_eq!(
            validate_move_context(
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
        let mut row = serde_json::to_value(Capability {
            write_authorized: false,
            ..cap()
        })
        .unwrap();
        row["confirmed"] = json!(true);
        let c: Capability = serde_json::from_value(row).unwrap();
        assert_eq!(
            validate_move_context(&c, &snapshot()).unwrap_err().code,
            ErrorCode::WriteNotAuthorized
        );
    }
    #[test]
    fn exactly_one_editable_exact_body_and_valid_snapshot() {
        for n in [0, 2] {
            assert_eq!(
                validate_move_context(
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
            validate_move_context(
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
            validate_move_context(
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
            validate_move_context(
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
        assert_eq!(
            validate_move_context(
                &cap(),
                &Snapshot {
                    document: "".into(),
                    ..snapshot()
                }
            )
            .unwrap_err()
            .code,
            ErrorCode::IncompatibleHost
        );
    }
}
