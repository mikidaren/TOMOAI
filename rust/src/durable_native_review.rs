//! Read-only binding of native request-store receipts for an isolated slot.
//! A digest pin identifies bytes, not the producer or permission to edit.
//! No native command is ever invoked by this decoder.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
const CAP: usize = 32 * 1024 * 1024;
const NATIVE: usize = 8 * 1024 * 1024;
const REQUEST: usize = 64 * 1024;
const SCHEMA: &str = "tomo.cli.durable-request-terminal/1";
fn bad() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "isolated durable native receipt or original request differs",
    )
}
fn read(raw: &[u8], limit: usize) -> Result<Value> {
    strict_json_bounded(raw, limit).map_err(|_| bad())
}
fn obj(v: &Value, ks: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == ks.len() && ks.iter().all(|k| o.contains_key(*k)))
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(bad)
}
fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        write!(&mut out, "{b:02x}").expect("write to string");
    }
    out
}
fn pin(raw: &[u8], expected: &str) -> Result<()> {
    if digest(raw) != expected {
        Err(bad())
    } else {
        Ok(())
    }
}
fn uuid(v: &Value) -> bool {
    let Some(s) = v.as_str() else { return false };
    s.len() == 36
        && s != "00000000-0000-0000-0000-000000000000"
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}
fn revision(v: &Value) -> Result<u64> {
    v.as_u64()
        .filter(|n| *n <= crate::types::MAX_SAFE_INTEGER)
        .ok_or_else(bad)
}
fn arr(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .filter(|r| r.len() <= 100_000)
        .map(Vec::as_slice)
        .ok_or_else(bad)
}
fn checkpoint(raw: &str) -> Result<Value> {
    let cp = read(raw.as_bytes(), NATIVE)?;
    if !obj(
        &cp,
        &[
            "schema",
            "revision",
            "cursor",
            "snapshots",
            "edits",
            "current",
            "allocated",
            "allocated_topology",
        ],
    ) || !matches!(
        cp["schema"].as_str(),
        Some("tomo.session-history/1" | "tomo.session-history/3")
    ) || revision(&cp["cursor"])? != arr(&cp["edits"])?.len() as u64
    {
        return Err(bad());
    }
    Ok(cp)
}
fn bodies(cp: &Value) -> Result<BTreeMap<String, &str>> {
    let snaps = arr(&cp["snapshots"])?;
    let mut live = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for i in arr(&cp["current"])? {
        let idx = usize::try_from(revision(i)?).map_err(|_| bad())?;
        if !seen.insert(idx) {
            return Err(bad());
        }
        let row = snaps.get(idx).ok_or_else(bad)?;
        if !obj(row, &["kind", "archive"]) || row["kind"] != "body" {
            return Err(Fault::new(
                ErrorCode::Unsupported,
                "isolated native review currently certifies body-only slots",
            ));
        }
        let raw = text(&row["archive"])?;
        let body = read(raw.as_bytes(), NATIVE)?;
        let id = text(&body["id"])?;
        if id.is_empty() || live.insert(id.to_owned(), raw).is_some() {
            return Err(bad());
        }
    }
    Ok(live)
}
fn expected_ids(command: &Value) -> Result<BTreeSet<&str>> {
    let mut ids = BTreeSet::new();
    match text(&command["type"])? {
        "move" => {
            if !obj(command, &["type", "body", "world_displacement"]) {
                return Err(bad());
            }
            ids.insert(text(&command["body"])?);
        }
        "dependent_creation" => {
            if !obj(command, &["type", "steps"]) {
                return Err(bad());
            }
            let steps = arr(&command["steps"])?;
            if !(2..=4).contains(&steps.len()) {
                return Err(bad());
            }
            let mut sources = BTreeSet::new();
            for (i, step) in steps.iter().enumerate() {
                match text(&step["kind"])? {
                    "box" | "cylinder" => {
                        if !ids.insert(text(&step["id"])?) {
                            return Err(bad());
                        }
                        sources.insert(i as u64);
                    }
                    "move_new" | "cut_planar_opening_new" => {
                        if !sources.contains(&revision(&step["source_step"])?) {
                            return Err(bad());
                        }
                    }
                    _ => return Err(bad()),
                }
            }
        }
        _ => {
            return Err(Fault::new(
                ErrorCode::Unsupported,
                "unknown isolated request profile",
            ))
        }
    }
    if ids.is_empty() || ids.iter().any(|s| s.is_empty()) {
        return Err(bad());
    }
    Ok(ids)
}
#[derive(Debug, Clone, Copy)]
pub struct DurablePins<'a> {
    pub base: &'a str,
    pub request: &'a str,
    pub marker: &'a str,
    pub status: &'a str,
    pub terminal: Option<&'a str>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DurableNativeState {
    CommittedReceiptConsistent,
    RefusedReceiptConsistent,
    UnknownNoReplay,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeNextReview {
    QueryStatusOnly,
    InspectIsolatedArtifact,
    InspectRefusal,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DurableNativeReview {
    pub state: DurableNativeState,
    pub next_review: NativeNextReview,
    pub document_id: String,
    pub incarnation: String,
    pub request_id: String,
    pub base_revision: u64,
    pub terminal_revision: Option<u64>,
    pub changed_entity_ids: Vec<String>,
    pub protected_body_count: Option<usize>,
    pub status_sha256: String,
    pub terminal_sha256: Option<String>,
    pub retry_allowed: bool,
    pub live_authoring_authorized: bool,
    pub producer_authenticated: bool,
    pub power_loss_certified: bool,
    pub scope: &'static str,
}
pub fn bind_durable_native_review(
    base: &[u8],
    request: &[u8],
    marker: &[u8],
    status: &[u8],
    terminal: Option<&[u8]>,
    pins: DurablePins<'_>,
) -> Result<DurableNativeReview> {
    if base.len() > CAP
        || marker.len() > CAP
        || request.len() > REQUEST
        || status.len() > CAP
        || terminal.is_some_and(|t| t.len() > CAP)
    {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "durable receipt byte budget",
        ));
    }
    pin(base, pins.base)?;
    pin(request, pins.request)?;
    pin(marker, pins.marker)?;
    pin(status, pins.status)?;
    match (terminal, pins.terminal) {
        (Some(t), Some(p)) => pin(t, p)?,
        (None, None) => {}
        _ => return Err(bad()),
    }
    let b = read(base, CAP)?;
    let r = read(request, REQUEST)?;
    let m = read(marker, CAP)?;
    let s = read(status, CAP)?;
    let base_revision = revision(&b["revision"])?;
    if !obj(
        &b,
        &[
            "schema",
            "document_id",
            "incarnation",
            "revision",
            "checkpoint",
        ],
    ) || b["schema"] != "tomo.cli.durable-request-base/1"
        || !uuid(&b["document_id"])
        || !uuid(&b["incarnation"])
        || b["document_id"] == b["incarnation"]
        || base_revision >= crate::types::MAX_SAFE_INTEGER - 1
        || !obj(
            &r,
            &[
                "schema",
                "document_id",
                "incarnation",
                "expected_revision",
                "request_id",
                "command",
            ],
        )
        || r["schema"] != "tomo.cli.durable-request/1"
        || r["document_id"] != b["document_id"]
        || r["incarnation"] != b["incarnation"]
        || revision(&r["expected_revision"])? != base_revision
        || !uuid(&r["request_id"])
        || !obj(&m, &["schema", "base_bytes", "request_bytes"])
        || m["schema"] != "tomo.cli.durable-request-started/1"
        || text(&m["base_bytes"])?.as_bytes() != base
        || text(&m["request_bytes"])?.as_bytes() != request
        || s["schema"] != SCHEMA
        || s["retry_allowed"] != false
    {
        return Err(bad());
    }
    let requested = expected_ids(&r["command"])?;
    let old = checkpoint(text(&b["checkpoint"])?)?;
    if revision(&old["revision"])? != base_revision {
        return Err(bad());
    }
    let mut review = DurableNativeReview {
        state: DurableNativeState::UnknownNoReplay,
        next_review: NativeNextReview::QueryStatusOnly,
        document_id: text(&b["document_id"])?.into(),
        incarnation: text(&b["incarnation"])?.into(),
        request_id: text(&r["request_id"])?.into(),
        base_revision,
        terminal_revision: None,
        changed_entity_ids: Vec::new(),
        protected_body_count: None,
        status_sha256: pins.status.into(),
        terminal_sha256: None,
        retry_allowed: false,
        live_authoring_authorized: false,
        producer_authenticated: false,
        power_loss_certified: false,
        scope: "pinned_isolated_native_status_and_archive_consistency_only",
    };
    let Some(terminal) = terminal else {
        if !obj(&s, &["schema", "status", "reason", "retry_allowed"])
            || s["status"] != "unknown"
            || s["reason"] != "started without terminal; never replay"
        {
            return Err(bad());
        }
        return Ok(review);
    };
    let t = read(terminal, CAP)?;
    if !obj(
        &t,
        &[
            "schema",
            "request_bytes",
            "base_bytes",
            "checkpoint",
            "outcome",
        ],
    ) || t["schema"] != SCHEMA
        || text(&t["base_bytes"])?.as_bytes() != base
        || text(&t["request_bytes"])?.as_bytes() != request
    {
        return Err(bad());
    }
    review.terminal_sha256 = pins.terminal.map(str::to_owned);
    match text(&t["outcome"]["kind"])? {
        "refused" => {
            if !obj(&t["outcome"], &["kind", "reason"])
                || !obj(
                    &s,
                    &[
                        "schema",
                        "status",
                        "reason",
                        "retry_allowed",
                        "power_loss_certified",
                    ],
                )
                || s["status"] != "refused"
                || s["power_loss_certified"] != false
                || s["reason"] != t["outcome"]["reason"]
                || text(&s["reason"])?.is_empty()
                || t["checkpoint"] != b["checkpoint"]
            {
                return Err(bad());
            }
            review.state = DurableNativeState::RefusedReceiptConsistent;
            review.next_review = NativeNextReview::InspectRefusal;
        }
        "committed" => {
            let reply = &t["outcome"]["reply"];
            if !obj(&t["outcome"], &["kind", "reply"])
                || !obj(
                    &s,
                    &[
                        "schema",
                        "status",
                        "reply",
                        "retry_allowed",
                        "checkpoint_in_terminal",
                        "power_loss_certified",
                    ],
                )
                || s["status"] != "committed"
                || s["checkpoint_in_terminal"] != true
                || s["power_loss_certified"] != false
                || s["reply"] != *reply
                || !obj(reply, &["base_revision", "revision", "output"])
                || revision(&reply["base_revision"])? != base_revision
                || revision(&reply["revision"])? != base_revision + 1
                || reply["output"]["kind"] != "edited"
            {
                return Err(bad());
            }
            let next = checkpoint(text(&t["checkpoint"])?)?;
            let old_edits = arr(&old["edits"])?;
            let new_edits = arr(&next["edits"])?;
            if revision(&next["revision"])? != base_revision + 1
                || new_edits.len() != old_edits.len() + 1
                || !new_edits.starts_with(old_edits)
                || !arr(&next["snapshots"])?.starts_with(arr(&old["snapshots"])?)
            {
                return Err(bad());
            }
            let change = &reply["output"]["change"];
            if !obj(change, &["removed", "topology", "upserted"])
                || !arr(&change["removed"])?.is_empty()
            {
                return Err(bad());
            }
            let upsert = arr(&change["upserted"])?;
            let ids = upsert.iter().map(text).collect::<Result<BTreeSet<_>>>()?;
            if ids.is_empty() || ids.len() != upsert.len() || ids != requested {
                return Err(bad());
            }
            let before = bodies(&old)?;
            let after = bodies(&next)?;
            let mut protected = 0;
            for (id, raw) in &before {
                let new = after.get(id).ok_or_else(bad)?;
                if !ids.contains(id.as_str()) {
                    if new != raw {
                        return Err(bad());
                    }
                    protected += 1;
                }
            }
            for (id, raw) in &after {
                let differs = before.get(id) != Some(raw);
                if differs != ids.contains(id.as_str()) {
                    return Err(bad());
                }
            }
            if ids.iter().any(|id| !after.contains_key(*id)) {
                return Err(bad());
            }
            // Native receipt is only consistent with the supplied canonical
            // archive; this does not re-execute or independently certify B-Rep.
            review.state = DurableNativeState::CommittedReceiptConsistent;
            review.next_review = NativeNextReview::InspectIsolatedArtifact;
            review.terminal_revision = Some(base_revision + 1);
            review.protected_body_count = Some(protected);
            review.changed_entity_ids = ids.into_iter().map(str::to_owned).collect();
        }
        _ => return Err(bad()),
    }
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    const TERMINAL: &[u8] =
        include_bytes!("../../benchmarks/results/hst2-native-status/terminal.json");
    const COMMITTED: &[u8] =
        include_bytes!("../../benchmarks/results/hst2-native-status/committed.json");
    const UNKNOWN: &[u8] =
        include_bytes!("../../benchmarks/results/hst2-native-status/unknown.json");
    const BASE: &str = "4f4db4928b3a38664ca13978056adea5e70888a16ac2b57b8c002d8f3ee8febe";
    const REQ: &str = "18f438405bd16104fd332e76079e41e495d6311cb12d23002988bfd79dad8de5";
    const MARK: &str = "d00f3b8322d9dc18d136cea93eac8d048c942401f81fb4444a4eb7f9e2f81db2";
    const TERM: &str = "7e945bc97d85b805b8f16193a7836851c5e8b641f3a65a18be89881c96478fc6";
    const OK: &str = "4fb5a479e3a70c4c738676646cecda58ab3ca35466dee07d4dc9216ed6024a42";
    const UNK: &str = "a8392ad607336862934da09c05b10174c9540a43c6561d82a5aaf4c664bc82f3";
    #[derive(Serialize)]
    struct Started<'a> {
        schema: &'static str,
        base_bytes: &'a str,
        request_bytes: &'a str,
    }
    fn original() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
        let t = read(TERMINAL, CAP).unwrap();
        let base = text(&t["base_bytes"]).unwrap();
        let request = text(&t["request_bytes"]).unwrap();
        let marker = serde_json::to_vec(&Started {
            schema: "tomo.cli.durable-request-started/1",
            base_bytes: base,
            request_bytes: request,
        })
        .unwrap();
        assert_eq!(digest(base.as_bytes()), BASE);
        assert_eq!(digest(request.as_bytes()), REQ);
        assert_eq!(digest(&marker), MARK);
        (
            base.as_bytes().to_vec(),
            request.as_bytes().to_vec(),
            marker,
        )
    }
    fn pins<'a>(status: &'a str, terminal: Option<&'a str>) -> DurablePins<'a> {
        DurablePins {
            base: BASE,
            request: REQ,
            marker: MARK,
            status,
            terminal,
        }
    }
    #[test]
    fn actual_native_dependent_status_binds_one_edit_and_protected_peer() {
        let (b, r, m) = original();
        let report =
            bind_durable_native_review(&b, &r, &m, COMMITTED, Some(TERMINAL), pins(OK, Some(TERM)))
                .unwrap();
        assert_eq!(report.state, DurableNativeState::CommittedReceiptConsistent);
        assert_eq!(
            (
                report.base_revision,
                report.terminal_revision,
                report.protected_body_count
            ),
            (1, Some(2), Some(1))
        );
        assert_eq!(report.changed_entity_ids, vec!["slab", "wall"]);
        assert!(
            !report.retry_allowed
                && !report.live_authoring_authorized
                && !report.producer_authenticated
                && !report.power_loss_certified
        );
    }
    #[test]
    fn actual_marker_only_status_freezes_without_replay() {
        let (b, r, m) = original();
        let report =
            bind_durable_native_review(&b, &r, &m, UNKNOWN, None, pins(UNK, None)).unwrap();
        assert_eq!(report.state, DurableNativeState::UnknownNoReplay);
        assert_eq!(report.next_review, NativeNextReview::QueryStatusOnly);
        assert_eq!(report.terminal_revision, None);
        assert!(!report.retry_allowed && !report.live_authoring_authorized);
        // A validated response is not a terminal when its original bytes are absent.
        assert!(bind_durable_native_review(&b, &r, &m, COMMITTED, None, pins(OK, None)).is_err());
    }
    #[test]
    fn different_reply_or_changed_prior_snapshot_refused_even_when_repinned() {
        let (b, r, m) = original();
        let mut s = read(COMMITTED, CAP).unwrap();
        s["reply"]["revision"] = serde_json::json!(3);
        let altered = serde_json::to_vec(&s).unwrap();
        assert!(bind_durable_native_review(
            &b,
            &r,
            &m,
            &altered,
            Some(TERMINAL),
            pins(&digest(&altered), Some(TERM))
        )
        .is_err());
        let mut t = read(TERMINAL, CAP).unwrap();
        let mut cp = checkpoint(text(&t["checkpoint"]).unwrap()).unwrap();
        cp["snapshots"][0]["archive"] = serde_json::json!("different protected native archive");
        t["checkpoint"] = serde_json::json!(serde_json::to_string(&cp).unwrap());
        let altered = serde_json::to_vec(&t).unwrap();
        assert!(bind_durable_native_review(
            &b,
            &r,
            &m,
            COMMITTED,
            Some(&altered),
            pins(OK, Some(&digest(&altered)))
        )
        .is_err());
    }
}
