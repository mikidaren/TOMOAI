//! Source receipt data, not a trust assertion, rights decision or host authority.
use crate::types::{ErrorCode, Fault, Result};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fmt, marker::PhantomData};
pub const SOURCE_RECEIPT_SCHEMA: &str = "tomoai.source-receipt/1";
pub const DERIVATION_RECEIPT_SCHEMA: &str = "tomoai.derivation-receipt/1";
const MAX_JSON: usize = 256 * 1024;
const MAX_CONTENT: u64 = 64 * 1024 * 1024;
const MAX_CLAIMS: usize = 500;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SourceLocation {
    PublicHttps { url: String },
    HostLocalRef { reference: String },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retention {
    AvailableForLocalRecheck,
    ReceiptOnly,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AcquisitionReceipt {
    CitationOnly {
        consulted_date: String,
    },
    // UTC date only or exact UTC timestamp; do not invent unavailable precision.
    Bytes {
        acquired_utc: String,
        media_type: String,
        bytes: u64,
        sha256: String,
        retention: Retention,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RightsStatement {
    Unknown,
    CitationFactsOnly {
        basis_url: String,
    },
    DeclaredLicense {
        identifier: String,
        basis_url: String,
        attribution: String,
        scope_note: String,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimState {
    Reported,
    ObservedBytes,
    Derived,
    Assumed,
    Unknown,
    Conflicting,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClaimRef {
    pub claim_id: String,
    pub locator: String,
    pub status: ClaimState,
    pub precision_note: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceReceipt {
    pub schema: String,
    pub source_id: String,
    pub publisher: String,
    pub title: String,
    #[serde(deserialize_with = "named")]
    pub source: SourceLocation,
    #[serde(deserialize_with = "named")]
    pub acquisition: AcquisitionReceipt,
    #[serde(deserialize_with = "named")]
    pub rights: RightsStatement,
    #[serde(deserialize_with = "named_rows")]
    pub claims: Vec<ClaimRef>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ByteCheck {
    DeclaredOnly,
    ByteIdentityMatches,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DerivationReceipt {
    pub schema: String,
    pub parent_source_id: String,
    pub parent_sha256: String,
    pub output_sha256: String,
    pub tool_version: String,
    pub operation: String,
    pub disposition_ref: String,
    pub error_bound_ref: Option<String>,
}
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named source receipt record")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                m: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(m)).map(Named)
            }
        }
        d.deserialize_map(V(PhantomData))
    }
}
fn named<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> std::result::Result<T, D::Error> {
    Named::<T>::deserialize(d).map(|Named(v)| v)
}
fn named_rows<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Vec<T>, D::Error> {
    Vec::<Named<T>>::deserialize(d).map(|v| v.into_iter().map(|Named(v)| v).collect())
}
fn invalid(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn limit(s: &str) -> Fault {
    Fault::new(ErrorCode::LimitExceeded, s)
}
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let y = s[0..4].parse::<u32>().unwrap_or(0);
    let m = s[5..7].parse::<u32>().unwrap_or(0);
    let d = s[8..10].parse::<u32>().unwrap_or(0);
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    };
    y > 0 && d > 0 && d <= max
}
fn utc(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 20
        || !s.is_ascii()
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
        || ![11, 12, 14, 15, 17, 18]
            .into_iter()
            .all(|i| b[i].is_ascii_digit())
    {
        return false;
    }
    date(&s[..10])
        && s[11..13].parse::<u8>().unwrap_or(99) < 24
        && s[14..16].parse::<u8>().unwrap_or(99) < 60
        && s[17..19].parse::<u8>().unwrap_or(99) < 60
}
// Citation syntax only: never lookup or fetch.
fn https(s: &str) -> bool {
    if !text(s, 2048)
        || !s.is_ascii()
        || s.bytes()
            .any(|b| b.is_ascii_whitespace() || matches!(b, 92 | 60 | 62 | 34 | 96 | 123 | 125))
    {
        return false;
    }
    let Some(rest) = s.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = match host.rsplit_once(':') {
        Some((name, port))
            if !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().ok().is_some_and(|p| p > 0) =>
        {
            name
        }
        Some(_) => return false,
        None => host,
    };
    let b = rest.as_bytes();
    if b.iter().enumerate().any(|(i, &c)| {
        c == b'%'
            && (!b.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                || !b.get(i + 2).is_some_and(u8::is_ascii_hexdigit))
    }) {
        return false;
    }
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
fn media(s: &str) -> bool {
    let Some((a, b)) = s.split_once('/') else {
        return false;
    };
    s.len() <= 128
        && [a, b].into_iter().all(|x| {
            !x.is_empty()
                && x.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'+' | b'_'))
        })
}
fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes).iter() {
        write!(&mut out, "{b:02x}").expect("writing to String");
    }
    out
}
pub fn validate_source_receipt(r: &SourceReceipt) -> Result<()> {
    if r.schema != SOURCE_RECEIPT_SCHEMA
        || !token(&r.source_id)
        || !text(&r.publisher, 512)
        || !text(&r.title, 512)
    {
        return Err(invalid("invalid source identity"));
    }
    if r.claims.len() > MAX_CLAIMS {
        return Err(limit("too many source claims"));
    }
    match &r.source {
        SourceLocation::PublicHttps { url } if https(url) => {}
        SourceLocation::HostLocalRef { reference } if token(reference) => {}
        _ => return Err(invalid("invalid citation or opaque host reference")),
    }
    match &r.acquisition {
        AcquisitionReceipt::CitationOnly { consulted_date } if date(consulted_date) => {}
        AcquisitionReceipt::Bytes {
            acquired_utc,
            media_type,
            bytes,
            sha256,
            ..
        } => {
            if *bytes > MAX_CONTENT {
                return Err(limit("declared source byte count exceeds limit"));
            }
            if *bytes == 0
                || !(utc(acquired_utc) || date(acquired_utc))
                || !media(media_type)
                || !sha(sha256)
            {
                return Err(invalid("invalid byte acquisition declaration"));
            }
        }
        _ => return Err(invalid("invalid acquisition declaration")),
    }
    match &r.rights {
        RightsStatement::Unknown => {}
        RightsStatement::CitationFactsOnly { basis_url } if https(basis_url) => {}
        RightsStatement::DeclaredLicense {
            identifier,
            basis_url,
            attribution,
            scope_note,
        } if text(identifier, 128)
            && https(basis_url)
            && text(attribution, 1024)
            && text(scope_note, 1024) => {}
        _ => return Err(invalid("invalid source rights declaration")),
    }
    let mut ids = BTreeSet::new();
    for c in &r.claims {
        if !token(&c.claim_id)
            || !ids.insert(c.claim_id.as_str())
            || !text(&c.locator, 1024)
            || !text(&c.precision_note, 1024)
            || (matches!(&r.acquisition, AcquisitionReceipt::CitationOnly { .. })
                && c.status == ClaimState::ObservedBytes)
        {
            return Err(invalid(
                "invalid, duplicate, or inapplicable claim declaration",
            ));
        }
    }
    let encoded = serde_json::to_vec(r).map_err(|_| invalid("invalid source receipt encoding"))?;
    if encoded.len() > MAX_JSON {
        return Err(limit("source receipt exceeds JSON budget"));
    }
    Ok(())
}
pub fn parse_source_receipt(raw: &str) -> Result<SourceReceipt> {
    if raw.len() > MAX_JSON {
        return Err(limit("source receipt exceeds JSON budget"));
    }
    let Named(r) = serde_json::from_str::<Named<SourceReceipt>>(raw)
        .map_err(|_| invalid("strict source receipt JSON required"))?;
    validate_source_receipt(&r)?;
    Ok(r)
}
/// Comparison to declared digest only; no factual truth, license or authority.
pub fn verify_supplied_bytes(r: &SourceReceipt, supplied: Option<&[u8]>) -> Result<ByteCheck> {
    validate_source_receipt(r)?;
    let Some(data) = supplied else {
        return Ok(ByteCheck::DeclaredOnly);
    };
    if data.len() as u64 > MAX_CONTENT {
        return Err(limit("supplied source exceeds byte budget"));
    }
    match &r.acquisition {
        AcquisitionReceipt::CitationOnly { .. } => {
            Err(invalid("citation-only receipt does not bind source bytes"))
        }
        AcquisitionReceipt::Bytes { bytes, sha256, .. } => {
            if data.len() as u64 != *bytes || digest(data) != *sha256 {
                return Err(invalid("supplied content length or digest mismatch"));
            }
            Ok(ByteCheck::ByteIdentityMatches)
        }
    }
}
pub fn validate_derivation_receipt(d: &DerivationReceipt, parent: &SourceReceipt) -> Result<()> {
    validate_source_receipt(parent)?;
    if d.schema != DERIVATION_RECEIPT_SCHEMA
        || d.parent_source_id != parent.source_id
        || !sha(&d.parent_sha256)
        || !sha(&d.output_sha256)
        || !text(&d.tool_version, 256)
        || !text(&d.operation, 1024)
        || !token(&d.disposition_ref)
        || d.error_bound_ref.as_ref().is_some_and(|s| !token(s))
    {
        return Err(invalid("invalid derivation declaration"));
    }
    match &parent.acquisition {
        AcquisitionReceipt::Bytes { sha256, .. } if sha256 == &d.parent_sha256 => Ok(()),
        _ => Err(invalid(
            "derivation parent does not bind declared source digest",
        )),
    }
}
pub fn parse_derivation_receipt(raw: &str, parent: &SourceReceipt) -> Result<DerivationReceipt> {
    if raw.len() > MAX_JSON {
        return Err(limit("derivation receipt exceeds JSON budget"));
    }
    let Named(d) = serde_json::from_str::<Named<DerivationReceipt>>(raw)
        .map_err(|_| invalid("strict derivation receipt JSON required"))?;
    validate_derivation_receipt(&d, parent)?;
    Ok(d)
}
#[cfg(test)]
mod tests {
    use super::*;
    const CAD: &[u8] = include_bytes!("../../benchmarks/wish/public-cad/sample-plan.dxf");
    const OSM: &[u8] =
        include_bytes!("../../benchmarks/wish/real-site-marseille/buildings-subset.osm");
    fn cad() -> SourceReceipt {
        SourceReceipt {
            schema: SOURCE_RECEIPT_SCHEMA.into(),
            source_id: "public-cad".into(),
            publisher: "FreeDXFViewer".into(),
            title: "Apartment floor plan".into(),
            source: SourceLocation::PublicHttps {
                url: "https://freedxfviewer.com/sample-dxf-files/".into(),
            },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-21".into(),
                media_type: "application/dxf".into(),
                bytes: 8621,
                sha256: "f7fc066e7941d71fe3b1a6a74d5d113e3e7fc1efab911e29511de1777ceaac60".into(),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::DeclaredLicense {
                identifier: "CC0-1.0".into(),
                basis_url: "https://freedxfviewer.com/sample-dxf-files/".into(),
                attribution: "FreeDXFViewer sample".into(),
                scope_note: "Author-provided public synthetic test drawing; not a real building"
                    .into(),
            },
            claims: vec![ClaimRef {
                claim_id: "cad-units".into(),
                locator: "HEADER/$INSUNITS".into(),
                status: ClaimState::ObservedBytes,
                precision_note: "Declared units; not measurement".into(),
            }],
        }
    }
    fn osm() -> SourceReceipt {
        let mut r = cad();
        r.source_id = "osm-subset".into();
        r.publisher = "OpenStreetMap contributors".into();
        r.title = "Marseille building subset; derived from API response".into();
        r.source = SourceLocation::HostLocalRef {
            reference: "osm-subset-artifact".into(),
        };
        r.acquisition = AcquisitionReceipt::Bytes {
            acquired_utc: "2026-12-21".into(),
            media_type: "application/xml".into(),
            bytes: 50722,
            sha256: "de92a3d663553a61c3eca8e5a2473f4b1fffc76ad674e3fe8a1c3d912c4131ba".into(),
            retention: Retention::AvailableForLocalRecheck,
        };
        r.rights = RightsStatement::DeclaredLicense {
            identifier: "ODbL-1.0".into(),
            basis_url: "https://www.openstreetmap.org/copyright".into(),
            attribution: "© OpenStreetMap contributors".into(),
            scope_note: "Derived subset, not the original full API response".into(),
        };
        r.claims.clear();
        r
    }
    #[test]
    fn actual_public_payloads() {
        for (r, data) in [(cad(), CAD), (osm(), OSM)] {
            let raw = serde_json::to_string(&r).unwrap();
            let parsed = parse_source_receipt(&raw).unwrap();
            assert_eq!(parsed, r);
            assert_eq!(
                verify_supplied_bytes(&parsed, None).unwrap(),
                ByteCheck::DeclaredOnly
            );
            assert_eq!(
                verify_supplied_bytes(&parsed, Some(data)).unwrap(),
                ByteCheck::ByteIdentityMatches
            );
            let mut changed = data.to_vec();
            changed[0] ^= 1;
            assert!(verify_supplied_bytes(&parsed, Some(&changed)).is_err());
            assert!(verify_supplied_bytes(&parsed, Some(&data[..data.len() - 1])).is_err());
        }
    }
    #[test]
    fn citation_is_not_a_byte_receipt() {
        let mut r = cad();
        r.source_id = "flc".into();
        r.publisher = "Fondation Le Corbusier".into();
        r.title = "Unité d’habitation, Marseille".into();
        r.source=SourceLocation::PublicHttps{url:"https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/".into()};
        r.acquisition = AcquisitionReceipt::CitationOnly {
            consulted_date: "2026-12-21".into(),
        };
        r.rights = RightsStatement::CitationFactsOnly {
            basis_url: "https://www.fondationlecorbusier.fr/".into(),
        };
        r.claims = vec![ClaimRef {
            claim_id: "flc-length".into(),
            locator: "Project: reported length".into(),
            status: ClaimState::Reported,
            precision_note: "135 m nominal; not survey".into(),
        }];
        assert_eq!(
            verify_supplied_bytes(&r, None).unwrap(),
            ByteCheck::DeclaredOnly
        );
        assert!(verify_supplied_bytes(&r, Some(b"135 m")).is_err());
        let mut v = serde_json::to_value(&r).unwrap();
        v["acquisition"]["sha256"] = serde_json::json!("0".repeat(64));
        assert!(parse_source_receipt(&v.to_string()).is_err());
    }
    #[test]
    fn strict_fields_and_bounds() {
        let raw = serde_json::to_string(&cad()).unwrap();
        for s in [
            raw.replacen("\"bytes\":8621", "\"bytes\":8621,\"bytes\":8621", 1),
            raw.replacen("\"bytes\":8621", "\"bytes\":8621,\"authorized\":true", 1),
            raw.replacen("\"bytes\":8621", "\"bytes\":\"8621\"", 1),
            raw.replacen("\"bytes\":8621", "\"bytes\":8621.0", 1),
            raw.replacen("\"bytes\":8621", "\"bytes\":67108865", 1),
        ] {
            assert!(parse_source_receipt(&s).is_err(), "accepted {s}");
        }
        assert!(parse_source_receipt(&" ".repeat(MAX_JSON + 1)).is_err());
        assert!(parse_source_receipt("[]").is_err());
        let mut v = serde_json::to_value(cad()).unwrap();
        v["claims"][0] = serde_json::json!(["id", "locator", "reported", "nominal"]);
        assert!(parse_source_receipt(&v.to_string()).is_err());
        let mut r = cad();
        r.claims.push(r.claims[0].clone());
        assert!(validate_source_receipt(&r).is_err());
        r = cad();
        r.source = SourceLocation::HostLocalRef {
            reference: "../source.dxf".into(),
        };
        assert!(validate_source_receipt(&r).is_err());
        r = cad();
        if let AcquisitionReceipt::Bytes { sha256, .. } = &mut r.acquisition {
            *sha256 = sha256.to_ascii_uppercase();
        }
        assert!(validate_source_receipt(&r).is_err());
    }
    #[test]
    fn derivation_has_parent_identity_not_authority() {
        let r = cad();
        let d = DerivationReceipt {
            schema: DERIVATION_RECEIPT_SCHEMA.into(),
            parent_source_id: r.source_id.clone(),
            parent_sha256: digest(CAD),
            output_sha256: digest(b"diagnostic"),
            tool_version: "inventory-v1".into(),
            operation: "read-only inventory".into(),
            disposition_ref: "excluded-records".into(),
            error_bound_ref: None,
        };
        let raw = serde_json::to_string(&d).unwrap();
        assert_eq!(parse_derivation_receipt(&raw, &r).unwrap(), d);
        let mut other = r.clone();
        other.source_id = "other".into();
        assert!(validate_derivation_receipt(&d, &other).is_err());
        let mut bad = d;
        bad.parent_sha256 = digest(b"other bytes");
        assert!(validate_derivation_receipt(&bad, &r).is_err());
    }
}
