//! Official registry identity is not building measurement or source document scope.
use crate::{
    agent_loop::hash,
    request::strict_json_bounded_depth,
    source_receipt::{
        verify_supplied_bytes, AcquisitionReceipt, ByteCheck, SourceLocation, SourceReceipt,
    },
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
const MAX_RECORD: usize = 256 * 1024;
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn marker(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control) && !s.trim().is_empty()
}
fn decimal(s: &str) -> bool {
    (1..=9).contains(&s.len()) && s.as_bytes()[0] != b'0' && s.bytes().all(|b| b.is_ascii_digit())
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn exact_alias(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn aliases_match(official: &str, aliases: &[&str]) -> bool {
    let norm = exact_alias(official);
    let pair = official
        .strip_suffix(')')
        .and_then(|s| s.split_once(" ("))
        .filter(|(a, b)| {
            !a.is_empty() && !b.is_empty() && !a.contains(['(', ')']) && !b.contains(['(', ')'])
        });
    aliases.iter().any(|a| {
        let a = exact_alias(a);
        a == norm || pair.is_some_and(|(l, r)| a == exact_alias(l) || a == exact_alias(r))
    })
}
pub(crate) struct WikiSubject<'a> {
    pub qid: &'a str,
    pub wikidata_revision: u64,
    pub candidate_report_sha256: &'a str,
    pub is_building: bool,
    pub name_aliases: &'a [&'a str],
    pub unesco_claims: &'a [&'a str],
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum ScopeKind {
    RegisteredProperty,
    RegisteredComponent,
}
#[derive(Debug, Serialize)]
pub struct SubjectScope {
    schema: &'static str,
    original_goal_sha256: String,
    candidate_report_sha256: String,
    qid: String,
    wikidata_revision: u64,
    kind: ScopeKind,
    official_id: String,
    component_id: Option<String>,
    official_uuid: String,
    inscription_year: u16,
    official_name: String,
    official_snapshot_sha256: String,
    source_id: String,
    official_location_lon_lat: [f64; 2],
    site_country_codes: Vec<String>,
    authority_scope: &'static str,
    building_measurement_verified: bool,
    numeric_document_association_verified: bool,
    execution_authorized: bool,
}
impl SubjectScope {
    pub(crate) fn original_goal_sha256(&self) -> &str {
        &self.original_goal_sha256
    }
    pub fn fingerprint(&self) -> String {
        hash(&serde_json::to_vec(self).expect("validated scope serializes"))
    }
}
pub(crate) fn unesco_record_url(property: &str) -> Result<String> {
    if !decimal(property) {
        return Err(bad("invalid UNESCO property identifier"));
    }
    Ok(format!("https://data.unesco.org/api/explore/v2.1/catalog/datasets/whc001/records?where=id_no%20%3D%20%22{property}%22&limit=2"))
}
fn valid_component(s: &str, property: &str) -> bool {
    let Some(end) = s.strip_prefix(property) else {
        return false;
    };
    let Some((revision, suffix)) = end.split_once('-') else {
        return false;
    };
    matches!(revision, "" | "rev" | "bis" | "ter")
        && suffix.len() == 3
        && suffix.bytes().all(|b| b.is_ascii_digit())
        && suffix != "000"
}
#[derive(Debug)]
pub(crate) struct OfficialUnescoRecord {
    pub(crate) uuid: String,
    pub(crate) year: u16,
    pub(crate) countries: Vec<String>,
    pub(crate) entries: Vec<Value>,
    row: Value,
}
pub(crate) fn parse_unesco_record(
    property: &str,
    receipt: &SourceReceipt,
    raw: &[u8],
) -> Result<OfficialUnescoRecord> {
    let url = unesco_record_url(property)?;
    if raw.len() > MAX_RECORD
        || !matches!(&receipt.source,SourceLocation::PublicHttps{url:u}if u==&url)
        || !matches!(&receipt.acquisition,AcquisitionReceipt::Bytes{media_type,..}if media_type=="application/json")
        || verify_supplied_bytes(receipt, Some(raw))? != ByteCheck::ByteIdentityMatches
    {
        return Err(bad(
            "official fixed endpoint and byte-bound JSON response required",
        ));
    }
    let data = strict_json_bounded_depth(raw, MAX_RECORD, 32)
        .map_err(|_| bad("invalid UNESCO record JSON"))?;
    let row = data["results"]
        .as_array()
        .filter(|r| data["total_count"].as_u64() == Some(1) && r.len() == 1)
        .and_then(|r| r.first())
        .filter(|r| {
            r.is_object()
                && r["id_no"] == property
                && r["category_id"].as_u64() == Some(1)
                && r.get("date_end").is_some_and(Value::is_null)
        })
        .ok_or_else(|| bad("no unique active official cultural property"))?;
    let uuid = row["uuid"]
        .as_str()
        .filter(|s| {
            s.len() == 36
                && s.bytes().enumerate().all(|(i, b)| {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
                    }
                })
        })
        .ok_or_else(|| bad("missing official record UUID"))?;
    let year = row["date_inscribed"]
        .as_str()
        .filter(|s| s.len() == 4)
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|y| *y >= 1972)
        .ok_or_else(|| bad("invalid inscription year"))?;
    let countries = row["iso_codes"]
        .as_array()
        .filter(|r| (1..=64).contains(&r.len()))
        .ok_or_else(|| bad("official property country list absent"))?
        .iter()
        .map(|r| {
            r.as_str()
                .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase()))
                .map(str::to_owned)
                .ok_or_else(|| bad("invalid country code"))
        })
        .collect::<Result<Vec<_>>>()?;
    let listing = row["components_list"]
        .as_str()
        .ok_or_else(|| bad("official component payload absent"))?;
    let v = strict_json_bounded_depth(listing.as_bytes(), 96 * 1024, 12)
        .map_err(|_| bad("invalid embedded UNESCO component list"))?;
    let entries = v
        .as_array()
        .filter(|a| {
            (1..=512).contains(&a.len()) && Some(a.len() as u64) == row["components_count"].as_u64()
        })
        .ok_or_else(|| bad("official component inventory count differs"))?;
    let mut refs = BTreeSet::new();
    for e in entries {
        if !e.is_object()
            || !e["ref"]
                .as_str()
                .is_some_and(|r| marker(r, 64) && refs.insert(r))
        {
            return Err(bad(
                "unexpected duplicate or invalid official component reference",
            ));
        }
    }
    Ok(OfficialUnescoRecord {
        uuid: uuid.into(),
        year,
        countries,
        entries: entries.to_vec(),
        row: row.clone(),
    })
}
pub(crate) fn official_registry_candidate(
    property: &str,
    receipt: &SourceReceipt,
    raw: &[u8],
) -> Result<Value> {
    let r = parse_unesco_record(property, receipt, raw)?;
    let singleton = r.entries.len() == 1 && r.entries[0]["ref"] == property;
    let titles = [
        "name_en", "name_fr", "name_es", "name_ru", "name_ar", "name_zh",
    ]
    .into_iter()
    .filter_map(|k| r.row[k].as_str())
    .filter(|v| marker(v, 512))
    .collect::<Vec<_>>();
    Ok(
        serde_json::json!({"schema":"tomoai.official-registry-record/1","state":"official_record_retrieved",
        "registry":"unesco_whc001","official_property_id":property,"official_uuid":r.uuid,
        "inscription_year":r.year,"country_codes":r.countries,"titles":titles,
        "scope":if singleton {"property_singleton_candidate"}else{"parent_property"},
        "component_count":r.entries.len(),"selected_component_id":null,
        "registry_bytes_read":true,"identity_verified":false,"rights_verified":false,
        "measurement_verified":false,"source_material_acquired":false,"execution_authorized":false,
        "source_receipt":receipt}),
    )
}
pub(crate) fn bind_unesco_subject(
    wiki: WikiSubject<'_>,
    goal_sha: &str,
    property: &str,
    component: Option<&str>,
    receipt: &SourceReceipt,
    raw: &[u8],
) -> Result<SubjectScope> {
    if !wiki.is_building
        || !wiki.qid.strip_prefix('Q').is_some_and(decimal)
        || wiki.wikidata_revision == 0
        || !sha(goal_sha)
        || !sha(wiki.candidate_report_sha256)
        || !(1..=12).contains(&wiki.name_aliases.len())
        || wiki.name_aliases.iter().any(|s| !marker(s, 256))
        || component.is_some_and(|c| !valid_component(c, property))
    {
        return Err(bad(
            "building candidate, official subject or ledger identity invalid",
        ));
    }
    let claims = wiki.unesco_claims.iter().copied().collect::<BTreeSet<_>>();
    if claims.len() != 1
        || !claims
            .iter()
            .any(|&c| c == property || Some(c) == component)
    {
        return Err(bad("missing or conflicting Wikidata UNESCO index"));
    }
    let OfficialUnescoRecord {
        uuid,
        year,
        countries,
        entries,
        row,
    } = parse_unesco_record(property, receipt, raw)?;
    let exact = component.unwrap_or(property);
    if component.is_none() && (entries.len() != 1 || entries[0]["ref"] != property) {
        return Err(bad(
            "serial property or differently keyed singleton requires explicit component",
        ));
    }
    let entry = entries
        .iter()
        .find(|e| e["ref"] == exact)
        .ok_or_else(|| bad("requested historical or nonexistent component ID"))?;
    let name = entry["name"]
        .as_str()
        .filter(|n| marker(n, 512))
        .ok_or_else(|| bad("missing official component name"))?;
    let mut match_name = aliases_match(name, wiki.name_aliases);
    if component.is_none() {
        match_name |= [
            "name_en", "name_fr", "name_es", "name_ru", "name_ar", "name_zh",
        ]
        .iter()
        .filter_map(|k| row[*k].as_str())
        .filter(|v| marker(v, 512))
        .any(|v| aliases_match(v, wiki.name_aliases));
    }
    if !match_name {
        return Err(bad(
            "official building/component identifiable name not confirmed",
        ));
    }
    let xy = [
        entry["longitude"]
            .as_f64()
            .filter(|v| (-180.0..=180.0).contains(v))
            .ok_or_else(|| bad("official longitude absent/out of range"))?,
        entry["latitude"]
            .as_f64()
            .filter(|v| (-90.0..=90.0).contains(v))
            .ok_or_else(|| bad("official latitude absent/out of range"))?,
    ];
    Ok(SubjectScope {
        schema: "tomoai.reference-subject-scope/1",
        original_goal_sha256: goal_sha.into(),
        candidate_report_sha256: wiki.candidate_report_sha256.into(),
        qid: wiki.qid.into(),
        wikidata_revision: wiki.wikidata_revision,
        kind: if component.is_some() {
            ScopeKind::RegisteredComponent
        } else {
            ScopeKind::RegisteredProperty
        },
        official_id: property.into(),
        component_id: component.map(str::to_owned),
        official_uuid: uuid.into(),
        inscription_year: year,
        official_name: name.into(),
        official_snapshot_sha256: hash(raw),
        source_id: receipt.source_id.clone(),
        official_location_lon_lat: xy,
        site_country_codes: countries,
        authority_scope: "official_record_identity_only_not_building_extent",
        building_measurement_verified: false,
        numeric_document_association_verified: false,
        execution_authorized: false,
    })
}
pub fn bind_identity_candidate(
    candidate: &crate::reference_identity::IdentityCandidate,
    report_sha: &str,
    goal_sha: &str,
    property: &str,
    component: Option<&str>,
    receipt: &SourceReceipt,
    raw: &[u8],
) -> Result<SubjectScope> {
    use crate::reference_identity::{IdentityKind, IdentitySite, RegistryKind};
    if candidate
        .registry_conflicts
        .contains(&RegistryKind::UnescoWorldHeritage)
    {
        return Err(bad("conflicting Wikidata UNESCO claims"));
    }
    let aliases = candidate
        .sitelinks
        .iter()
        .filter(|s| s.site != IdentitySite::Commons)
        .map(|s| s.title.as_str())
        .collect::<Vec<_>>();
    let claims = candidate
        .registry_claims
        .iter()
        .filter(|c| c.registry == RegistryKind::UnescoWorldHeritage)
        .map(|c| c.identifier.as_str())
        .collect::<Vec<_>>();
    bind_unesco_subject(
        WikiSubject {
            qid: candidate
                .qid
                .as_deref()
                .ok_or_else(|| bad("canonical candidate QID missing"))?,
            wikidata_revision: candidate
                .wikidata_lastrevid
                .ok_or_else(|| bad("Wikidata revision missing"))?,
            candidate_report_sha256: report_sha,
            is_building: candidate.kind == IdentityKind::Building,
            name_aliases: &aliases,
            unesco_claims: &claims,
        },
        goal_sha,
        property,
        component,
        receipt,
        raw,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::source_receipt::{Retention, RightsStatement};
    use serde_json::json;
    const GOAL: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const CATALOG: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    fn receipt(id: &str, raw: &[u8]) -> SourceReceipt {
        SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: "official-unesco".into(),
            publisher: "UNESCO".into(),
            title: "Bound official corpus response".into(),
            source: SourceLocation::PublicHttps {
                url: unesco_record_url(id).unwrap(),
            },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-22".into(),
                media_type: "application/json".into(),
                bytes: raw.len() as u64,
                sha256: hash(raw),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        }
    }
    fn wiki<'a>(aliases: &'a [&'a str], claims: &'a [&'a str]) -> WikiSubject<'a> {
        WikiSubject {
            qid: "Q712",
            wikidata_revision: 123,
            candidate_report_sha256: CATALOG,
            is_building: true,
            name_aliases: aliases,
            unesco_claims: claims,
        }
    }
    fn row(id: &str, name: &str, parts: &[(&str, &str)]) -> Vec<u8> {
        let entries = parts
            .iter()
            .map(|(name, id)| json!({"name":name,"ref":id,"latitude":50.0,"longitude":2.0}))
            .collect::<Vec<_>>();
        serde_json::to_vec(&json!({"total_count":1,"results":[{"id_no":id,"uuid":"518092a5-4ae1-572f-982d-1b95cca62e3e","name_en":name,"date_inscribed":"2000","date_end":null,"category_id":1,"iso_codes":["NL"],"components_count":parts.len(),"components_list":serde_json::to_string(&entries).unwrap()}]})).unwrap()
    }
    pub(crate) fn synthetic_scope_for_goal(goal_sha: &str) -> SubjectScope {
        let b = row("120", "The House", &[("The House", "120")]);
        bind_unesco_subject(
            wiki(&["The House"], &["120"]),
            goal_sha,
            "120",
            None,
            &receipt("120", &b),
            &b,
        )
        .unwrap()
    }
    #[test]
    fn official_catalog_record_never_selects_component_or_confers_identity() {
        let b = row(
            "120",
            "Shared site",
            &[("first", "120-001"), ("second", "120-002")],
        );
        let r = receipt("120", &b);
        let got = official_registry_candidate("120", &r, &b).unwrap();
        assert_eq!(got["scope"], "parent_property");
        assert_eq!(got["component_count"], 2);
        assert!(got["selected_component_id"].is_null());
        for key in [
            "identity_verified",
            "rights_verified",
            "measurement_verified",
            "source_material_acquired",
            "execution_authorized",
        ] {
            assert_eq!(got[key], false);
        }
        assert!(official_registry_candidate("121", &r, &b).is_err());
        let single = row("120", "One site", &[("One site", "120")]);
        assert_eq!(
            official_registry_candidate("120", &receipt("120", &single), &single).unwrap()["scope"],
            "property_singleton_candidate"
        );
    }

    #[test]
    fn official_singleton_corroborates_exact_cross_language_alias_not_measurement() {
        let b = row(
            "120",
            "Het Huis (The House)",
            &[("Het Huis (The House)", "120")],
        );
        let r = receipt("120", &b);
        let scope =
            bind_unesco_subject(wiki(&["The House"], &["120"]), GOAL, "120", None, &r, &b).unwrap();
        let result = serde_json::to_value(&scope).unwrap();
        assert_eq!(result["kind"], "registered_property");
        assert_eq!(result["building_measurement_verified"], false);
        assert_eq!(result["numeric_document_association_verified"], false);
        assert_eq!(scope.fingerprint().len(), 64);
        assert!(bind_unesco_subject(wiki(&["Huis"], &["120"]), GOAL, "120", None, &r, &b).is_err());
    }
    #[test]
    fn parent_old_component_and_conflicting_index_cannot_mint_current_scope() {
        let b = row(
            "121",
            "Architectural Ensemble",
            &[("Third House", "121rev-001"), ("First Tower", "121rev-002")],
        );
        let r = receipt("121", &b);
        assert!(
            bind_unesco_subject(wiki(&["Third House"], &["121"]), GOAL, "121", None, &r, &b)
                .is_err()
        );
        assert!(bind_unesco_subject(
            wiki(&["Third House"], &["121"]),
            GOAL,
            "121",
            Some("121-001"),
            &r,
            &b
        )
        .is_err());
        assert!(bind_unesco_subject(
            wiki(&["Third House"], &["121"]),
            GOAL,
            "121",
            Some("121rev-002"),
            &r,
            &b
        )
        .is_err());
        assert!(bind_unesco_subject(
            wiki(&["Third House"], &["121", "122"]),
            GOAL,
            "121",
            Some("121rev-001"),
            &r,
            &b
        )
        .is_err());
        let s = bind_unesco_subject(
            wiki(&["Third House"], &["121"]),
            GOAL,
            "121",
            Some("121rev-001"),
            &r,
            &b,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(s).unwrap()["component_id"],
            "121rev-001"
        );
    }
    #[test]
    fn exact_endpoint_bytes_and_bounded_unique_json_required() {
        let b = row("120", "The House", &[("The House", "120")]);
        let r = receipt("120", &b);
        let mut tampered = b.clone();
        tampered.push(b' ');
        assert!(bind_unesco_subject(
            wiki(&["The House"], &["120"]),
            GOAL,
            "120",
            None,
            &r,
            &tampered
        )
        .is_err());
        let mut wrong = r.clone();
        wrong.source = SourceLocation::PublicHttps {
            url: "https://example.org/copy.json".into(),
        };
        assert!(bind_unesco_subject(
            wiki(&["The House"], &["120"]),
            GOAL,
            "120",
            None,
            &wrong,
            &b
        )
        .is_err());
        let duplicate = row(
            "120",
            "The House",
            &[("The House", "120"), ("The House", "120")],
        );
        assert!(bind_unesco_subject(
            wiki(&["The House"], &["120"]),
            GOAL,
            "120",
            None,
            &receipt("120", &duplicate),
            &duplicate
        )
        .is_err());
    }
}
