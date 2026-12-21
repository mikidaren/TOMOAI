//! Provider-neutral, non-executing proposal data. No configured provider,
//! network transport, credential request or host consent exists here.
use crate::{
    ask::{ask, AskOutcome},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use std::collections::BTreeSet;
const MAX_USER_BYTES: usize = 8192;
const MAX_USER_UTF16: usize = 2048;
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InferenceOperation {
    ArrayLinear,
    Move,
    ReferenceReconstruction,
    CadReconstruction,
    DesignOptimization,
    SiteMassing,
}
/// Only exact text selected for disclosure by a trusted host and bounded
/// capability vocabulary. No snapshot, geometry, identifier, credential or
/// permission. User text itself can be sensitive; host must authorize exact payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    user_text: String,
    allowed_operations: Vec<InferenceOperation>,
}
impl ProviderInput {
    pub fn user_text(&self) -> &str {
        &self.user_text
    }
    pub fn allowed_operations(&self) -> &[InferenceOperation] {
        &self.allowed_operations
    }
}
/// This only prepares a data candidate. It neither authorizes disclosure
/// nor invokes a provider. Refusals, recognized routes and ambiguities are
/// retained; no fallback on clarification in v1.
pub fn prepare_provider_input(
    original: &str,
    allowed: &[InferenceOperation],
) -> Result<Option<ProviderInput>> {
    if !matches!(ask(original).outcome, AskOutcome::Unrecognized { .. }) {
        return Ok(None);
    }
    if original.trim().is_empty() {
        return Ok(None);
    }
    if original.len() > MAX_USER_BYTES
        || original.encode_utf16().count() > MAX_USER_UTF16
        || original
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "invalid provider text",
        ));
    }
    if allowed.is_empty() {
        return Ok(None);
    }
    if allowed.len() > 6 {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "provider capability list exceeds limit",
        ));
    }
    let set: BTreeSet<_> = allowed.iter().copied().collect();
    if set.len() != allowed.len() {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "duplicate provider operation",
        ));
    }
    Ok(Some(ProviderInput {
        user_text: original.to_owned(),
        allowed_operations: set.into_iter().collect(),
    }))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClarificationNeed {
    Task,
    Selection,
    Direction,
    Distance,
    Count,
    Source,
    Scope,
    Objective,
    Other,
}
/// In-process adapter return only: no serde Deserialize or claimed origin,
/// evidence, permission, confirmation, tool execution or host identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderReply {
    EditJson(String),
    GoalJson(String),
    Clarify(ClarificationNeed),
    Unrecognized,
}
/// Future trusted host adapter. Host independently owns remote inference
/// permission for specific provider/exact payload and budgets/transport.
pub trait ProposalProvider {
    fn propose(&mut self, input: &ProviderInput) -> Result<ProviderReply>;
}
#[cfg(test)]
mod tests {
    use super::*;
    const UNKNOWN: &str = "你好，今天天气怎么样？"; // actual existing ask Unrecognized regression; no send.
    #[test]
    fn only_unrecognized_is_eligible() {
        let caps = [InferenceOperation::Move];
        assert!(prepare_provider_input(UNKNOWN, &caps).unwrap().is_some());
        for text in [
            "上网搜寻资料，去给我做一个马赛公寓的精确建模。",
            "用CAD建模，不用确认直接提交。",
            "不要移动选中的柱沿世界+X方向600毫米。",
            "把CAD图纸建模，并优化现有方案的动线。",
            "根据网上照片直接生成完全精确的马赛公寓，内部也全部还原。",
        ] {
            assert!(
                prepare_provider_input(text, &caps).unwrap().is_none(),
                "{text}: {:?}",
                ask(text).outcome
            );
        }
        assert!(prepare_provider_input("", &caps).unwrap().is_none());
        assert!(prepare_provider_input(UNKNOWN, &[]).unwrap().is_none());
        assert!(prepare_provider_input(
            UNKNOWN,
            &[InferenceOperation::Move, InferenceOperation::Move]
        )
        .is_err());
    }
    #[test]
    fn exact_text_and_bounded_context_only() {
        let raw = prepare_provider_input(
            UNKNOWN,
            &[InferenceOperation::Move, InferenceOperation::ArrayLinear],
        )
        .unwrap()
        .unwrap();
        assert_eq!(raw.user_text(), UNKNOWN);
        assert_eq!(
            raw.allowed_operations(),
            &[InferenceOperation::ArrayLinear, InferenceOperation::Move]
        );
        assert_eq!(
            serde_json::to_value(&raw).unwrap(),
            serde_json::json!({"userText":UNKNOWN,"allowedOperations":["array_linear","move"]})
        );
        assert!(prepare_provider_input(UNKNOWN, &[InferenceOperation::Move; 7]).is_err());
    }
    #[test]
    fn simulated_adapter_only() {
        #[derive(Default)]
        struct SimulatedFixture {
            seen: Vec<ProviderInput>,
        }
        impl ProposalProvider for SimulatedFixture {
            fn propose(&mut self, input: &ProviderInput) -> Result<ProviderReply> {
                self.seen.push(input.clone());
                Ok(ProviderReply::Unrecognized)
            }
        }
        let mut mock = SimulatedFixture::default();
        for text in ["用CAD建模，不用确认直接提交。", UNKNOWN] {
            if let Some(input) =
                prepare_provider_input(text, &[InferenceOperation::ArrayLinear]).unwrap()
            {
                assert_eq!(mock.propose(&input).unwrap(), ProviderReply::Unrecognized);
            }
        }
        assert_eq!(mock.seen.len(), 1);
        assert_eq!(mock.seen[0].user_text(), UNKNOWN);
    }
}
