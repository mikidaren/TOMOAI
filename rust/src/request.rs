//! Offline request carrier. Caller-declared context is not a live host attestation.
use crate::{
    feedback::describe_array, planner::plan, semantics::check_intent_against_context, types::*,
};
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;

pub const MAX_INPUT_BYTES: usize = 65_536;
const MAX_DEPTH: usize = 16;

struct StrictValue(usize);
impl<'de> DeserializeSeed<'de> for StrictValue {
    type Value = Value;
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for StrictValue {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "bounded JSON without duplicate keys")
    }
    fn visit_bool<E: de::Error>(self, x: bool) -> std::result::Result<Value, E> {
        Ok(x.into())
    }
    fn visit_i64<E: de::Error>(self, x: i64) -> std::result::Result<Value, E> {
        Ok(x.into())
    }
    fn visit_u64<E: de::Error>(self, x: u64) -> std::result::Result<Value, E> {
        Ok(x.into())
    }
    fn visit_f64<E: de::Error>(self, x: f64) -> std::result::Result<Value, E> {
        serde_json::Number::from_f64(x)
            .map(Value::Number)
            .ok_or_else(|| E::custom("non-finite number"))
    }
    fn visit_str<E: de::Error>(self, x: &str) -> std::result::Result<Value, E> {
        Ok(x.into())
    }
    fn visit_string<E: de::Error>(self, x: String) -> std::result::Result<Value, E> {
        Ok(x.into())
    }
    fn visit_unit<E: de::Error>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> std::result::Result<Value, A::Error> {
        if self.0 >= MAX_DEPTH {
            return Err(de::Error::custom("depth budget"));
        }
        let mut out = Vec::new();
        while let Some(x) = a.next_element_seed(StrictValue(self.0 + 1))? {
            out.push(x);
        }
        Ok(Value::Array(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> std::result::Result<Value, A::Error> {
        if self.0 >= MAX_DEPTH {
            return Err(de::Error::custom("depth budget"));
        }
        let mut out = Map::new();
        while let Some(key) = a.next_key::<String>()? {
            if out.contains_key(&key) {
                return Err(de::Error::custom("duplicate key"));
            }
            let value = a.next_value_seed(StrictValue(self.0 + 1))?;
            out.insert(key, value);
        }
        Ok(Value::Object(out))
    }
}
pub fn strict_json(bytes: &[u8]) -> std::result::Result<Value, serde_json::Error> {
    let mut d = serde_json::Deserializer::from_slice(bytes);
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(de::Error::custom("byte budget"));
    }
    let value = StrictValue(0).deserialize(&mut d)?;
    d.end()?;
    Ok(value)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanRequest {
    input: String,
    capability: Capability,
    snapshot: Snapshot,
}
#[derive(Debug, Serialize)]
pub struct Envelope {
    pub plan: LocalPlan,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<crate::feedback::ArrayPreview>,
}

pub fn refuse(code: ErrorCode, message: impl Into<String>) -> Envelope {
    Envelope {
        plan: LocalPlan::Refuse {
            code,
            message: message.into(),
            model_calls: 0,
        },
        preview: None,
    }
}
pub fn bad_request() -> Envelope {
    refuse(ErrorCode::InvalidIntent, "请输入一条不超过 64 KiB 的严格 UTF-8 JSON 请求，包含 input、capability 和 snapshot，且无重复或未知字段。")
}
fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.len() == keys.len() && keys.iter().all(|key| map.contains_key(*key)))
}

fn parse_plan_request(value: Value) -> Option<PlanRequest> {
    if !exact_keys(
        &value["capability"],
        &[
            "protocolMajor",
            "hostVersion",
            "operations",
            "maxNew",
            "preview",
            "undo",
            "writeAuthorized",
        ],
    ) || !exact_keys(
        &value["snapshot"],
        &[
            "session",
            "document",
            "revision",
            "selectionVersion",
            "planeVersion",
            "selectionCount",
            "selectionEditable",
            "selectionExact",
        ],
    ) {
        return None;
    }
    serde_json::from_value::<PlanRequest>(value).ok()
}

