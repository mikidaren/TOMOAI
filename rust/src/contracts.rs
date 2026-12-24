//! Data-only admission for the versioned intent and local host context.
//! Parsing a proposal never binds an entity, grants permission, or writes.
use crate::types::{
    ArrayIntent, Capability, ErrorCode, Fault, Result, Snapshot, INTENT_SCHEMA, MAX_SAFE_INTEGER,
    PILOT_MAX_NEW,
};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer,
};
use std::{collections::BTreeSet, fmt, marker::PhantomData};

/// The pilot intent is a compact six-field message, not a document archive.
const MAX_INTENT_BYTES: usize = 16 * 1024;
const MAX_OPERATIONS: usize = 4096;

fn invalid(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn incompatible(message: &str) -> Fault {
    Fault::new(ErrorCode::IncompatibleHost, message)
}

/// A derived Rust struct also deserializes positional sequences. Only a
/// named map is a valid intent wire record; enforce that before the struct's
/// own strict field/duplicate-key checks. Never deserialize to a JSON Value
/// first, which would silently collapse duplicate keys.
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct NamedVisitor<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for NamedVisitor<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named intent object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Named)
            }
        }
        d.deserialize_map(NamedVisitor(PhantomData))
    }
}

pub fn validate_intent(intent: &ArrayIntent) -> Result<()> {
    if intent.schema != INTENT_SCHEMA
        || intent.operation != "array_linear"
        || intent.source != "single_selected_body"
        || intent.frame != "world"
    {
        return Err(invalid("不支持或不完整的意图字段。"));
    }
    if !intent.step_mm.iter().all(|x| x.is_finite()) || intent.step_mm.iter().all(|&x| x == 0.0) {
        return Err(invalid("世界步长须为三个有限毫米分量，且不能为零向量。"));
    }
    let count = intent.total_including_source;
    if !(2..=MAX_SAFE_INTEGER).contains(&count) {
        return Err(invalid("含原件总数须为至少 2 的安全整数。"));
    }
    if count - 1 > PILOT_MAX_NEW {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "新增数量超过试点单次上限，不截断或分批。",
        ));
    }
    Ok(())
}

/// Parse a single named JSON object; unknown or duplicate fields, invalid
/// numeric types, trailing content and malformed input fail closed. Error
/// text deliberately does not echo untrusted input or private project data.
pub fn parse_intent(raw: &str) -> Result<ArrayIntent> {
    if raw.is_empty() || raw.len() > MAX_INTENT_BYTES {
        return Err(invalid("意图数据为空或超出传输限制。"));
    }
    let Named(intent): Named<ArrayIntent> =
        serde_json::from_str(raw).map_err(|_| invalid("无法读取规范的意图数据。"))?;
    validate_intent(&intent)?;
    Ok(intent)
}

fn nonempty(value: &str) -> bool {
    !value.trim().is_empty() && !value.contains('\0')
}
fn counter(value: u64) -> bool {
    value <= MAX_SAFE_INTEGER
}

/// Mirrors the pilot admission gates. The typed DTO preserves known host
/// fields only: unknown optional response fields are not authorization and
/// must never be read by the planning path. The host must independently
/// check the proposed count, geometry budget and fresh document binding.
pub(crate) fn validate_context_base(cap: &Capability, snapshot: &Snapshot) -> Result<()> {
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
    Ok(())
}

