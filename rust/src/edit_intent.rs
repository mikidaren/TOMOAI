//! Closed heterogeneous edit intent for one controller. Existing wire objects
//! unchanged, no opening or generic/model-supplied executable commands.
use crate::{
    contracts::validate_intent,
    move_contract::{validate_move, MoveIntent},
    types::{ArrayIntent, ErrorCode, Fault, Result, Vec3},
};
use serde::{
    de::{Error as DeError, MapAccess, Visitor},
    ser::Error as SerError,
    Deserialize, Deserializer, Serialize, Serializer,
};
use std::fmt;
const MAX_EDIT_BYTES: usize = 16 * 1024;
#[derive(Debug, Clone, PartialEq)]
pub enum EditIntent {
    Array(ArrayIntent),
    Move(MoveIntent),
}
impl From<ArrayIntent> for EditIntent {
    fn from(v: ArrayIntent) -> Self {
        Self::Array(v)
    }
}
impl From<MoveIntent> for EditIntent {
    fn from(v: MoveIntent) -> Self {
        Self::Move(v)
    }
}
impl EditIntent {
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Array(_) => "array_linear",
            Self::Move(_) => "move",
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Array(v) => validate_intent(v),
            Self::Move(v) => validate_move(v),
        }
    }
}
impl Serialize for EditIntent {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.validate()
            .map_err(|_| S::Error::custom("invalid edit intent"))?;
        match self {
            Self::Array(v) => v.serialize(s),
            Self::Move(v) => v.serialize(s),
        }
    }
}
impl<'de> Deserialize<'de> for EditIntent {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct NamedEdit;
        impl<'de> Visitor<'de> for NamedEdit {
            type Value = EditIntent;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named supported edit intent")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut a: A,
            ) -> std::result::Result<EditIntent, A::Error> {
                // Direct typed map visitor preserves duplicate keys and rejects nulls.
                let (mut schema, mut operation, mut source, mut frame): (
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                ) = (None, None, None, None);
                let (mut step, mut count, mut delta): (Option<Vec3>, Option<u64>, Option<Vec3>) =
                    (None, None, None);
                macro_rules! field {
                    ($slot:ident) => {{
                        if $slot.is_some() {
                            return Err(A::Error::custom("duplicate intent field"));
                        }
                        $slot = Some(a.next_value()?);
                    }};
                }
                while let Some(k) = a.next_key::<String>()? {
                    match k.as_str() {
                        "schema" => field!(schema),
                        "operation" => field!(operation),
                        "source" => field!(source),
                        "frame" => field!(frame),
                        "step_mm" => field!(step),
                        "total_including_source" => field!(count),
                        "delta_mm" => field!(delta),
                        _ => return Err(A::Error::custom("unknown intent field")),
                    }
                }
                let schema = schema.ok_or_else(|| A::Error::missing_field("schema"))?;
                let operation = operation.ok_or_else(|| A::Error::missing_field("operation"))?;
                let source = source.ok_or_else(|| A::Error::missing_field("source"))?;
                let frame = frame.ok_or_else(|| A::Error::missing_field("frame"))?;
                let out = match (operation.as_str(), step, count, delta) {
                    ("array_linear", Some(step_mm), Some(total_including_source), None) => {
                        EditIntent::Array(ArrayIntent {
                            schema,
                            operation,
                            source,
                            frame,
                            step_mm,
                            total_including_source,
                        })
                    }
                    ("move", None, None, Some(delta_mm)) => EditIntent::Move(MoveIntent {
                        schema,
                        operation,
                        source,
                        frame,
                        delta_mm,
                    }),
                    _ => return Err(A::Error::custom("unsupported operation or invalid fields")),
                };
                out.validate()
                    .map_err(|_| A::Error::custom("invalid edit intent"))?;
                Ok(out)
            }
        }
        d.deserialize_map(NamedEdit)
    }
}
pub fn parse_edit_intent(raw: &str) -> Result<EditIntent> {
    if raw.is_empty() || raw.len() > MAX_EDIT_BYTES {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "编辑意图为空或超出传输限制。",
        ));
    }
    serde_json::from_str(raw)
        .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "需要严格命名、受支持的编辑意图。"))
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_existing_wire_and_roundtrip() {
        let a = ArrayIntent::new([0., 600., 0.], 8);
        let m = MoveIntent::new([600., 0., 0.]);
        for (s, v) in [
            (serde_json::to_string(&a).unwrap(), EditIntent::from(a)),
            (serde_json::to_string(&m).unwrap(), EditIntent::from(m)),
        ] {
            assert_eq!(serde_json::to_string(&v).unwrap(), s);
            assert_eq!(parse_edit_intent(&s).unwrap(), v);
        }
    }
    #[test]
    fn strict_dispatch_rejects_cross_fields_and_unsupported() {
        let a = serde_json::to_value(ArrayIntent::new([600., 0., 0.], 2)).unwrap();
        let m = serde_json::to_value(MoveIntent::new([600., 0., 0.])).unwrap();
        for (orig, key, val) in [
            (&a, "delta_mm", json!(null)),
            (&a, "delta_mm", json!([1, 0, 0])),
            (&m, "step_mm", json!(null)),
            (&m, "total_including_source", json!(2)),
            (&m, "operation", json!("opening")),
            (&a, "operation", json!("move")),
            (&a, "selectedBodyId", json!("C0")),
            (&m, "confirmed", json!(true)),
            (&m, "delta_mm", json!(null)),
        ] {
            let mut q = orig.clone();
            q[key] = val;
            assert!(parse_edit_intent(&q.to_string()).is_err());
        }
    }
    #[test]
    fn duplicate_positional_trailing_and_invalid_typed_refused() {
        let m = serde_json::to_string(&MoveIntent::new([600., 0., 0.])).unwrap();
        for raw in [
            format!("{{\"operation\":\"move\",{}", &m[1..]),
            format!("{{\"del\\u0074a_mm\":[600,0,0],{}", &m[1..]),
            format!("{m} null"),
            r#"["tomoai.intent/1","move","single_selected_body","world",[600,0,0]]"#.into(),
            " ".repeat(MAX_EDIT_BYTES + 1),
        ] {
            assert!(parse_edit_intent(&raw).is_err());
        }
        let mut a = ArrayIntent::new([600., 0., 0.], 2);
        a.operation = "move".into();
        assert!(serde_json::to_string(&EditIntent::Array(a)).is_err());
    }
}
