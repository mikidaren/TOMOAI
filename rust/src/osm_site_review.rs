//! Read-only review of explicitly selected OSM building way records.
//! Raw tags and closure by node identity are not geometry or survey proof.
use crate::{
    osm_inventory::{inventory_osm, ElementKind, OsmInventory},
    source_receipt::{verify_supplied_bytes, ByteCheck, SourceReceipt},
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use std::collections::BTreeSet;
const MAX_SELECTED_WAYS: usize = 32;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OsmHeightStatus {
    /// The XML has this literal height tag. No unit or survey proof.
    ObservedHeightTag {
        raw: String,
    },
    LevelsOnly {
        raw: String,
    },
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedOsmWay {
    pub id: String,
    pub version: u32,
    pub height_status: OsmHeightStatus,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OsmClarificationField {
    MissingHeights,
    VerticalDatum,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsmClarification {
    pub field: OsmClarificationField,
    pub question: &'static str,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OsmSiteReview {
    pub source: SourceReceipt,
    pub source_byte_check: ByteCheck,
    pub inventory: OsmInventory,
    pub selected_ways: Vec<SelectedOsmWay>,
    pub unselected_way_count: usize,
    pub clarification: OsmClarification,
    pub height_inferred: bool,
    pub ground_inferred: bool,
    pub cad_geometry_generated: bool,
}
fn canonical_way_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 19
        && !s.starts_with('0')
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.parse::<i64>().is_ok_and(|n| n > 0)
}
fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn unsupported(s: &str) -> Fault {
    Fault::new(ErrorCode::Unsupported, s)
}
/// Selects records from actual supplied bytes. Declared source metadata is
/// not independently authenticated, nor are depiction rights or writes.
pub fn review_osm_site(
    bytes: &[u8],
    receipt: &SourceReceipt,
    selected_way_ids: &[&str],
) -> Result<OsmSiteReview> {
    if selected_way_ids.is_empty() {
        return Err(invalid("请明确选择至少一个 OSM 建筑 way。"));
    }
    if selected_way_ids.len() > MAX_SELECTED_WAYS {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "所选 OSM way 超出范围。",
        ));
    }
    let mut ids = BTreeSet::new();
    if selected_way_ids
        .iter()
        .any(|id| !canonical_way_id(id) || !ids.insert(*id))
    {
        return Err(invalid("所选 OSM way ID 无效或重复。"));
    }
    let source_byte_check = verify_supplied_bytes(receipt, Some(bytes))?;
    if source_byte_check != ByteCheck::ByteIdentityMatches {
        return Err(invalid("OSM 快照缺少实际字节绑定。"));
    }
    let inventory = inventory_osm(bytes)?;
    let mut selected_ways = Vec::with_capacity(selected_way_ids.len());
    for &id in selected_way_ids {
        let row = inventory
            .building_records
            .iter()
            .find(|r| r.kind == ElementKind::Way && r.id == id)
            .ok_or_else(|| unsupported("未找到所选建筑 way；不使用关系、点或其他对象代替。"))?;
        let version = row
            .version
            .filter(|&n| n > 0)
            .ok_or_else(|| unsupported("所选 way 缺少版本。"))?;
        if row.building.as_ref().is_none_or(|tag| {
            tag.trim().is_empty()
                || matches!(
                    tag.trim().to_ascii_lowercase().as_str(),
                    "no" | "false" | "0"
                )
        }) || row.building_part.is_some()
            || row.missing_direct_references != 0
            || row.closed_by_first_last_node_id != Some(true)
        {
            return Err(unsupported("所选 way 不是本审阅范围内的完整闭合建筑记录。"));
        }
        let height_status = match (&row.height, &row.levels) {
            (Some(raw), _) => OsmHeightStatus::ObservedHeightTag { raw: raw.clone() },
            (None, Some(raw)) => OsmHeightStatus::LevelsOnly { raw: raw.clone() },
            (None, None) => OsmHeightStatus::Unknown,
        };
        selected_ways.push(SelectedOsmWay {
            id: id.to_owned(),
            version,
            height_status,
        });
    }
    // An exotic/ambiguous tag is still observed evidence, but must not make
    // the UX skip the unresolved-height question just by being present.
    let missing = selected_ways.iter().any(|r| match &r.height_status {
        OsmHeightStatus::ObservedHeightTag { raw } => !has_simple_positive_height_token(raw),
        _ => true,
    });
    let clarification = if missing {
        OsmClarification {
            field: OsmClarificationField::MissingHeights,
            question: "所选建筑的高度资料不全。你想提供概念高度，还是先只保留轮廓？",
        }
    } else {
        OsmClarification {
            field: OsmClarificationField::VerticalDatum,
            question: "OSM 高度标签不提供地面高程。做概念体量时，你希望用什么作为底部基准？",
        }
    };
    let unselected_way_count = inventory
        .building_records
        .iter()
        .filter(|r| r.kind == ElementKind::Way && !ids.contains(r.id.as_str()))
        .count();
    Ok(OsmSiteReview {
        source: receipt.clone(),
        source_byte_check,
        inventory,
        selected_ways,
        unselected_way_count,
        clarification,
        height_inferred: false,
        ground_inferred: false,
        cad_geometry_generated: false,
    })
}
// Routing only, deliberately not a measurement parser or metres conversion.
fn has_simple_positive_height_token(raw: &str) -> bool {
    let s = raw.trim();
    let (a, b) = s.split_once('.').unwrap_or((s, ""));
    !a.is_empty()
        && a.bytes().all(|c| c.is_ascii_digit())
        && b.bytes().all(|c| c.is_ascii_digit())
        && (!s.contains('.') || !b.is_empty())
        && s.bytes().any(|c| matches!(c, b'1'..=b'9'))
}