pub fn validate_context(cap: &Capability, snapshot: &Snapshot) -> Result<()> {
    validate_context_base(cap, snapshot)?;
    if !cap.operations.iter().any(|op| op == "array_linear") {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "当前宿主未声明精确线性阵列能力。",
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

    fn intent() -> ArrayIntent {
        ArrayIntent::new([8000., 0., 0.], 8)
    }
    fn wire() -> Value {
        serde_json::to_value(intent()).unwrap()
    }
    fn cap() -> Capability {
        Capability {
            protocol_major: 1,
            host_version: "pilot".into(),
            operations: vec!["array_linear".into()],
            max_new: 256,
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
    fn canonical_and_parameter_variants() {
        let raw = serde_json::to_string(&intent()).unwrap();
        assert_eq!(parse_intent(&raw).unwrap(), intent());
        for value in [
            ArrayIntent::new([-1000., 0., 0.], 2),
            ArrayIntent::new([0., 6., -7.], 257),
        ] {
            assert_eq!(
                parse_intent(&serde_json::to_string(&value).unwrap()).unwrap(),
                value
            );
        }
    }

    #[test]
    fn strict_named_wire_rejects_forged_fields_and_duplicate_keys() {
        for (name, value) in [
            ("confirmed", json!(true)),
            ("commit", json!(true)),
            ("objectId", json!("C0")),
            ("selectedIds", json!(["C0"])),
            ("script", json!("code")),
            ("unit", json!("m")),
            ("schema", json!("tomoai.intent/2")),
            ("operation", json!("delete")),
            ("source", json!("C0")),
            ("frame", json!("cplane")),
        ] {
            let mut row = wire();
            row[name] = value;
            assert_eq!(
                parse_intent(&row.to_string()).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        let mut missing = wire();
        missing.as_object_mut().unwrap().remove("frame");
        assert_eq!(
            parse_intent(&missing.to_string()).unwrap_err().code,
            ErrorCode::InvalidIntent
        );
        let raw = serde_json::to_string(&intent()).unwrap();
        let duplicate = format!("{{\"operation\":\"array_linear\",{}", &raw[1..]);
        let escaped = format!("{{\"oper\\u0061tion\":\"array_linear\",{}", &raw[1..]);
        for bad in [
            duplicate,
            escaped,
            format!("{raw} null"),
            r#"["tomoai.intent/1","array_linear","single_selected_body","world",[8000,0,0],8]"#
                .into(),
            "null".into(),
            "[]".into(),
        ] {
            assert_eq!(
                parse_intent(&bad).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
    }

    #[test]
    fn exact_numeric_types_zero_vectors_and_bounds() {
        for value in [
            json!([0, 0, -0.0]),
            json!([1, 0]),
            json!([1, 0, 0, 0]),
            json!(["8000", 0, 0]),
            json!([true, 0, 0]),
            json!({"0":1,"1":0,"2":0}),
        ] {
            let mut row = wire();
            row["step_mm"] = value;
            assert_eq!(
                parse_intent(&row.to_string()).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        for count in [
            json!(0),
            json!(1),
            json!(-1),
            json!(8.5),
            json!("8"),
            json!(true),
            json!(MAX_SAFE_INTEGER + 1),
        ] {
            let mut row = wire();
            row["total_including_source"] = count;
            assert_eq!(
                parse_intent(&row.to_string()).unwrap_err().code,
                ErrorCode::InvalidIntent
            );
        }
        for count in [258, MAX_SAFE_INTEGER] {
            assert_eq!(
                validate_intent(&ArrayIntent::new([1., 0., 0.], count))
                    .unwrap_err()
                    .code,
                ErrorCode::LimitExceeded
            );
        }
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                validate_intent(&ArrayIntent::new([x, 0., 0.], 2))
                    .unwrap_err()
                    .code,
                ErrorCode::InvalidIntent
            );
        }
        let raw = serde_json::to_string(&intent())
            .unwrap()
            .replace("8000.0", "1e999");
        assert_eq!(
            parse_intent(&raw).unwrap_err().code,
            ErrorCode::InvalidIntent
        );
        assert_eq!(
            parse_intent(&" ".repeat(MAX_INTENT_BYTES + 1))
                .unwrap_err()
                .code,
            ErrorCode::InvalidIntent
        );
    }

    #[test]
    fn host_compatibility_and_selection_fences() {
        assert!(validate_context(&cap(), &snapshot()).is_ok());
        let mut c = cap();
        c.operations.push("future_operation".into());
        c.max_new = 0;
        assert!(validate_context(&c, &snapshot()).is_ok());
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
                max_new: MAX_SAFE_INTEGER + 1,
                ..cap()
            },
            Capability {
                operations: vec!["array_linear".into(), "array_linear".into()],
                ..cap()
            },
            Capability {
                host_version: "".into(),
                ..cap()
            },
        ] {
            assert_eq!(
                validate_context(&c, &snapshot()).unwrap_err().code,
                ErrorCode::IncompatibleHost
            );
        }
        assert_eq!(
            validate_context(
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
        assert_eq!(
            validate_context(
                &Capability {
                    operations: vec!["other".into()],
                    ..cap()
                },
                &snapshot()
            )
            .unwrap_err()
            .code,
            ErrorCode::Unsupported
        );
        for n in [0, 2] {
            assert_eq!(
                validate_context(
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
            validate_context(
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
            validate_context(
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
            validate_context(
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
            validate_context(
                &cap(),
                &Snapshot {
                    session: "\0".into(),
                    ..snapshot()
                }
            )
            .unwrap_err()
            .code,
            ErrorCode::IncompatibleHost
        );
    }

    #[test]
    fn optional_host_fields_cannot_grant_authority() {
        let mut c = serde_json::to_value(cap()).unwrap();
        c["writeAuthorized"] = json!(false);
        c["confirmed"] = json!(true);
        c["additionalPermission"] = json!(true);
        let typed: Capability = serde_json::from_value(c).unwrap();
        assert!(!typed.write_authorized);
        assert_eq!(
            validate_context(&typed, &snapshot()).unwrap_err().code,
            ErrorCode::WriteNotAuthorized
        );
        let mut s = serde_json::to_value(snapshot()).unwrap();
        s["futureField"] = json!(42);
        let typed: Snapshot = serde_json::from_value(s).unwrap();
        assert_eq!(typed, snapshot());
    }
}
