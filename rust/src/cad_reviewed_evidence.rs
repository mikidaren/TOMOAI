//! Read-only binding of the original DXF, host reports and reviewed native bundle.
//! The supported packet is a fresh reviewed line/circle session, not a CAD
//! decoder or producer authentication service.
use crate::{
    cad_source_audit::{bind_cad_source_audit, RawOccurrenceIndex},
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
const CAP: usize = 8 * 1024 * 1024;
const SOURCE_CAP: usize = 2 * 1024 * 1024;
const ROW_CAP: usize = 200_000;
fn bad() -> Fault {
    Fault::new(
        ErrorCode::InvalidIntent,
        "reviewed DXF source, fragment ledger or native archive disagree",
    )
}
fn unsupported() -> Fault {
    Fault::new(
        ErrorCode::Unsupported,
        "reviewed DXF evidence does not certify this checkpoint or curve profile",
    )
}
fn digest(b: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(64);
    for x in Sha256::digest(b).iter() {
        write!(&mut s, "{x:02x}").expect("writing to String");
    }
    s
}
fn obj(v: &Value, ks: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == ks.len() && ks.iter().all(|k| o.contains_key(*k)))
}
fn arr(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .filter(|a| a.len() <= ROW_CAP)
        .map(Vec::as_slice)
        .ok_or_else(bad)
}
fn num(v: &Value) -> Result<usize> {
    usize::try_from(v.as_u64().ok_or_else(bad)?).map_err(|_| bad())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(bad)
}
fn read(b: &[u8]) -> Result<Value> {
    strict_json_bounded(b, CAP).map_err(|_| bad())
}
fn key(v: &Value) -> Result<(usize, usize)> {
    Ok((num(&v["source_record"])?, num(&v["segment"])?))
}
fn domain(v: &Value, a: f64, b: f64) -> bool {
    obj(v, &["min", "max"]) && v["min"].as_f64() == Some(a) && v["max"].as_f64() == Some(b)
}
fn xyz(a: &Value, b: &Value) -> bool {
    obj(a, &["x", "y", "z"])
        && b.as_array().is_some_and(|r| {
            r.len() == 3
                && ["x", "y", "z"]
                    .into_iter()
                    .zip(r)
                    .all(|(k, v)| a[k].as_f64().is_some() && a[k].as_f64() == v.as_f64())
        })
}
fn geom(c: &Value, n: &Value) -> Result<()> {
    let q = &c["curve"];
    let good = match text(&q["kind"])? {
        "line" => {
            obj(q, &["kind", "start", "end"])
                && obj(n, &["kind", "id", "start", "end"])
                && n["kind"] == "line"
                && xyz(&q["start"], &n["start"])
                && xyz(&q["end"], &n["end"])
                && domain(&c["domain"], 0., 1.)
        }
        "circle" => {
            obj(q, &["kind", "frame", "radius"])
                && obj(n, &["kind", "id", "frame", "radius"])
                && n["kind"] == "circle"
                && q["radius"]
                    .as_f64()
                    .is_some_and(|r| r > 0. && n["radius"].as_f64() == Some(r))
                && domain(&c["domain"], 0., std::f64::consts::TAU)
                && obj(&q["frame"], &["origin", "x_axis", "y_axis", "normal"])
                && arr(&n["frame"]).is_ok_and(|f| {
                    f.len() == 4
                        && ["origin", "x_axis", "y_axis", "normal"]
                            .into_iter()
                            .zip(f)
                            .all(|(k, v)| xyz(&q["frame"][k], v))
                })
        }
        _ => return Err(unsupported()),
    };
    if good {
        Ok(())
    } else {
        Err(bad())
    }
}
fn source_row(r: &[Value], ord: usize) -> Result<&Value> {
    r.get(ord.checked_sub(1).ok_or_else(bad)?)
        .filter(|x| num(&x["ordinal"]).ok() == Some(ord))
        .ok_or_else(bad)
}
fn index_set(v: &Value, len: usize) -> Result<BTreeSet<usize>> {
    let mut s = BTreeSet::new();
    for x in arr(v)? {
        let i = num(x)?;
        if i >= len || !s.insert(i) {
            return Err(bad());
        }
    }
    Ok(s)
}
#[derive(Debug, Clone, Copy)]
pub struct ReviewedPins<'a> {
    pub source: &'a str,
    pub exact: &'a str,
    pub audit: &'a str,
    pub bundle: &'a str,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewedSourceLink {
    pub entity_id: String,
    pub source_record: usize,
    pub segment: usize,
    pub physical_line: usize,
    pub handle: Option<String>,
    pub effective_layer: String,
    pub occurrence_path: Vec<ReviewedParentLink>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewedParentLink {
    pub ordinal: usize,
    pub physical_line: usize,
    pub handle: Option<String>,
}
fn handle(v: &Value) -> Result<Option<String>> {
    if v.is_null() {
        Ok(None)
    } else {
        Ok(Some(text(v)?.to_owned()))
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewedDxfBinding {
    pub source_sha256: String,
    pub exact_report_sha256: String,
    pub source_audit_sha256: String,
    pub bundle_sha256: String,
    pub admitted: Vec<ReviewedSourceLink>,
    pub omitted_source_records: usize,
    pub omitted_session_segments: usize,
    pub attributed_root_inserts: usize,
    pub reachable_annotations: usize,
    pub complete_drawing: bool,
    pub import_authorized: bool,
    pub write_authorized: bool,
    pub producer_authenticated: bool,
    pub excluded_block_contents_independently_verified: bool,
    pub raw_occurrence_identity_verified: bool,
    pub reported_excluded_block_declarations_verified: bool,
    pub scope: &'static str,
}
pub fn bind_reviewed_dxf_evidence(
    source: &[u8],
    exact: &[u8],
    audit: &[u8],
    bundle: &[u8],
    pins: ReviewedPins<'_>,
) -> Result<ReviewedDxfBinding> {
    if source.is_empty()
        || source.len() > SOURCE_CAP
        || [exact.len(), audit.len(), bundle.len()]
            .into_iter()
            .any(|n| n > CAP)
    {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "reviewed DXF evidence byte budget",
        ));
    }
    if digest(bundle) != pins.bundle {
        return Err(bad());
    }
    let verified =
        bind_cad_source_audit(source, exact, audit, pins.source, pins.exact, pins.audit)?;
    let raw = RawOccurrenceIndex::read(source)?;
    let b = read(bundle)?;
    let e = read(exact)?;
    let a = read(audit)?;
    let r = &e["report"];
    if !obj(
        &b,
        &[
            "schema",
            "geometry_only",
            "complete_drawing",
            "revision",
            "source_bytes",
            "source_insunits",
            "resolved_units",
            "metres_per_source_unit",
            "exact_profile_complete",
            "source_scope",
            "source_records",
            "excluded_blocks",
            "session_omissions",
            "entity_ids",
            "unreferenced_blocks",
            "checkpoint",
            "source_utf8",
            "source_identity",
            "source_audit",
            "exact_traversal_complete",
            "native_session_segments_complete",
            "source_bindings",
        ],
    ) || b["schema"] != "tomo.dxf-reviewed-import/2"
        || b["geometry_only"] != true
        || b["complete_drawing"] != false
        || b["revision"] != 1
        || b["source_identity"] != "original_utf8_bytes_preserved_local_bundle"
        || text(&b["source_utf8"])?.as_bytes() != source
        || num(&b["source_bytes"])? != source.len()
        || b["source_audit"] != a
        || b["exact_traversal_complete"] != r["complete"]
        || [
            "source_insunits",
            "resolved_units",
            "metres_per_source_unit",
            "source_records",
            "unreferenced_blocks",
        ]
        .into_iter()
        .any(|k| b[k] != r[k])
    {
        return Err(bad());
    }
    text(&b["source_scope"])?;
    let source_rows = arr(&r["source_records"])?;
    let omissions = arr(&b["session_omissions"])?;
    let traversal = b["exact_traversal_complete"].as_bool().ok_or_else(bad)?;
    if b["native_session_segments_complete"] != omissions.is_empty()
        || b["exact_profile_complete"] != (traversal && omissions.is_empty())
    {
        return Err(bad());
    }
    let mut excluded = BTreeSet::new();
    for x in arr(&b["excluded_blocks"])? {
        if !obj(x, &["block", "reason", "records"])
            || !matches!(
                text(&x["reason"])?,
                "paper_space_block" | "unexpanded_block_definition"
            )
            || !excluded.insert(text(&x["block"])?)
        {
            return Err(bad());
        }
        raw.verify_excluded(text(&x["block"])?, arr(&x["records"])?)?;
        for d in arr(&x["records"])? {
            if !obj(d, &["line", "kind", "handle"])
                || num(&d["line"])? == 0
                || text(&d["kind"])?.is_empty()
                || !(d["handle"].is_null() || d["handle"].is_string())
            {
                return Err(bad());
            }
        }
    }
    let names = arr(&b["unreferenced_blocks"])?;
    let expected_names = names.iter().map(text).collect::<Result<BTreeSet<_>>>()?;
    if names.len() != expected_names.len() || excluded != expected_names {
        return Err(bad());
    }
    let mut curves = BTreeMap::new();
    for c in arr(&r["curves"])? {
        if curves.insert(key(c)?, c).is_some() {
            return Err(bad());
        }
    }
    let mut rejected = BTreeSet::new();
    for o in omissions {
        let k = key(o)?;
        let c = curves.get(&k).ok_or_else(bad)?;
        if !obj(
            o,
            &["source_record", "segment", "reason", "domain", "boundary"],
        ) || c["curve"]["kind"] != "ellipse"
            || o["reason"]
                != "exact ellipse session representation unavailable; source domain retained"
            || o["domain"] != c["domain"]
            || o["boundary"] != c["boundary"]
            || !rejected.insert(k)
        {
            return Err(bad());
        }
    }
    let cp = read(text(&b["checkpoint"])?.as_bytes())?;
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
    ) || cp["schema"] != "tomo.session-history/3"
    {
        return Err(unsupported());
    }
    if cp["revision"] != 1 || cp["cursor"] != 1 || !arr(&cp["allocated_topology"])?.is_empty() {
        return Err(bad());
    }
    let snaps = arr(&cp["snapshots"])?;
    let current = index_set(&cp["current"], snaps.len())?;
    let edits = arr(&cp["edits"])?;
    if snaps.is_empty()
        || snaps.len() != current.len()
        || edits.len() != 1
        || !obj(&edits[0], &["records", "evolution"])
        || !edits[0]["evolution"].is_null()
    {
        return Err(bad());
    }
    let mut live = BTreeMap::new();
    for s in snaps {
        if live.insert(text(&s["id"])?, s).is_some() {
            return Err(bad());
        }
    }
    let allocation = arr(&cp["allocated"])?;
    let allocated = allocation
        .iter()
        .map(text)
        .collect::<Result<BTreeSet<_>>>()?;
    if allocated.len() != allocation.len() || !allocated.iter().copied().eq(live.keys().copied()) {
        return Err(bad());
    }
    let changes = arr(&edits[0]["records"])?;
    let mut changed = BTreeSet::new();
    for d in changes {
        let i = num(&d["after"])?;
        let s = snaps.get(i).ok_or_else(bad)?;
        if !obj(d, &["id", "before", "after"])
            || !d["before"].is_null()
            || d["id"] != s["id"]
            || !changed.insert(i)
        {
            return Err(bad());
        }
    }
    if changed != current || snaps.len().checked_add(rejected.len()) != Some(curves.len()) {
        return Err(bad());
    }
    let ids = arr(&b["entity_ids"])?;
    let links = arr(&b["source_bindings"])?;
    if ids.len() != snaps.len() || links.len() != ids.len() {
        return Err(bad());
    }
    let mut id_keys = BTreeMap::new();
    for x in ids {
        if !obj(x, &["entity", "source_record", "segment"])
            || id_keys.insert(key(x)?, text(&x["entity"])?).is_some()
        {
            return Err(bad());
        }
    }
    let mut seen_ids = BTreeSet::new();
    let mut seen_fragments = BTreeSet::new();
    let mut admitted = Vec::new();
    for l in links {
        if !obj(
            l,
            &[
                "entity",
                "source_record",
                "segment",
                "physical_line",
                "handle",
                "effective_layer",
                "source_kind",
                "occurrence_path",
            ],
        ) {
            return Err(bad());
        }
        let k = key(l)?;
        let id = text(&l["entity"])?;
        if rejected.contains(&k)
            || !seen_fragments.insert(k)
            || !seen_ids.insert(id)
            || id_keys.get(&k).copied() != Some(id)
            || id != format!("dxf-{}-{}", k.0, k.1)
        {
            return Err(bad());
        }
        let s = source_row(source_rows, k.0)?;
        raw.verify_occurrence(s, source_rows)?;
        if s["disposition"] != "accepted"
            || l["physical_line"] != s["line"]
            || l["handle"] != s["handle"]
            || l["effective_layer"] != s["layer"]
            || l["source_kind"] != s["kind"]
        {
            return Err(bad());
        }
        let path = arr(&l["occurrence_path"])?;
        let ordinals = arr(&s["occurrence_path"])?;
        if path.len() != ordinals.len() {
            return Err(bad());
        }
        let mut parents = Vec::new();
        for (i, (x, o)) in path.iter().zip(ordinals).enumerate() {
            let p = source_row(source_rows, num(o)?)?;
            if p["kind"] != "INSERT"
                || p["disposition"] != "expanded"
                || arr(&p["occurrence_path"])? != &ordinals[..i]
                || *x != json!({"ordinal":o,"physical_line":p["line"],"handle":p["handle"]})
            {
                return Err(bad());
            }
            parents.push(ReviewedParentLink {
                ordinal: num(o)?,
                physical_line: num(&x["physical_line"])?,
                handle: handle(&x["handle"])?,
            });
        }
        geom(
            curves.get(&k).ok_or_else(bad)?,
            live.get(id).ok_or_else(bad)?,
        )?;
        admitted.push(ReviewedSourceLink {
            entity_id: id.to_owned(),
            source_record: k.0,
            segment: k.1,
            physical_line: num(&l["physical_line"])?,
            handle: handle(&l["handle"])?,
            effective_layer: text(&l["effective_layer"])?.to_owned(),
            occurrence_path: parents,
        });
    }
    if !seen_ids.iter().copied().eq(live.keys().copied())
        || seen_fragments
            .union(&rejected)
            .copied()
            .ne(curves.keys().copied())
    {
        return Err(bad());
    }
    admitted.sort_by_key(|l| (l.source_record, l.segment));
    Ok(ReviewedDxfBinding {
        source_sha256: verified.source_sha256,
        exact_report_sha256: verified.exact_report_sha256,
        source_audit_sha256: verified.source_audit_sha256,
        bundle_sha256: pins.bundle.into(),
        admitted,
        omitted_source_records: verified.exact_omitted,
        omitted_session_segments: omissions.len(),
        attributed_root_inserts: verified.attributed_root_inserts,
        reachable_annotations: verified.reachable_annotations,
        complete_drawing: false,
        import_authorized: false,
        write_authorized: false,
        producer_authenticated: false,
        excluded_block_contents_independently_verified: false,
        raw_occurrence_identity_verified: true,
        reported_excluded_block_declarations_verified: true,
        scope: "pinned_source_and_reports_reviewed_native_line_circle_binding_only",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    const S: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
    const E: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";
    const A: &str = "7a5a5c6528a66ef078140b47f242bac2c1de571a786ba8edcae526e0a22d28ce";
    const B: &str = "3a308f3a5a9065e0ad3a3261d5f87bae4785591e746b1f988f33438ab559c285";
    fn supplied() -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) {
        let proof = PathBuf::from(
            std::env::var_os("TOMOAI_HST4_PROOF").expect("real host proof directory"),
        );
        (
            fs::read(std::env::var_os("TOMOAI_HST4_SOURCE").expect("unchanged CC0 source"))
                .unwrap(),
            fs::read(proof.join("exact.json")).unwrap(),
            fs::read(std::env::var_os("TOMOAI_HST4_AUDIT").expect("separate source audit"))
                .unwrap(),
            fs::read(proof.join("v2.json")).unwrap(),
        )
    }
    #[test]
    fn frozen_native_delta_reconstructs_exact_original_bundle() {
        const SOURCE: &[u8] =
            include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
        const EXACT: &[u8] =
            include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
        const AUDIT: &[u8] =
            include_bytes!("../../benchmarks/results/hst4-dxf-source-audit/source-audit.json");
        const DELTA: &[u8] =
            include_bytes!("../../benchmarks/results/hst4-reviewed-v2/native-bundle-delta.json");
        let mut bundle = read(DELTA).unwrap();
        bundle["source_utf8"] = json!(std::str::from_utf8(SOURCE).unwrap());
        bundle["source_audit"] = read(AUDIT).unwrap();
        bundle["source_records"] = read(EXACT).unwrap()["report"]["source_records"].clone();
        let wire = serde_json::to_vec(&bundle).unwrap();
        assert_eq!(
            digest(&wire),
            B,
            "native producer wire must reconstruct exactly"
        );
        let binding = bind_reviewed_dxf_evidence(SOURCE, EXACT, AUDIT, &wire, pins(B)).unwrap();
        assert_eq!(binding.admitted.len(), 441);
        assert_eq!(
            (
                binding.omitted_source_records,
                binding.omitted_session_segments
            ),
            (67, 1)
        );
        assert!(!binding.complete_drawing && !binding.write_authorized);
        assert!(
            binding.raw_occurrence_identity_verified
                && binding.reported_excluded_block_declarations_verified
        );
        let mut report = read(EXACT).unwrap();
        let mut changed = bundle.clone();
        assert_eq!(report["report"]["source_records"][0]["handle"], "A0");
        report["report"]["source_records"][0]["handle"] = json!("FFFF");
        changed["source_records"][0]["handle"] = json!("FFFF");
        for l in changed["source_bindings"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .filter(|l| l["source_record"] == 1)
        {
            l["handle"] = json!("FFFF");
        }
        let report_bytes = serde_json::to_vec(&report).unwrap();
        let changed_bytes = serde_json::to_vec(&changed).unwrap();
        // Both supplied reports can describe the same wrong raw identity;
        // only the original physical source is authoritative for this join.
        assert!(bind_reviewed_dxf_evidence(
            SOURCE,
            &report_bytes,
            AUDIT,
            &changed_bytes,
            ReviewedPins {
                source: S,
                exact: &digest(&report_bytes),
                audit: A,
                bundle: &digest(&changed_bytes)
            }
        )
        .is_err());
        let mut excluded = bundle.clone();
        excluded["excluded_blocks"][0]["records"] = json!([]);
        let excluded_bytes = serde_json::to_vec(&excluded).unwrap();
        assert!(bind_reviewed_dxf_evidence(
            SOURCE,
            EXACT,
            AUDIT,
            &excluded_bytes,
            pins(&digest(&excluded_bytes))
        )
        .is_err());
        // Independently preserved raw geometry cannot be dropped while
        // retaining a superficially complete set of source IDs.
        bundle["source_bindings"].as_array_mut().unwrap().pop();
        let incomplete = serde_json::to_vec(&bundle).unwrap();
        assert!(bind_reviewed_dxf_evidence(
            SOURCE,
            EXACT,
            AUDIT,
            &incomplete,
            pins(&digest(&incomplete))
        )
        .is_err());
    }
    fn pins(b: &str) -> ReviewedPins<'_> {
        ReviewedPins {
            source: S,
            exact: E,
            audit: A,
            bundle: b,
        }
    }
    #[test]
    #[ignore = "requires actual TOMO3D HST4 v2 source and bundle"]
    fn binds_real_frozen_review_only() {
        let (s, e, a, b) = supplied();
        let r = bind_reviewed_dxf_evidence(&s, &e, &a, &b, pins(B)).unwrap();
        assert_eq!(
            (
                r.admitted.len(),
                r.omitted_source_records,
                r.omitted_session_segments,
                r.attributed_root_inserts,
                r.reachable_annotations
            ),
            (441, 67, 1, 15, 21)
        );
        let first = r
            .admitted
            .iter()
            .find(|l| l.entity_id == "dxf-1-0")
            .unwrap();
        assert_eq!(first.physical_line, 8619);
        assert_eq!(first.handle.as_deref(), Some("A0"));
        assert_eq!(first.effective_layer, "A-SLAB");
        assert!(!r.admitted.iter().any(|l| l.entity_id == "dxf-202-0"));
        assert_eq!(
            r.admitted
                .iter()
                .filter(|l| l.occurrence_path.is_empty())
                .count(),
            291
        );
        assert!(
            !r.complete_drawing
                && !r.write_authorized
                && !r.import_authorized
                && !r.producer_authenticated
                && !r.excluded_block_contents_independently_verified
        );
    }
    #[test]
    #[ignore = "requires actual TOMO3D HST4 v2 source and bundle"]
    fn repinned_inconsistent_artifact_refused() {
        let (s, e, a, b) = supplied();
        let original = read(&b).unwrap();
        let mut wrong = s.clone();
        wrong[5] ^= 1;
        assert!(bind_reviewed_dxf_evidence(&wrong, &e, &a, &b, pins(B)).is_err());
        let mut v = original.clone();
        v["source_bindings"][0]["physical_line"] = json!(200);
        let mut w = original.clone();
        w["session_omissions"] = json!([]);
        let mut x = original.clone();
        x["source_audit"]["attributed_root_inserts"] = json!([]);
        let mut y = original.clone();
        let mut c = read(text(&y["checkpoint"]).unwrap().as_bytes()).unwrap();
        c["snapshots"][0]["start"][0] = json!(0.25);
        y["checkpoint"] = json!(serde_json::to_string(&c).unwrap());
        let mut z = original.clone();
        let link = z["source_bindings"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|l| {
                l["occurrence_path"]
                    .as_array()
                    .is_some_and(|p| !p.is_empty())
            })
            .unwrap();
        link["occurrence_path"][0]["handle"] = json!("200");
        let mut legacy = original.clone();
        legacy["schema"] = json!("tomo.dxf-reviewed-import/1");
        for t in [v, w, x, y, z, legacy] {
            let rejected = serde_json::to_vec(&t).unwrap();
            assert!(
                bind_reviewed_dxf_evidence(&s, &e, &a, &rejected, pins(&digest(&rejected)))
                    .is_err()
            );
        }
    }
    #[test]
    fn unbound_packet_and_over_budget_refused() {
        assert!(
            bind_reviewed_dxf_evidence(b"anything", b"{}", b"{}", b"{}", pins(&digest(b"{}")))
                .is_err()
        );
        let large = vec![b'a'; SOURCE_CAP + 1];
        assert_eq!(
            bind_reviewed_dxf_evidence(&large, b"{}", b"{}", b"{}", pins(&digest(b"{}")))
                .unwrap_err()
                .code,
            ErrorCode::LimitExceeded
        );
    }
}