pub fn run_request(value: Value) -> (Envelope, i32) {
    let Some(request) = parse_plan_request(value) else {
        return (bad_request(), 2);
    };
    let proposed = plan(&request.input);
    if let LocalPlan::Proposal { ref intent, .. } = proposed {
        match check_intent_against_context(intent, &request.capability, &request.snapshot) {
            Ok(summary) => match describe_array(intent, &summary) {
                Ok(preview) => (
                    Envelope {
                        plan: proposed,
                        preview: Some(preview),
                    },
                    0,
                ),
                Err(f) => (refuse(f.code, f.message), 1),
            },
            Err(f) => (refuse(f.code, f.message), 0),
        }
    } else {
        (
            Envelope {
                plan: proposed,
                preview: None,
            },
            0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_duplicates_and_escapes() {
        for s in [
            r#"{"a":1,"a":2}"#,
            r#"{"x":{"a":1,"\u0061":2}}"#,
            r#"{"a":1}{}"#,
        ] {
            assert!(strict_json(s.as_bytes()).is_err(), "{s}");
        }
        assert_eq!(
            strict_json(br#"{"a":[1,true,null,"x"]}"#).unwrap()["a"][0],
            1
        );
    }
    #[test]
    fn budgets_and_invalid_utf8() {
        assert!(strict_json(&[0xff]).is_err());
        assert!(strict_json(&vec![b' '; MAX_INPUT_BYTES + 1]).is_err());
        let deep = format!("{}0{}", "[".repeat(17), "]".repeat(17));
        assert!(strict_json(deep.as_bytes()).is_err());
    }
}

/// Goal intake is separate from an editable intent and accepts no host fields.
pub fn run_goal_request(value: Value) -> (crate::goal_planner::GoalPlan, i32) {
    if exact_keys(&value, &["input"]) {
        if let Some(text) = value["input"].as_str() {
            return (crate::goal_planner::plan_goal(text), 0);
        }
    }
    (bad_goal_request(), 2)
}
pub fn bad_goal_request() -> crate::goal_planner::GoalPlan {
    crate::goal_planner::GoalPlan::Refuse {
        code: ErrorCode::InvalidIntent,
        message: "目标入口只接受严格 JSON {input: string}，不接受授权、工程、工具或直接写入字段。"
            .into(),
        model_calls: 0,
    }
}

/// Separate C4 move proposal carrier, with the same caller-declared host context.
/// Does not claim an actual updated object or measured renderer effect.
#[derive(Debug, Serialize)]
pub struct MoveEnvelope {
    pub plan: crate::move_planner::MovePlan,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<crate::move_semantics::MoveSummary>,
}
pub fn bad_move_request() -> MoveEnvelope {
    MoveEnvelope {
        plan: crate::move_planner::MovePlan::Refuse {
            code: ErrorCode::InvalidIntent,
            message: "移动入口须提供严格 input、capability、snapshot。".into(),
            model_calls: 0,
        },
        preview: None,
    }
}
pub fn run_move_request(value: Value) -> (MoveEnvelope, i32) {
    let Some(request) = parse_plan_request(value) else {
        return (bad_move_request(), 2);
    };
    let plan = crate::move_planner::plan_move(&request.input);
    if let crate::move_planner::MovePlan::Proposal { ref intent, .. } = plan {
        match crate::move_semantics::check_move_against_context(
            intent,
            &request.capability,
            &request.snapshot,
        ) {
            Ok(preview) => (
                MoveEnvelope {
                    plan,
                    preview: Some(preview),
                },
                0,
            ),
            Err(f) => (
                MoveEnvelope {
                    plan: crate::move_planner::MovePlan::Refuse {
                        code: f.code,
                        message: f.message,
                        model_calls: 0,
                    },
                    preview: None,
                },
                0,
            ),
        }
    } else {
        (
            MoveEnvelope {
                plan,
                preview: None,
            },
            0,
        )
    }
}
