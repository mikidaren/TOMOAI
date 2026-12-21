//! Host-owned, read-only embedding adapter. No model, network, file IO,
//! geometry host execution or write capability.
use crate::{
    ask::{ask, AskOutcome, AskResponse},
    cad_diagnostic::CadDiagnosticEvidence,
    cad_height_decision::CadHeightInput,
    cad_reference::CadReferenceSelection,
    cad_user_review::{review_cad_for_user, CadReviewCard},
    goal::GoalKind,
    osm_site_review::{review_osm_site, OsmSiteReview},
    source_receipt::{validate_source_receipt, SourceReceipt},
    types::{ErrorCode, Fault, Result, Snapshot, MAX_SAFE_INTEGER},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
const CAD_MAX: usize = 32 * 1024 * 1024;
const OSM_MAX: usize = 2 * 1024 * 1024;
pub enum ReviewSource<'a> {
    Cad {
        report: &'a [u8],
        evidence: &'a CadDiagnosticEvidence<'a>,
        selections: &'a [CadReferenceSelection],
        height: &'a CadHeightInput,
    },
    Osm {
        bytes: &'a [u8],
        receipt: &'a SourceReceipt,
        selected_way_ids: &'a [&'a str],
    },
}
#[derive(Clone, PartialEq, Eq)]
enum StampPayload {
    Cad {
        report: [u8; 32],
        source: [u8; 32],
        keys: Vec<CadReferenceSelection>,
    },
    Osm {
        bytes: [u8; 32],
        receipt: [u8; 32],
        keys: Vec<String>,
    },
}
/// Opaque process-local display binding, not an authorization or a token to
/// accept from a UI, file, model or network. Not serializable/deserializable.
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewStamp {
    snapshot: Snapshot,
    payload: StampPayload,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum HostReviewCard {
    Cad(CadReviewCard),
    Osm(Box<OsmSiteReview>),
    Blocked(Fault),
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostReadonlyReview {
    pub ask: AskResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<HostReviewCard>,
}
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn limit(s: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
fn snapshot_ok(s: &Snapshot) -> bool {
    [&s.session, &s.document].into_iter().all(|x| {
        !x.is_empty() && x.len() <= 256 && x.trim() == x && !x.chars().any(char::is_control)
    }) && [
        s.revision,
        s.selection_version,
        s.plane_version,
        s.selection_count,
    ]
    .into_iter()
    .all(|n| n <= MAX_SAFE_INTEGER)
}
fn hash(bytes: &[u8]) -> [u8; 32] {
    let mut h = [0; 32];
    h.copy_from_slice(&Sha256::digest(bytes));
    h
}
fn hex_matches(declared: Option<&str>, expected: &[u8; 32]) -> bool {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    declared.is_some_and(|s| {
        s.len() == 64
            && s.as_bytes()
                .chunks_exact(2)
                .zip(expected)
                .all(|(p, b)| p[0] == HEX[(b >> 4) as usize] && p[1] == HEX[(b & 15) as usize])
    })
}
/// Capture from a consistent host-owned display snapshot. No capability,
/// permission, geometry validity or publisher authenticity is inferred.
/// The CAD height answer is intentionally not part of the source selection.
pub fn capture_review_stamp(snapshot: &Snapshot, source: &ReviewSource<'_>) -> Result<ReviewStamp> {
    if !snapshot_ok(snapshot) {
        return Err(bad("宿主审阅快照无效"));
    }
    let payload = match source {
        ReviewSource::Cad {
            report,
            evidence,
            selections,
            ..
        } => {
            if report.len() > CAD_MAX || selections.len() > 4 {
                return Err(limit("审阅 CAD 超出限额"));
            }
            if selections.len() != 4 || report.is_empty() {
                return Err(bad("审阅 CAD 需要实际报告和四条明确来源线"));
            }
            let original = evidence
                .source_bytes
                .ok_or_else(|| bad("缺少原始 CAD 字节"))?;
            if original.len() > CAD_MAX {
                return Err(limit("原始 CAD 超出限额"));
            }
            if original.is_empty() {
                return Err(bad("原始 CAD 字节为空"));
            }
            let rh = hash(report);
            let sh = hash(original);
            if !hex_matches(evidence.report_sha256, &rh)
                || !hex_matches(evidence.source_sha256, &sh)
            {
                return Err(bad("CAD 原件或报告摘要不匹配"));
            }
            StampPayload::Cad {
                report: rh,
                source: sh,
                keys: selections.to_vec(),
            }
        }
        ReviewSource::Osm {
            bytes,
            receipt,
            selected_way_ids,
        } => {
            if bytes.len() > OSM_MAX
                || selected_way_ids.len() > 32
                || selected_way_ids.iter().any(|s| s.len() > 19)
            {
                return Err(limit("审阅 OSM 超出限额"));
            }
            if bytes.is_empty() || selected_way_ids.is_empty() {
                return Err(bad("审阅 OSM 需要实际数据和明确 way 选择"));
            }
            validate_source_receipt(receipt)?;
            let identity = serde_json::to_vec(receipt).map_err(|_| bad("OSM 来源收据无法编码"))?;
            StampPayload::Osm {
                bytes: hash(bytes),
                receipt: hash(&identity),
                keys: selected_way_ids.iter().map(|id| (*id).to_owned()).collect(),
            }
        }
    };
    Ok(ReviewStamp {
        snapshot: snapshot.clone(),
        payload,
    })
}
/// Preserve `ask` exactly. Only matching local goal routes may read the
/// attached source. The host must keep displayed/current states coherent;
/// a caller reasserting a stale snapshot cannot be detected by this pure API.
pub fn review_for_host(
    input: &str,
    current: &Snapshot,
    displayed: Option<&ReviewStamp>,
    source: Option<&ReviewSource<'_>>,
) -> HostReadonlyReview {
    let ask = ask(input);
    let mut out = HostReadonlyReview { ask, review: None };
    let Some(source) = source else { return out };
    let expected = match source {
        ReviewSource::Cad { .. } => GoalKind::CadReconstruction,
        ReviewSource::Osm { .. } => GoalKind::SiteMassing,
    };
    if !matches!(&out.ask.outcome,AskOutcome::GoalIntake{goal,..} if goal.goal_kind==expected) {
        return out;
    }
    let stale = || {
        HostReviewCard::Blocked(Fault::new(
            ErrorCode::Stale,
            "审阅选择或来源已变化，请刷新后再查看。",
        ))
    };
    let Some(displayed) = displayed else {
        out.review = Some(stale());
        return out;
    };
    if &displayed.snapshot != current {
        out.review = Some(stale());
        return out;
    }
    let fresh = match capture_review_stamp(current, source) {
        Ok(s) => s,
        Err(f) => {
            out.review = Some(HostReviewCard::Blocked(f));
            return out;
        }
    };
    if displayed != &fresh {
        out.review = Some(stale());
        return out;
    }
    out.review = match source {
        ReviewSource::Cad {
            report,
            evidence,
            selections,
            height,
        } => review_cad_for_user(input, report, evidence, selections, height)
            .review
            .map(HostReviewCard::Cad),
        ReviewSource::Osm {
            bytes,
            receipt,
            selected_way_ids,
        } => Some(match review_osm_site(bytes, receipt, selected_way_ids) {
            Ok(card) => HostReviewCard::Osm(Box::new(card)),
            Err(f) => HostReviewCard::Blocked(f),
        }),
    };
    out
}
