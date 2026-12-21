//! Read-only accounting of TOMO3D's `exact_curve_geometry` diagnostic wire.
//! Does not parse DXF geometry, invoke a host, authenticate a producer, infer
//! plans or construct a model. A complete report is an import candidate only.
use crate::types::{ErrorCode, Fault, Result};
use serde::{
    de::{value::MapAccessDeserializer, IgnoredAny, MapAccess, SeqAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Write},
    marker::PhantomData,
};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_RECORDS: usize = 200_000;
const MAX_PATH: usize = 16;

fn bad(message: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, message)
}
fn limit() -> Fault {
    Fault::new(
        ErrorCode::LimitExceeded,
        "CAD diagnostic exceeds accounting budget",
    )
}
fn sha256(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for b in Sha256::digest(bytes).iter() {
        write!(&mut hex, "{b:02x}").expect("writing String is infallible");
    }
    hex
}
fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}

/// Independently supplied receipt digests and optionally the exact source
/// bytes. No source bytes are serialized by this module. Matching digests
/// establish byte identity against a declaration, not its authenticity.
#[derive(Debug, Clone, Copy, Default)]
pub struct CadDiagnosticEvidence<'a> {
    pub source_sha256: Option<&'a str>,
    pub report_sha256: Option<&'a str>,
    pub source_bytes: Option<&'a [u8]>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CadSourceBinding {
    DeclaredOnly,
    ReceiptDigestsMatch,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CadDiagnosticIdentity {
    pub source_binding: CadSourceBinding,
    pub actual_report_sha256: String,
    pub declared_report_sha256: Option<String>,
    pub declared_source_sha256: Option<String>,
    pub actual_source_sha256: Option<String>,
    pub report_digest_matches_receipt: Option<bool>,
    pub source_digest_matches_receipt: Option<bool>,
}
fn identity(raw: &[u8], ev: Option<&CadDiagnosticEvidence<'_>>) -> Result<CadDiagnosticIdentity> {
    let e = ev.copied().unwrap_or_default();
    for digest in [e.source_sha256, e.report_sha256].into_iter().flatten() {
        if !valid_digest(digest) {
            return Err(bad("CAD receipt requires canonical SHA-256 hex"));
        }
    }
    if e.source_bytes
        .is_some_and(|b| b.is_empty() || b.len() > MAX_BYTES)
    {
        return Err(limit());
    }
    let actual_report = sha256(raw);
    let actual_source = e.source_bytes.map(sha256);
    let rm = e.report_sha256.map(|x| x == actual_report);
    let sm = e
        .source_sha256
        .zip(actual_source.as_deref())
        .map(|(x, y)| x == y);
    if rm == Some(false) || sm == Some(false) {
        return Err(bad(
            "CAD diagnostic/source digest does not match supplied receipt",
        ));
    }
    Ok(CadDiagnosticIdentity {
        source_binding: if rm == Some(true) && sm == Some(true) {
            CadSourceBinding::ReceiptDigestsMatch
        } else {
            CadSourceBinding::DeclaredOnly
        },
        actual_report_sha256: actual_report,
        declared_report_sha256: e.report_sha256.map(str::to_owned),
        declared_source_sha256: e.source_sha256.map(str::to_owned),
        actual_source_sha256: actual_source,
        report_digest_matches_receipt: rm,
        source_digest_matches_receipt: sm,
    })
}

/// Named map-only wire decoding (Serde structs otherwise also accept arrays).
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named CAD diagnostic object")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                a: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(a)).map(Named)
            }
        }
        d.deserialize_map(V(PhantomData))
    }
}

