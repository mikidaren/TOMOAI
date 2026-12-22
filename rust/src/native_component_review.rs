//! Read-only review of the isolated native component-session format.
//! Native host remains responsible for all geometry, replay and writes.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
const ARCHIVE: usize = 12 * 1024 * 1024;
const STATUS: usize = 64 * 1024;
fn bad() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "native component status or archive differs",
    )
}
fn read(raw: &[u8], max: usize) -> Result<Value> {
    strict_json_bounded(raw, max).map_err(|_| bad())
}
fn digest(raw: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for b in Sha256::digest(raw) {
        write!(&mut s, "{b:02x}").expect("String write");
    }
    s
}
fn uuid(s: &str) -> bool {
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
fn handle(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= 128 && !s.chars().any(char::is_control)
}
fn rows(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .filter(|r| r.len() <= 100_000)
        .map(Vec::as_slice)
        .ok_or_else(bad)
}
fn num(v: &Value) -> Result<usize> {
    usize::try_from(v.as_u64().ok_or_else(bad)?).map_err(|_| bad())
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningRelation {
    pub relation: String,
    pub owner: String,
    pub body: String,
    pub entry_face: String,
    pub exit_face: String,
    pub entry_rim: String,
    pub exit_rim: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridCell {
    pub owner: String,
    pub body: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridRelation {
    pub relation: String,
    pub cells: Vec<GridCell>,
    pub counts: [u32; 2],
    pub axes: [[i8; 3]; 2],
    pub pitch_mm: [u32; 2],
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusWire {
    schema: String,
    scope: String,
    document: String,
    epoch: u64,
    revision: u64,
    bindings: Vec<OpeningRelation>,
    grids: Vec<GridRelation>,
    remaining_events: u64,
    authoritative_head: bool,
    branching_allowed: bool,
    request_deduplicated: bool,
    live_authoring_authorized: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NativeComponentReview {
    pub document: String,
    pub epoch: u64,
    pub revision: u64,
    pub bindings: Vec<OpeningRelation>,
    pub grids: Vec<GridRelation>,
    pub status_sha256: String,
    pub archive_sha256: Option<String>,
    pub archive_bound: bool,
    pub geometry_replay_independently_verified: bool,
    pub live_authoring_authorized: bool,
    pub requires_native_prepare: bool,
    pub authoritative_head: bool,
    pub request_deduplicated: bool,
    pub scope: &'static str,
}
pub fn read_component_status(raw: &[u8], pin: &str) -> Result<NativeComponentReview> {
    if raw.len() > STATUS {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "component status size",
        ));
    }
    if digest(raw) != pin {
        return Err(bad());
    }
    let v = read(raw, STATUS)?;
    if !v.is_object() {
        return Err(bad());
    }
    let s: StatusWire = serde_json::from_value(v).map_err(|_| bad())?;
    if s.schema != "tomo.cli.component-session/1"
        || s.scope != "isolated_native_archive"
        || !uuid(&s.document)
        || s.epoch > 64
        || s.remaining_events != 64 - s.epoch
        || s.revision > crate::types::MAX_SAFE_INTEGER
        || s.revision < s.epoch
        || s.authoritative_head
        || !s.branching_allowed
        || s.request_deduplicated
        || s.live_authoring_authorized
        || s.bindings.len() + s.grids.len() > 32
        || s.bindings.is_empty() && s.grids.is_empty()
    {
        return Err(bad());
    }
    let mut ids = BTreeSet::new();
    let mut owners = BTreeSet::new();
    let mut bodies = BTreeSet::new();
    for b in &s.bindings {
        if !uuid(&b.relation)
            || !uuid(&b.owner)
            || b.relation == s.document
            || !ids.insert(&b.relation)
            || !owners.insert(&b.owner)
            || !bodies.insert(&b.body)
            || ![
                &b.body,
                &b.entry_face,
                &b.exit_face,
                &b.entry_rim,
                &b.exit_rim,
            ]
            .into_iter()
            .all(|v| handle(v))
            || b.entry_face == b.exit_face
            || b.entry_rim == b.exit_rim
        {
            return Err(bad());
        }
    }
    for g in &s.grids {
        let [nx, ny] = g.counts;
        if !uuid(&g.relation)
            || g.relation == s.document
            || !ids.insert(&g.relation)
            || nx == 0
            || ny == 0
            || nx > 16
            || ny > 16
            || !(2..=64).contains(&(nx * ny))
            || g.cells.len() != (nx * ny) as usize
            || g.pitch_mm.iter().any(|p| *p == 0 || *p > 1 << 26)
            || !g.axes.iter().all(|v| {
                v[2] == 0
                    && v.iter().all(|x| (-1..=1).contains(x))
                    && v.iter().map(|x| i32::from(*x).abs()).sum::<i32>() == 1
            })
            || g.axes[0]
                .iter()
                .zip(g.axes[1])
                .map(|(x, y)| i32::from(*x) * i32::from(y))
                .sum::<i32>()
                != 0
        {
            return Err(bad());
        }
        for c in &g.cells {
            if !uuid(&c.owner)
                || !handle(&c.body)
                || !owners.insert(&c.owner)
                || !bodies.insert(&c.body)
            {
                return Err(bad());
            }
        }
    }
    if owners.len() > 64 || ids.iter().any(|id| owners.contains(id)) {
        return Err(bad());
    }
    Ok(NativeComponentReview {
        document: s.document,
        epoch: s.epoch,
        revision: s.revision,
        bindings: s.bindings,
        grids: s.grids,
        status_sha256: pin.into(),
        archive_sha256: None,
        archive_bound: false,
        geometry_replay_independently_verified: false,
        live_authoring_authorized: false,
        requires_native_prepare: true,
        authoritative_head: false,
        request_deduplicated: false,
        scope: "pinned_isolated_report_only",
    })
}
/// Match a native status packet to the exact supplied archive, graph owners
/// and active native body IDs. This does not run native replay or grant edits.
pub fn bind_component_archive(
    status: &[u8],
    status_pin: &str,
    archive: &[u8],
    archive_pin: &str,
) -> Result<NativeComponentReview> {
    if archive.len() > ARCHIVE {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "component archive size",
        ));
    }
    let mut result = read_component_status(status, status_pin)?;
    if digest(archive) != archive_pin {
        return Err(bad());
    }
    let a = read(archive, ARCHIVE)?;
    let keys = [
        "schema",
        "document",
        "seed_native",
        "bindings",
        "grids",
        "events",
        "current_native",
    ];
    if !a
        .as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
        || a["schema"] != "tomo.component-session/1"
        || a["document"] != result.document
        || a["bindings"] != serde_json::to_value(&result.bindings).map_err(|_| bad())?
        || a["grids"] != serde_json::to_value(&result.grids).map_err(|_| bad())?
        || rows(&a["events"])?.len() as u64 != result.epoch
    {
        return Err(bad());
    }
    let seed = read(
        a["seed_native"].as_str().ok_or_else(bad)?.as_bytes(),
        ARCHIVE,
    )?;
    let cur = read(
        a["current_native"].as_str().ok_or_else(bad)?.as_bytes(),
        ARCHIVE,
    )?;
    if seed["schema"] != "tomo.session-history/4"
        || cur["schema"] != "tomo.session-history/4"
        || cur["revision"].as_u64() != Some(result.revision)
        || seed["revision"]
            .as_u64()
            .and_then(|n| n.checked_add(result.epoch))
            != Some(result.revision)
    {
        return Err(bad());
    }
    let edits = rows(&cur["edits"])?;
    let cursor = num(&cur["cursor"])?;
    let graph = edits
        .get(..cursor)
        .ok_or_else(bad)?
        .iter()
        .rev()
        .find_map(|e| e.get("document").filter(|d| d.is_object()))
        .ok_or_else(bad)?;
    let snaps = rows(&cur["snapshots"])?;
    let mut bodies = BTreeMap::new();
    let mut indices = BTreeSet::new();
    for index in rows(&cur["current"])? {
        let i = num(index)?;
        if !indices.insert(i) {
            return Err(bad());
        }
        let s = snaps.get(i).ok_or_else(bad)?;
        if s["kind"] != "body" {
            continue;
        }
        let b = read(s["archive"].as_str().ok_or_else(bad)?.as_bytes(), ARCHIVE)?;
        let id = b["id"].as_str().ok_or_else(bad)?.to_owned();
        if bodies.insert(id, b).is_some() {
            return Err(bad());
        }
    }
    let verify_owner = |owner: &str, body: &str| -> Result<&Value> {
        let object = rows(&graph["objects"])?
            .iter()
            .find(|o| o["id"] == owner)
            .ok_or_else(bad)?;
        if object["owner"]["kind"] != "model"
            || object["mode"] != "normal"
            || object["geometry"]["kind"] != "session_entity"
            || object["geometry"]["id"] != body
        {
            return Err(bad());
        }
        bodies.get(body).ok_or_else(bad)
    };
    for b in &result.bindings {
        let body = verify_owner(&b.owner, &b.body)?;
        for (face, rim) in [(&b.entry_face, &b.entry_rim), (&b.exit_face, &b.exit_rim)] {
            let f = rows(&body["faces"])?
                .iter()
                .find(|f| f["id"] == *face)
                .ok_or_else(bad)?;
            if f["inner_loops"] != serde_json::json!([rim]) {
                return Err(bad());
            }
        }
    }
    for g in &result.grids {
        for cell in &g.cells {
            verify_owner(&cell.owner, &cell.body)?;
        }
    }
    result.archive_bound = true;
    result.archive_sha256 = Some(archive_pin.into());
    result.scope = "pinned_isolated_archive_identity_and_owner_binding_only";
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    const STATUS: &[u8] =
        include_bytes!("../../benchmarks/results/hst3-component-review/grid.status.json");
    const PIN: &str = "454031cd8f26c396335df7ca5b0df8f491533bb09e18d3c07e57a519a95beb46";
    const ARCHIVE_PIN: &str = "a6469f02c81a09acb07e9a1e86f7a9c0d097b5a8c507d7859b2e464243b2ae43";
    #[test]
    fn real_report_is_never_live_authority() {
        let r = read_component_status(STATUS, PIN).unwrap();
        assert_eq!(
            (
                r.revision,
                r.epoch,
                r.bindings.len(),
                r.grids[0].cells.len()
            ),
            (4, 2, 1, 15)
        );
        assert!(
            !r.archive_bound
                && !r.live_authoring_authorized
                && !r.authoritative_head
                && r.requires_native_prepare
        );
        let mut v = read(STATUS, 64 * 1024).unwrap();
        v["live_authoring_authorized"] = serde_json::json!(true);
        let forged = serde_json::to_vec(&v).unwrap();
        assert!(read_component_status(&forged, &digest(&forged)).is_err());
        let mut v = read(STATUS, 64 * 1024).unwrap();
        v["grids"][0]["cells"][1] = v["grids"][0]["cells"][0].clone();
        let invalid = serde_json::to_vec(&v).unwrap();
        assert!(read_component_status(&invalid, &digest(&invalid)).is_err());
    }
    #[test]
    #[ignore = "requires the actual native component archive"]
    fn actual_grid_archive_identity_and_owner_binding() {
        let p =
            std::env::var_os("TOMOAI_HST3_COMPONENT_ARCHIVE").expect("actual native archive path");
        let archive = std::fs::read(p).unwrap();
        let r = bind_component_archive(STATUS, PIN, &archive, ARCHIVE_PIN).unwrap();
        assert!(
            r.archive_bound
                && !r.geometry_replay_independently_verified
                && !r.live_authoring_authorized
        );
        assert_eq!(r.grids[0].cells.len(), 15);
        let mut a = read(&archive, 12 * 1024 * 1024).unwrap();
        a["bindings"][0]["owner"] = serde_json::json!("00000000-0000-0000-0000-000000000003");
        let altered = serde_json::to_vec(&a).unwrap();
        assert!(bind_component_archive(STATUS, PIN, &altered, &digest(&altered)).is_err());
    }
}
