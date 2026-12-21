//! Descriptive reference evidence, not authorization or verified measurement.
use crate::types::{ErrorCode, Fault, Result};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use std::{collections::BTreeSet, fmt, marker::PhantomData};
pub const REFERENCE_EVIDENCE_SCHEMA: &str = "tomoai.reference-evidence/1";
const MAX_BYTES: usize = 128 * 1024;
const MAX_CLAIMS: usize = 64;
const MAX_MM: u64 = 1_000_000_000;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvelopeAxis {
    Length,
    Width,
    Height,
}
impl EnvelopeAxis {
    fn index(self) -> usize {
        match self {
            Self::Length => 0,
            Self::Width => 1,
            Self::Height => 2,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourcePrecision {
    ReportedNominal,
    MeasuredWithResolutionMm(u64),
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    Observed,
    Reported,
    Derived,
    Assumed,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceCitation {
    pub url: String,
    pub title: String,
    pub retrieved_date: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DimensionClaim {
    pub claim_id: String,
    pub axis: EnvelopeAxis,
    pub value_mm: u64,
    pub precision: SourcePrecision,
    pub status: EvidenceStatus,
    #[serde(deserialize_with = "named")]
    pub source: SourceCitation,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReferenceEvidence {
    pub schema: String,
    pub subject: String,
    #[serde(deserialize_with = "named_rows")]
    pub claims: Vec<DimensionClaim>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvelopeScope {
    ConceptualRectangularEnvelope,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingDetail {
    ActualForm,
    MeasurementDatum,
    BuildingLevels,
    InteriorDimensions,
    Facade,
    ColumnGrid,
    Openings,
    SourceRights,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NominalEnvelopeProposal {
    pub subject: String,
    pub dimensions_mm: [u64; 3],
    pub claim_ids: [String; 3],
    pub scope: EnvelopeScope,
    pub missing_details: Vec<MissingDetail>,
}
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named evidence record")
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
fn text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
// Check narrow HTTPS citation syntax only. Never dereference or infer trust.
fn citation_url(s: &str) -> bool {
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
pub fn validate_reference_evidence(e: &ReferenceEvidence) -> Result<()> {
    if e.schema != REFERENCE_EVIDENCE_SCHEMA || !text(&e.subject, 512) {
        return Err(invalid("参考证据版本或主题无效"));
    }
    if e.claims.len() > MAX_CLAIMS {
        return Err(Fault::new(ErrorCode::LimitExceeded, "参考证据条数超限"));
    }
    let mut ids = BTreeSet::new();
    for c in &e.claims {
        if c.claim_id.is_empty()
            || c.claim_id.len() > 128
            || !c
                .claim_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            || !ids.insert(c.claim_id.as_str())
            || !(1..=MAX_MM).contains(&c.value_mm)
            || !citation_url(&c.source.url)
            || !text(&c.source.title, 512)
            || !date(&c.source.retrieved_date)
            || matches!(c.precision,SourcePrecision::MeasuredWithResolutionMm(r) if !(1..=MAX_MM).contains(&r))
            || (matches!(c.status, EvidenceStatus::Derived | EvidenceStatus::Assumed)
                && matches!(c.precision, SourcePrecision::MeasuredWithResolutionMm(_)))
        {
            return Err(invalid("尺寸证据、引用、日期、精度或 claim ID 无效"));
        }
    }
    Ok(())
}
pub fn parse_reference_evidence(raw: &str) -> Result<ReferenceEvidence> {
    if raw.len() > MAX_BYTES {
        return Err(Fault::new(ErrorCode::LimitExceeded, "参考证据字节超限"));
    }
    let Named(e) = serde_json::from_str::<Named<ReferenceEvidence>>(raw)
        .map_err(|_| invalid("需要严格命名的参考证据 JSON"))?;
    validate_reference_evidence(&e)?;
    Ok(e)
}
/// Produces only a nominal rectangular envelope in length/width/height order.
/// Direct claims are caller-reported data, not verified acquisition or survey.
/// This does not prove that the real building occupies or lies inside the box.
pub fn propose_nominal_envelope(e: &ReferenceEvidence) -> Result<NominalEnvelopeProposal> {
    validate_reference_evidence(e)?;
    let mut axes: [Option<&DimensionClaim>; 3] = [None, None, None];
    for c in &e.claims {
        if !matches!(
            c.status,
            EvidenceStatus::Observed | EvidenceStatus::Reported
        ) {
            continue;
        }
        let slot = &mut axes[c.axis.index()];
        if let Some(old) = *slot {
            if old.value_mm != c.value_mm {
                return Err(Fault::new(
                    ErrorCode::Unsupported,
                    "直接尺寸证据冲突，包络尚不可提议",
                ));
            }
            if old.claim_id <= c.claim_id {
                continue;
            }
        }
        *slot = Some(c);
    }
    let [Some(l), Some(w), Some(h)] = axes else {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "缺少直接报告的长宽高证据，拒绝猜测",
        ));
    };
    use MissingDetail::*;
    Ok(NominalEnvelopeProposal {
        subject: e.subject.clone(),
        dimensions_mm: [l.value_mm, w.value_mm, h.value_mm],
        claim_ids: [l.claim_id.clone(), w.claim_id.clone(), h.claim_id.clone()],
        scope: EnvelopeScope::ConceptualRectangularEnvelope,
        missing_details: vec![
            ActualForm,
            MeasurementDatum,
            BuildingLevels,
            InteriorDimensions,
            Facade,
            ColumnGrid,
            Openings,
            SourceRights,
        ],
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> ReferenceEvidence {
        let source=SourceCitation{url:"https://www.fondationlecorbusier.fr/en/work-architecture/achievements-unite-dhabitation-marseille-france-1945-1952/".into(),title:"Le Corbusier, Unité d’habitation, Marseille, France, 1945-1952".into(),retrieved_date:"2026-12-21".into()};
        ReferenceEvidence {
            schema: REFERENCE_EVIDENCE_SCHEMA.into(),
            subject: "Unité d’habitation, Marseille".into(),
            claims: [
                (EnvelopeAxis::Length, 135000, "flc-length"),
                (EnvelopeAxis::Width, 24000, "flc-width"),
                (EnvelopeAxis::Height, 56000, "flc-height"),
            ]
            .into_iter()
            .map(|(axis, value_mm, id)| DimensionClaim {
                claim_id: id.into(),
                axis,
                value_mm,
                precision: SourcePrecision::ReportedNominal,
                status: EvidenceStatus::Reported,
                source: source.clone(),
            })
            .collect(),
        }
    }
    #[test]
    fn public_report_is_nominal_only() {
        let e = fixture();
        let parsed = parse_reference_evidence(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(e, parsed);
        let p = propose_nominal_envelope(&parsed).unwrap();
        assert_eq!(p.dimensions_mm, [135000, 24000, 56000]);
        assert_eq!(
            p.claim_ids,
            ["flc-length", "flc-width", "flc-height"].map(str::to_owned)
        );
        assert_eq!(p.scope, EnvelopeScope::ConceptualRectangularEnvelope);
        assert_eq!(p.missing_details.len(), 8);
    }
    #[test]
    fn generic_other_dimensions_and_order() {
        let mut e = fixture();
        e.subject = "other building".into();
        e.claims[0].value_mm = 4200;
        e.claims[1].value_mm = 3150;
        e.claims[2].value_mm = 9001;
        e.claims.reverse();
        assert_eq!(
            propose_nominal_envelope(&e).unwrap().dimensions_mm,
            [4200, 3150, 9001]
        );
        let mut extra = e.claims[0].clone();
        extra.claim_id = "aaa".into();
        e.claims.push(extra);
        assert_eq!(propose_nominal_envelope(&e).unwrap().claim_ids[2], "aaa");
    }
    #[test]
    fn gaps_conflicts_and_assumptions_refuse() {
        let mut e = fixture();
        e.claims[2].status = EvidenceStatus::Assumed;
        assert!(propose_nominal_envelope(&e).is_err());
        e.claims[2].status = EvidenceStatus::Derived;
        assert!(propose_nominal_envelope(&e).is_err());
        e.claims[2].status = EvidenceStatus::Reported;
        let mut c = e.claims[2].clone();
        c.claim_id = "other-height".into();
        c.value_mm += 1;
        e.claims.push(c);
        assert!(propose_nominal_envelope(&e).is_err());
    }
    #[test]
    fn rejects_malformed_provenance_and_non_integer_claims() {
        let mut e = fixture();
        e.claims[0].source.url = "https://example.org@evil.org/".into();
        assert!(validate_reference_evidence(&e).is_err());
        e = fixture();
        e.claims[0].source.retrieved_date = "2025-02-29".into();
        assert!(validate_reference_evidence(&e).is_err());
        e = fixture();
        e.claims[1].claim_id = e.claims[0].claim_id.clone();
        assert!(validate_reference_evidence(&e).is_err());
        e = fixture();
        let raw = serde_json::to_string(&e).unwrap();
        for modified in [
            raw.replacen("135000", "135000.1", 1),
            raw.replacen("135000", "\"135000\"", 1),
            raw.replacen(
                "\"valueMm\":135000",
                "\"valueMm\":135000,\"valueMm\":135000",
                1,
            ),
            raw.replacen(
                "\"valueMm\":135000",
                "\"valueMm\":135000,\"writeAuthorized\":true",
                1,
            ),
        ] {
            assert!(parse_reference_evidence(&modified).is_err());
        }
    }
    #[test]
    fn named_records_only() {
        assert!(parse_reference_evidence("[]").is_err());
        let mut v = serde_json::to_value(fixture()).unwrap();
        v["claims"][0]["source"] =
            serde_json::json!(["https://example.org", "Source", "2026-12-21"]);
        assert!(parse_reference_evidence(&v.to_string()).is_err());
    }
}
