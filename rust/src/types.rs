//! Shared, versioned TOMOAI wire data. Geometry and object IDs remain host-owned.
use serde::{Deserialize, Serialize};

pub const INTENT_SCHEMA: &str = "tomoai.intent/1";
pub const PILOT_MAX_NEW: u64 = 256;
pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;
pub type Vec3 = [f64; 3];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArrayIntent {
    pub schema: String,
    pub operation: String,
    pub source: String,
    pub frame: String,
    pub step_mm: Vec3,
    pub total_including_source: u64,
}
impl ArrayIntent {
    pub fn new(step_mm: Vec3, total_including_source: u64) -> Self {
        Self {
            schema: INTENT_SCHEMA.into(),
            operation: "array_linear".into(),
            source: "single_selected_body".into(),
            frame: "world".into(),
            step_mm,
            total_including_source,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidIntent,
    Unsupported,
    LimitExceeded,
    SelectionRequired,
    SelectionLocked,
    IncompatibleHost,
    WriteNotAuthorized,
    Stale,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    pub code: ErrorCode,
    pub message: String,
}
impl Fault {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}
pub type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub protocol_major: u64,
    pub host_version: String,
    pub operations: Vec<String>,
    pub max_new: u64,
    pub preview: bool,
    pub undo: bool,
    pub write_authorized: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub session: String,
    pub document: String,
    pub revision: u64,
    pub selection_version: u64,
    pub plane_version: u64,
    pub selection_count: u64,
    pub selection_editable: bool,
    pub selection_exact: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocalPlan {
    Proposal {
        intent: ArrayIntent,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Clarify {
        fields: Vec<String>,
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Unrecognized {
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Refuse {
        code: ErrorCode,
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArraySummary {
    pub new_count: u64,
    pub step_m: Vec3,
    pub last_offset_m: Vec3,
}