// Check duplicate keys throughout the JSON without interpreting geometry
// payloads. Known accounting fields are decoded separately. No parser-derived
// points or numeric geometry become product outputs.
struct UniqueJson;
impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = UniqueJson;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON with unique keys")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut m: A,
            ) -> std::result::Result<UniqueJson, A::Error> {
                let mut keys = BTreeSet::new();
                while let Some(k) = m.next_key::<String>()? {
                    if !keys.insert(k) {
                        return Err(serde::de::Error::custom(
                            "duplicate CAD diagnostic JSON key",
                        ));
                    }
                    m.next_value::<UniqueJson>()?;
                }
                Ok(UniqueJson)
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut s: A,
            ) -> std::result::Result<UniqueJson, A::Error> {
                while s.next_element::<UniqueJson>()?.is_some() {}
                Ok(UniqueJson)
            }
            fn visit_bool<E: serde::de::Error>(
                self,
                _: bool,
            ) -> std::result::Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> std::result::Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> std::result::Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> std::result::Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> std::result::Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
        }
        d.deserialize_any(V)
    }
}
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    Option::deserialize(d)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectWire {
    inspection_only: bool,
    profile: String,
    report: Named<ReportWire>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefusalWire {
    ok: bool,
    error: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReportWire {
    complete: bool,
    #[serde(deserialize_with = "nullable")]
    source_insunits: Option<i32>,
    resolved_units: String,
    metres_per_source_unit: f64,
    source_records: Vec<Named<RecordWire>>,
    curves: Vec<Named<FragmentWire>>,
    unreferenced_blocks: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordWire {
    ordinal: usize,
    line: usize,
    kind: String,
    #[serde(deserialize_with = "nullable")]
    handle: Option<String>,
    layer: String,
    occurrence_path: Vec<usize>,
    accepted_segments: usize,
    disposition: Disposition,
    #[serde(deserialize_with = "nullable")]
    reason: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Disposition {
    Accepted,
    Expanded,
    Omitted,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FragmentWire {
    source_record: usize,
    segment: usize,
    boundary: Option<[usize; 2]>,
    curve: Named<CurveKindWire>,
    #[serde(rename = "domain")]
    _domain: Named<IgnoredAny>,
}
// Curve fields intentionally not interpreted. The JSON key checker catches
// duplicates, and the pinned profile's admissible kind labels are checked.
#[derive(Deserialize)]
struct CurveKindWire {
    kind: CurveKind,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveKind {
    Line,
    Arc,
    Circle,
    Ellipse,
    NurbsCurve,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CadImportReadiness {
    OmittedReachableRecords,
    NoCurves,
    UnsupportedSessionCurve,
    CandidateRequiresActualImport,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CadOmissionGroup {
    pub source_kind: String,
    pub reason: String,
    pub count: usize,
    pub root_count: usize,
    pub nested_count: usize,
    pub source_ordinals: Vec<usize>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CadDiagnosticSummary {
    pub identity: CadDiagnosticIdentity,
    pub source_insunits: Option<i32>,
    pub resolved_units: String,
    pub metres_per_source_unit: f64,
    pub reachable_records: usize,
    pub root_records: usize,
    pub nested_records: usize,
    pub accepted_records: usize,
    pub expanded_records: usize,
    pub omitted_records: usize,
    pub root_omitted_records: usize,
    pub nested_omitted_records: usize,
    pub source_kinds: BTreeMap<String, usize>,
    pub curve_fragments: usize,
    pub curve_kinds: BTreeMap<CurveKind, usize>,
    pub unreferenced_block_count: usize,
    pub omissions: Vec<CadOmissionGroup>,
    pub all_reachable_admitted: bool,
    pub import_readiness: CadImportReadiness,
    pub session_unsupported_curves: usize,
    pub native_geometry_imported: bool,
    pub three_dimensional_model: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CadDiagnosticResult {
    Report {
        summary: CadDiagnosticSummary,
    },
    Refused {
        identity: CadDiagnosticIdentity,
        error: String,
    },
}

fn validate_units(r: &ReportWire) -> Result<()> {
    let (code, factor) = match r.resolved_units.as_str() {
        "Inches" => (1, 0.0254),
        "Feet" => (2, 0.3048),
        "Miles" => (3, 1609.344),
        "Millimeters" => (4, 0.001),
        "Centimeters" => (5, 0.01),
        "Meters" => (6, 1.0),
        "Kilometers" => (7, 1000.0),
        _ => return Err(bad("unknown or unitless CAD diagnostic resolution")),
    };
    if r.metres_per_source_unit != factor || r.source_insunits.is_some_and(|c| c != 0 && c != code)
    {
        return Err(bad(
            "CAD diagnostic unit declaration conflicts with resolution",
        ));
    }
    Ok(())
}

fn summarize(r: ReportWire, identity: CadDiagnosticIdentity) -> Result<CadDiagnosticSummary> {
    let n = r.source_records.len();
    if n > MAX_RECORDS || r.curves.len() > MAX_RECORDS || r.unreferenced_blocks.len() > MAX_RECORDS
    {
        return Err(limit());
    }
    validate_units(&r)?;
    let mut blocks = BTreeSet::new();
    for b in &r.unreferenced_blocks {
        if !text(b, 4096) || !blocks.insert(b.to_ascii_uppercase()) {
            return Err(bad("invalid or duplicate unreferenced block label"));
        }
    }
    let mut line_identity = BTreeSet::new();
    let mut handle_identity = BTreeSet::new();
    let mut children = vec![0usize; n];
    let mut source_kinds = BTreeMap::new();
    let mut groups: BTreeMap<(String, String), CadOmissionGroup> = BTreeMap::new();
    let (mut accepted, mut expanded, mut omitted, mut root, mut root_omitted) = (0, 0, 0, 0, 0);
    for (i, Named(row)) in r.source_records.iter().enumerate() {
        let ordinal = i + 1;
        if row.ordinal != ordinal
            || row.line == 0
            || !text(&row.kind, 128)
            || !text(&row.layer, 4096)
            || row.occurrence_path.len() > MAX_PATH
            || row.accepted_segments > MAX_RECORDS
            || row.handle.as_ref().is_some_and(|h| !text(h, 128))
            || !line_identity.insert((&row.occurrence_path, row.line))
            || row.handle.as_ref().is_some_and(|h| {
                !handle_identity.insert((&row.occurrence_path, h.to_ascii_uppercase()))
            })
        {
            return Err(bad("invalid/duplicate CAD source record identity"));
        }
        if let Some(&parent) = row.occurrence_path.last() {
            if parent == 0 || parent >= ordinal {
                return Err(bad("invalid CAD occurrence parent ordinal"));
            }
            let p = &r.source_records[parent - 1].0;
            if p.kind != "INSERT"
                || p.disposition != Disposition::Expanded
                || p.occurrence_path.as_slice()
                    != &row.occurrence_path[..row.occurrence_path.len() - 1]
            {
                return Err(bad(
                    "CAD occurrence path does not refer to expanded ancestor",
                ));
            }
            children[parent - 1] += 1;
        } else {
            root += 1;
        }
        *source_kinds.entry(row.kind.clone()).or_insert(0) += 1;
        match row.disposition {
            Disposition::Accepted
                if row.accepted_segments > 0 && row.reason.is_none() && row.kind != "INSERT" =>
            {
                accepted += 1
            }
            Disposition::Expanded
                if row.accepted_segments == 0 && row.reason.is_none() && row.kind == "INSERT" =>
            {
                expanded += 1
            }
            Disposition::Omitted
                if row.accepted_segments == 0
                    && row.reason.as_ref().is_some_and(|s| text(s, 4096)) =>
            {
                omitted += 1;
                let reason = row.reason.as_ref().expect("checked");
                let g = groups
                    .entry((row.kind.clone(), reason.clone()))
                    .or_insert_with(|| CadOmissionGroup {
                        source_kind: row.kind.clone(),
                        reason: reason.clone(),
                        count: 0,
                        root_count: 0,
                        nested_count: 0,
                        source_ordinals: vec![],
                    });
                g.count += 1;
                g.source_ordinals.push(ordinal);
                if row.occurrence_path.is_empty() {
                    g.root_count += 1;
                    root_omitted += 1;
                } else {
                    g.nested_count += 1;
                }
            }
            _ => return Err(bad("inconsistent CAD record disposition/segments/reason")),
        }
    }
    if r.source_records
        .iter()
        .enumerate()
        .any(|(i, x)| (x.0.disposition == Disposition::Expanded) != (children[i] > 0))
    {
        return Err(bad(
            "CAD expanded occurrence has no child or non-expanded parent",
        ));
    }
    if r.complete != (omitted == 0) {
        return Err(bad(
            "CAD complete flag conflicts with omitted source records",
        ));
    }
    let mut fragment_ids = BTreeSet::new();
    let mut counts = vec![0usize; n];
    let mut kinds = BTreeMap::new();
    for Named(f) in &r.curves {
        if f.source_record == 0 || f.source_record > n {
            return Err(bad("CAD fragment references missing source ordinal"));
        }
        let row = &r.source_records[f.source_record - 1].0;
        if row.disposition != Disposition::Accepted
            || f.segment >= row.accepted_segments
            || !fragment_ids.insert((f.source_record, f.segment))
            || (row.kind == "HATCH") != f.boundary.is_some()
        {
            return Err(bad("invalid/duplicate CAD source fragment identity"));
        }
        counts[f.source_record - 1] += 1;
        *kinds.entry(f.curve.0.kind).or_insert(0) += 1;
    }
    if r.source_records
        .iter()
        .enumerate()
        .any(|(i, x)| x.0.accepted_segments != counts[i])
    {
        return Err(bad(
            "CAD fragment counts do not match declared source segments",
        ));
    }
    let unsupported = kinds.get(&CurveKind::Ellipse).copied().unwrap_or(0);
    let readiness = if omitted != 0 {
        CadImportReadiness::OmittedReachableRecords
    } else if r.curves.is_empty() {
        CadImportReadiness::NoCurves
    } else if unsupported != 0 {
        CadImportReadiness::UnsupportedSessionCurve
    } else {
        CadImportReadiness::CandidateRequiresActualImport
    };
    Ok(CadDiagnosticSummary {
        identity,
        source_insunits: r.source_insunits,
        resolved_units: r.resolved_units,
        metres_per_source_unit: r.metres_per_source_unit,
        reachable_records: n,
        root_records: root,
        nested_records: n - root,
        accepted_records: accepted,
        expanded_records: expanded,
        omitted_records: omitted,
        root_omitted_records: root_omitted,
        nested_omitted_records: omitted - root_omitted,
        source_kinds,
        curve_fragments: r.curves.len(),
        curve_kinds: kinds,
        unreferenced_block_count: blocks.len(),
        omissions: groups.into_values().collect(),
        all_reachable_admitted: omitted == 0,
        import_readiness: readiness,
        session_unsupported_curves: unsupported,
        native_geometry_imported: false,
        three_dimensional_model: false,
    })
}

/// Consume exactly one report or an actual CLI refusal reply. A refusal
/// contains no invented zero counts. Report/receipt mismatches are errors.
pub fn assess_cad_diagnostic(
    raw: &[u8],
    evidence: Option<&CadDiagnosticEvidence<'_>>,
) -> Result<CadDiagnosticResult> {
    if raw.is_empty() || raw.len() > MAX_BYTES {
        return Err(limit());
    }
    serde_json::from_slice::<UniqueJson>(raw)
        .map_err(|_| bad("invalid or duplicate CAD diagnostic JSON"))?;
    let id = identity(raw, evidence)?;
    if let Ok(Named(w)) = serde_json::from_slice::<Named<InspectWire>>(raw) {
        if !w.inspection_only || w.profile != "exact_curve_geometry" {
            return Err(bad("not a TOMO3D exact curve inspection report"));
        }
        return summarize(w.report.0, id).map(|summary| CadDiagnosticResult::Report { summary });
    }
    if let Ok(Named(w)) = serde_json::from_slice::<Named<RefusalWire>>(raw) {
        if !w.ok && text(&w.error, 4096) {
            return Ok(CadDiagnosticResult::Refused {
                identity: id,
                error: w.error,
            });
        }
    }
    Err(bad("unsupported or malformed CAD diagnostic envelope"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const REAL: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const DXF: &[u8] = include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    const SOURCE_SHA: &str = "ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815";
    const REPORT_SHA: &str = "94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239";

    fn summary(raw: &[u8], evidence: Option<&CadDiagnosticEvidence<'_>>) -> CadDiagnosticSummary {
        match assess_cad_diagnostic(raw, evidence).unwrap() {
            CadDiagnosticResult::Report { summary } => summary,
            _ => panic!("expected report"),
        }
    }
    fn actual() -> Value {
        serde_json::from_slice(REAL).unwrap()
    }
    fn refuse(x: Value) {
        assert!(assess_cad_diagnostic(&serde_json::to_vec(&x).unwrap(), None).is_err());
    }
    #[test]
    fn real_public_cc0_inspect_accounting_and_identity() {
        // Digests independently exposed in the separately retained CLI and
        // original source receipt, not invented by this report analyzer.
        let receipt: Value = serde_json::from_str(include_str!(
            "../../benchmarks/wish/public-cad-followup/receipt.json"
        ))
        .unwrap();
        assert_eq!(receipt["source"]["sha256"], SOURCE_SHA);
        assert_eq!(receipt["strictInspect"]["stdoutSha256"], REPORT_SHA);
        let s = summary(
            REAL,
            Some(&CadDiagnosticEvidence {
                source_sha256: Some(SOURCE_SHA),
                report_sha256: Some(REPORT_SHA),
                source_bytes: Some(DXF),
            }),
        );
        assert_eq!(
            s.identity.source_binding,
            CadSourceBinding::ReceiptDigestsMatch
        );
        assert_eq!(s.identity.actual_source_sha256.as_deref(), Some(SOURCE_SHA));
        assert_eq!(s.identity.actual_report_sha256, REPORT_SHA);
        assert_eq!(
            (s.reachable_records, s.root_records, s.nested_records),
            (278, 198, 80)
        );
        assert_eq!(
            (s.accepted_records, s.expanded_records, s.omitted_records),
            (195, 16, 67)
        );
        assert_eq!((s.root_omitted_records, s.nested_omitted_records), (65, 2));
        assert_eq!(s.curve_fragments, 442);
        assert_eq!(
            s.curve_kinds,
            BTreeMap::from([
                (CurveKind::Line, 438),
                (CurveKind::Circle, 3),
                (CurveKind::Ellipse, 1)
            ])
        );
        assert_eq!(s.unreferenced_block_count, 17);
        assert_eq!(s.omissions.iter().map(|g| g.count).sum::<usize>(), 67);
        assert_eq!(s.omissions.iter().map(|g| g.root_count).sum::<usize>(), 65);
        assert_eq!(s.omissions.iter().map(|g| g.nested_count).sum::<usize>(), 2);
        assert_eq!(
            s.omissions
                .iter()
                .find(|g| g.source_kind == "INSERT")
                .unwrap()
                .count,
            15
        );
        assert_eq!(s.source_insunits, Some(4));
        assert_eq!(s.resolved_units, "Millimeters");
        assert_eq!(s.metres_per_source_unit, 0.001);
        assert!(
            !s.all_reachable_admitted && !s.native_geometry_imported && !s.three_dimensional_model
        );
        assert_eq!(s.session_unsupported_curves, 1);
        assert_eq!(
            s.import_readiness,
            CadImportReadiness::OmittedReachableRecords
        );
    }
    #[test]
    fn report_receipt_integrity_and_missing_source_are_distinct() {
        let declared = summary(
            REAL,
            Some(&CadDiagnosticEvidence {
                source_sha256: Some(SOURCE_SHA),
                report_sha256: Some(REPORT_SHA),
                source_bytes: None,
            }),
        );
        assert_eq!(
            declared.identity.source_binding,
            CadSourceBinding::DeclaredOnly
        );
        assert_eq!(declared.identity.source_digest_matches_receipt, None);
        assert_eq!(declared.identity.report_digest_matches_receipt, Some(true));
        let unlinked = summary(
            REAL,
            Some(&CadDiagnosticEvidence {
                source_sha256: Some(SOURCE_SHA),
                report_sha256: None,
                source_bytes: Some(DXF),
            }),
        );
        assert_eq!(
            unlinked.identity.source_binding,
            CadSourceBinding::DeclaredOnly
        );
        assert_eq!(unlinked.identity.source_digest_matches_receipt, Some(true));
        assert_eq!(summary(REAL, None).identity.actual_source_sha256, None);
        for ev in [
            CadDiagnosticEvidence {
                source_sha256: Some(SOURCE_SHA),
                report_sha256: Some(REPORT_SHA),
                source_bytes: Some(b"changed source"),
            },
            CadDiagnosticEvidence {
                source_sha256: Some(SOURCE_SHA),
                report_sha256: Some(SOURCE_SHA),
                source_bytes: Some(DXF),
            },
            CadDiagnosticEvidence {
                source_sha256: Some("untrusted malformed digest"),
                report_sha256: None,
                source_bytes: None,
            },
        ] {
            assert!(assess_cad_diagnostic(REAL, Some(&ev)).is_err());
        }
    }
    #[test]
    fn real_report_tampered_accounting_rejected_even_without_receipt() {
        let mut x = actual();
        x["report"]["complete"] = json!(true);
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][0]["accepted_segments"] = json!(5);
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][1]["ordinal"] = json!(1);
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][1]["line"] = x["report"]["source_records"][0]["line"].clone();
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][1]["handle"] =
            x["report"]["source_records"][0]["handle"].clone();
        refuse(x);
        let mut x = actual();
        let c = x["report"]["curves"][0].clone();
        x["report"]["curves"].as_array_mut().unwrap().push(c);
        refuse(x);
        let mut x = actual();
        x["report"]["curves"].as_array_mut().unwrap().pop();
        refuse(x);
        let mut x = actual();
        x["report"]["curves"][0]["source_record"] = json!(999);
        refuse(x);
        let mut x = actual();
        x["report"]["curves"][0]["segment"] = json!(999);
        refuse(x);
        let mut x = actual();
        x["report"]["curves"][0]["boundary"] = Value::Null;
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][115]["occurrence_path"] = json!([1]);
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][93]["reason"] = Value::Null;
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][0]["disposition"] = json!("pending");
        refuse(x);
        let mut x = actual();
        x["report"]["source_insunits"] = json!(6);
        refuse(x);
        let mut x = actual();
        x["report"]["metres_per_source_unit"] = json!(1.0);
        refuse(x);
        let mut x = actual();
        x["report"]["unknown"] = json!(true);
        refuse(x);
        let mut x = actual();
        x["report"]["source_records"][0]
            .as_object_mut()
            .unwrap()
            .remove("reason");
        refuse(x);
    }
    fn small_report(kind: &str, empty: bool) -> Value {
        // Pure diagnostic DTO calibration only. Not an actual kernel import.
        let records = if empty {
            json!([])
        } else {
            json!([{
                "ordinal":1,"line":10,"kind":kind.to_ascii_uppercase(),"handle":"A","layer":"0","occurrence_path":[],
                "accepted_segments":1,"disposition":"accepted","reason":null
            }])
        };
        let curves = if empty {
            json!([])
        } else {
            json!([{
                "source_record":1,"segment":0,"curve":{"kind":kind},"domain":{"min":0,"max":1}
            }])
        };
        json!({"inspection_only":true,"profile":"exact_curve_geometry","report":{
            "complete":true,"source_insunits":4,"resolved_units":"Millimeters","metres_per_source_unit":0.001,
            "source_records":records,"curves":curves,"unreferenced_blocks":[]
        }})
    }
    #[test]
    fn complete_diagnostic_is_only_a_candidate_never_import_or_3d() {
        for (kind, empty, expected) in [
            (
                "line",
                false,
                CadImportReadiness::CandidateRequiresActualImport,
            ),
            (
                "ellipse",
                false,
                CadImportReadiness::UnsupportedSessionCurve,
            ),
            ("line", true, CadImportReadiness::NoCurves),
        ] {
            let s = summary(
                &serde_json::to_vec(&small_report(kind, empty)).unwrap(),
                None,
            );
            assert!(s.all_reachable_admitted);
            assert_eq!(s.import_readiness, expected);
            assert!(!s.native_geometry_imported && !s.three_dimensional_model);
        }
    }
    #[test]
    fn explicit_refusal_and_duplicate_named_json_fail_closed() {
        let raw = br#"{"error":"DXF encoding is not certified","ok":false}"#;
        match assess_cad_diagnostic(raw, None).unwrap() {
            CadDiagnosticResult::Refused { identity, error } => {
                assert_eq!(identity.source_binding, CadSourceBinding::DeclaredOnly);
                assert_eq!(error, "DXF encoding is not certified");
            }
            _ => panic!("refusal must have no invented counts"),
        }
        for raw in [
            br#"{"error":"old","error":"new","ok":false}"#.as_slice(),
            br#"{"error":"old","\u0065rror":"new","ok":false}"#.as_slice(),
            br#"{"error":"old","ok":true}"#.as_slice(),
            br#"["old",false]"#.as_slice(),
            br#"{"error":"old","ok":false,"report":{}}"#.as_slice(),
        ] {
            assert!(assess_cad_diagnostic(raw, None).is_err());
        }
        let raw =
            String::from_utf8(serde_json::to_vec(&small_report("line", false)).unwrap()).unwrap();
        let raw = raw.replace(
            "\"kind\":\"line\"",
            "\"kind\":\"line\",\"kind\":\"ellipse\"",
        );
        assert!(assess_cad_diagnostic(raw.as_bytes(), None).is_err());
        assert!(assess_cad_diagnostic(&vec![b' '; MAX_BYTES + 1], None).is_err());
    }
}
