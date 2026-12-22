//! Local card-to-asset link review. Never imports geometry, authorizes writes,
//! attests a dimension, examines copyright, or grants any network egress.
use crate::{
    construction_knowledge::KnowledgeSession,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const MAX_SIDECAR: usize = 64 * 1024;
const MAX_ASSET: usize = 8 * 1024 * 1024;

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Format {
    DxfDetail2d,
    Native3dm,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Units {
    Mm,
    Cm,
    M,
    In,
    Ft,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum AssetOrigin {
    IndependentlyAuthored,
    LocalReferenceUnverified,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    /// Signed source coordinate axes (±1=X, ±2=Y, ±3=Z).
    signed_axes: [i8; 3],
    /// Declared source datum in micrometres after unit conversion; never applied here.
    datum_um: [i64; 3],
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Wall,
    Jamb,
    Sill,
    Head,
    Frame,
    Glazing,
    Seal,
    Anchor,
    Fixing,
    Insulation,
    Finish,
    Reference,
    Beam,
    Column,
    Slab,
    Brace,
    Rafter,
    Purlin,
    Stud,
    Foundation,
}
#[derive(Deserialize, Serialize, Clone, Eq, PartialEq, Ord, PartialOrd)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Selector {
    DxfFragment {
        source_ordinal: u32,
        segment_index: u32,
        source_handle: String,
    },
    ArchiveObject {
        object_uuid: String,
    },
    ArchiveOccurrenceLeaf {
        instance_path: Vec<String>,
        object_uuid: String,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Member {
    key: String,
    selector: Selector,
    declared_layer: String,
    role: Role,
    /// Omission is allowed only in quarantine. A formal local review checks
    /// exact membership in the resolved card, not geometric correspondence.
    #[serde(default)]
    card_component_role: Option<String>,
    declared_material_label: Option<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ParameterBasis {
    CardReferenceHint,
    CallerDesignAssumption,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Parameter {
    key: String,
    value_um: Option<i64>,
    allowed_um: [i64; 2],
    basis: ParameterBasis,
    evidence_key: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Side {
    member: String,
    boundary_label: String,
}
#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ContactIntent {
    IntendedTouch,
    ClearanceRequired,
    NoVolumeOverlap,
    BearingTransfer,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Contact {
    a: Side,
    b: Side,
    intent: ContactIntent,
    /// Declared axial normal from side a toward side b, in source axes
    /// before applying the sidecar frame. Never inferred or measured here.
    #[serde(default)]
    source_normal_a_to_b: Option<[i8; 3]>,
    evidence_key: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Link {
    schema: String,
    card_id: String,
    card_canonical_sha256: String,
    asset: Asset,
    frame: Frame,
    members: Vec<Member>,
    parameters: Vec<Parameter>,
    contacts: Vec<Contact>,
    evidence_keys: Vec<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    asset_id: String,
    source_sha256: String,
    source_bytes: usize,
    format: Format,
    declared_units: Units,
    origin: AssetOrigin,
}

fn bad(s: &'static str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn stale(s: &'static str) -> Fault {
    Fault::new(ErrorCode::Stale, s)
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b':'))
}
fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 96 && !s.chars().any(char::is_control)
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s != "00000000-0000-0000-0000-000000000000"
        && s.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_digit() || (b'a'..=b'f').contains(&c)
            }
        })
}
fn frame(x: &Frame) -> bool {
    let a = x.signed_axes;
    let p = a.map(i8::unsigned_abs);
    if !p.iter().all(|i| (1..=3).contains(i)) || p[0] == p[1] || p[0] == p[2] || p[1] == p[2] {
        return false;
    }
    let inversions = usize::from(p[0] > p[1]) + usize::from(p[0] > p[2]) + usize::from(p[1] > p[2]);
    let negative = a.iter().filter(|&&i| i < 0).count();
    (inversions + negative) % 2 == 0
        && x.datum_um
            .iter()
            .all(|&i| i.unsigned_abs() <= 1_000_000_000_000)
}

fn named(v: &Value) -> bool {
    let rows = |field: &str| {
        v[field]
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_object))
    };
    v.is_object()
        && v["asset"].is_object()
        && v["frame"].is_object()
        && ["members", "parameters", "contacts"].into_iter().all(rows)
        && v["members"]
            .as_array()
            .is_some_and(|a| a.iter().all(|m| m["selector"].is_object()))
        && v["contacts"]
            .as_array()
            .is_some_and(|a| a.iter().all(|c| c["a"].is_object() && c["b"].is_object()))
}

fn validate(link: &Link, card: Option<(&str, &str)>, asset: &[u8]) -> Result<()> {
    if link.schema != "tomoai.construction-cad-sidecar/1"
        || !key(&link.card_id)
        || !key(&link.asset.asset_id)
        || !hex(&link.card_canonical_sha256, 64)
        || !hex(&link.asset.source_sha256, 64)
        || !frame(&link.frame)
        || !(1..=128).contains(&link.members.len())
        || link.parameters.len() > 64
        || link.contacts.len() > 128
        || !(1..=64).contains(&link.evidence_keys.len())
        || !(1..=MAX_ASSET).contains(&asset.len())
    {
        return Err(bad("card CAD link schema, frame, identity or byte budget"));
    }
    if card.is_some_and(|(id, sha)| link.card_id != id || link.card_canonical_sha256 != sha)
        || link.asset.source_bytes != asset.len()
        || link.asset.source_sha256 != digest(asset)
    {
        return Err(stale(
            "selected card or asset bytes differ from the sidecar",
        ));
    }
    let mut evidence = BTreeSet::new();
    if !link
        .evidence_keys
        .iter()
        .all(|k| key(k) && evidence.insert(k.as_str()))
    {
        return Err(bad("duplicate or invalid declared evidence key"));
    }
    let mut members = BTreeSet::new();
    let mut selectors = BTreeSet::new();
    for m in &link.members {
        let ok = match &m.selector {
            Selector::DxfFragment {
                source_ordinal,
                segment_index,
                source_handle,
            } => {
                link.asset.format == Format::DxfDetail2d
                    && *source_ordinal > 0
                    && *segment_index <= 65535
                    && (1..=16).contains(&source_handle.len())
                    && source_handle
                        .bytes()
                        .all(|c| c.is_ascii_digit() || (b'A'..=b'F').contains(&c))
            }
            Selector::ArchiveObject { object_uuid } => {
                link.asset.format == Format::Native3dm && uuid(object_uuid)
            }
            Selector::ArchiveOccurrenceLeaf {
                instance_path,
                object_uuid,
            } => {
                link.asset.format == Format::Native3dm
                    && uuid(object_uuid)
                    && (1..=8).contains(&instance_path.len())
                    && instance_path
                        .iter()
                        .map(String::as_str)
                        .collect::<BTreeSet<_>>()
                        .len()
                        == instance_path.len()
                    && instance_path.iter().all(|i| uuid(i) && i != object_uuid)
            }
        };
        if !ok
            || !key(&m.key)
            || !members.insert(m.key.as_str())
            || !selectors.insert(&m.selector)
            || m.card_component_role.as_deref().is_some_and(|r| !key(r))
            || !label(&m.declared_layer)
            || m.declared_material_label
                .as_deref()
                .is_some_and(|m| !label(m))
        {
            return Err(bad("invalid, duplicated, or wrong-format member selector"));
        }
    }
    let mut params = BTreeSet::new();
    for p in &link.parameters {
        let [a, b] = p.allowed_um;
        if !key(&p.key)
            || !params.insert(p.key.as_str())
            || a < 0
            || a >= b
            || b > 1_000_000_000
            || p.value_um.is_some_and(|v| !(a..=b).contains(&v))
            || !evidence.contains(p.evidence_key.as_str())
        {
            return Err(bad("invalid declared parameter value, range or provenance"));
        }
    }
    let mut pairs = BTreeSet::new();
    for c in &link.contacts {
        let cardinal = |n: [i8; 3]| n.iter().map(|a| u16::from(a.unsigned_abs())).sum::<u16>() == 1;
        if c.source_normal_a_to_b.is_some_and(|n| !cardinal(n))
            || (c.intent == ContactIntent::BearingTransfer && c.source_normal_a_to_b.is_none())
        {
            return Err(bad(
                "bearing_transfer requires an explicit signed cardinal source normal",
            ));
        }

        let a = (c.a.member.as_str(), c.a.boundary_label.as_str());
        let b = (c.b.member.as_str(), c.b.boundary_label.as_str());
        if a.0 == b.0
            || !members.contains(a.0)
            || !members.contains(b.0)
            || !key(a.1)
            || !key(b.1)
            || !evidence.contains(c.evidence_key.as_str())
            || !pairs.insert((a.min(b), a.max(b)))
        {
            return Err(bad(
                "contact requires two distinct owned sides and named evidence",
            ));
        }
    }
    Ok(())
}

fn parse(sidecar: &[u8]) -> Result<Link> {
    let v = crate::request::strict_json_bounded_depth(sidecar, MAX_SIDECAR, 24)
        .map_err(|_| bad("invalid bounded card CAD sidecar JSON"))?;
    if !named(&v) {
        return Err(bad("named card CAD sidecar records required"));
    }
    serde_json::from_value(v).map_err(|_| bad("unknown or invalid card CAD link field"))
}

fn receipt(link: &Link, sidecar: &[u8], bound: bool) -> Value {
    json!({"schema":"tomoai.construction-cad-sidecar-review/1",
        "state":if bound {"local_card_asset_bytes_reviewed"} else {"quarantined_card_reference_unverified"},
        "card_id":link.card_id,"declared_card_canonical_sha256":link.card_canonical_sha256,
        "current_host_card_bound":bound,"card_component_role_membership_verified":bound,
        "asset_role_geometry_verified":false,"asset_id":link.asset.asset_id,"asset_sha256":link.asset.source_sha256,
        "sidecar_sha256":digest(sidecar),"declared_format":link.asset.format,
        "declared_units":link.asset.declared_units,"declared_member_count":link.members.len(),
        "declared_contact_count":link.contacts.len(),"declared_parameter_count":link.parameters.len(),
        "pending_native_admission":true,"geometry_imported":false,"contact_geometry_verified":false,
        "units_independently_verified":false,"project_measurement_verified":false,"rights_verified":false,
        "structural_safety_assessed":false,"search_index_authorized":false,
        "execution_authorized":false,"transmission_authorized":false,"provider_calls":0})
}

/// Quarantine admits bounded local sidecar and asset bytes, not a real card
/// identity. Never insert this receipt into production retrieval or a prompt.
pub fn quarantine_local(sidecar: &[u8], asset: &[u8]) -> Result<Value> {
    let link = parse(sidecar)?;
    validate(&link, None, asset)?;
    Ok(receipt(&link, sidecar, false))
}

/// The handle must come from the host's current lookup. No paths, URLs, card
/// bodies or self-asserted import receipts are accepted from an agent.
pub fn review_local(
    session: &KnowledgeSession<'_>,
    current_handle: &str,
    sidecar: &[u8],
    asset: &[u8],
) -> Result<Value> {
    let link = parse(sidecar)?;
    let card = session.resolve(current_handle)?;
    let canonical_card =
        serde_json::to_value(card).map_err(|_| bad("card identity cannot encode"))?;
    let card_bytes =
        serde_json::to_vec(&canonical_card).map_err(|_| bad("card identity cannot encode"))?;
    validate(&link, Some((card.id(), &digest(&card_bytes))), asset)?;
    if link.members.iter().any(|m| {
        m.card_component_role
            .as_deref()
            .is_none_or(|k| !card.has_component_role(k))
    }) {
        return Err(bad(
            "every formal CAD member must bind an exact component role on the selected card",
        ));
    }

    Ok(receipt(&link, sidecar, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn synthetic_card(id_: &str, fig: &str, tags: Value) -> Value {
        json!({"card_id":id_,"title":"Dry facade support sketch","system":"enclosure","assembly_type":"rainscreen","tags":tags,
 "source":{"authors":["Synthetic author"],"book_title":"Synthetic legal fixture, not a publication","edition":"Test edition","year":2026,"publisher":"Fixture publisher","isbn":null,"printed_page":"17","pdf_page_index":22,"pdf_sha256":"a".repeat(64),"figure_detail_id":fig,"citation":"https://example.org/reference-card","rights_status":"lawful_access_original_summary"},
 "application":{"typologies":["test envelope"],"materials":["metal"],"orientation":"vertical","conditions":["concept only"],"exclusions":["no engineered load capacity"]},
 "components":[{"role":"backing","material":"substrate","profile":"rectangle","parameters":[]},{"role":"bracket","material":"metal","profile":"folded","parameters":[{"key":"test-gap","quantity":{"state":"value","basis":"typical_range","original":["1/8","3/4"],"original_unit":"in","canonical":[3175,19050],"canonical_unit":"um"}}]}],
 "relations":[{"from_role":"backing","to_role":"bracket","kind":"support","normal":[0,1,0],"datum":"outer lining","gap_or_offset":{"state":"unspecified","reason":"See engineering review"}}],
 "modeling_strategy":{"operations":["profile","compose_prototype","section_inspection"],"reuse":"reusable component geometry only","construction_order":["backing","bracket"],"inspection_views":["section"]},
 "verification":{"probes":["bearing_area","intersections"],"geometric_limits":[],"qualified_review":["Connection loads not computed"]},
 "limitations":["No project-specific field dimensions, fire rating or weather proof."]})
    }
    fn specimen(asset: &[u8]) -> Value {
        json!({"schema":"tomoai.construction-cad-sidecar/1","card_id":"test-head","card_canonical_sha256":"a".repeat(64),
            "asset":{"asset_id":"detail-test","source_sha256":digest(asset),"source_bytes":asset.len(),"format":"dxf_detail2d","declared_units":"mm",
                "origin":"independently_authored"},
            "frame":{"signed_axes":[1,2,3],"datum_um":[0,0,0]},
            "members":[
                {"key":"wall","selector":{"kind":"dxf_fragment","source_ordinal":1,"segment_index":0,"source_handle":"A0"},"declared_layer":"A-WALL","role":"wall","declared_material_label":null},
                {"key":"head","selector":{"kind":"dxf_fragment","source_ordinal":2,"segment_index":0,"source_handle":"A1"},"declared_layer":"A-HEAD","role":"head","declared_material_label":"concept timber"}],
            "parameters":[{"key":"head-thickness","value_um":null,"allowed_um":[10000,300000],"basis":"card_reference_hint","evidence_key":"example"}],
            "contacts":[{"a":{"member":"wall","boundary_label":"inner"},"b":{"member":"head","boundary_label":"left"},"intent":"intended_touch","evidence_key":"example"}],
            "evidence_keys":["example"]})
    }
    #[test]
    fn synthetic_quarantine_does_not_import_dxf_or_claim_3dm_geometry() {
        let fake = b"fixture bytes deliberately not a DXF or 3DM archive";
        let mut v = specimen(fake);
        let run = |q: &Value| quarantine_local(&serde_json::to_vec(q).unwrap(), fake);
        let r = run(&v).unwrap();
        assert_eq!(r["state"], "quarantined_card_reference_unverified");
        for f in [
            "current_host_card_bound",
            "geometry_imported",
            "project_measurement_verified",
            "rights_verified",
            "search_index_authorized",
            "structural_safety_assessed",
            "execution_authorized",
            "transmission_authorized",
        ] {
            assert_eq!(r[f], false);
        }
        v["asset"]["format"] = json!("native3dm");
        assert!(
            run(&v).is_err(),
            "DXF source selectors are not 3DM occurrence identifiers"
        );
        v["members"][0]["selector"] =
            json!({"kind":"archive_object","object_uuid":"11111111-2222-4333-8444-555555555555"});
        v["members"][1]["selector"] = json!({"kind":"archive_occurrence_leaf","instance_path":["21111111-2222-4333-8444-555555555555"],
            "object_uuid":"31111111-2222-4333-8444-555555555555"});
        assert_eq!(run(&v).unwrap()["geometry_imported"], false);
    }
    #[test]
    fn bundled_dxf_byte_pin_and_two_sided_contract_are_independent_of_import() {
        // Existing independently generated repository fixture, not a DOT3 asset.
        let dxf = include_bytes!("../../tests/fixtures/cad-wall-band/wall-band.dxf");
        let v = specimen(dxf);
        let run =
            |q: &Value, bytes: &[u8]| quarantine_local(&serde_json::to_vec(q).unwrap(), bytes);
        assert_eq!(run(&v, dxf).unwrap()["contact_geometry_verified"], false);
        assert_eq!(run(&v, b"other").unwrap_err().code, ErrorCode::Stale);
        let link = parse(&serde_json::to_vec(&v).unwrap()).unwrap();
        assert!(validate(&link, Some(("different-card", &"a".repeat(64))), dxf).is_err());
        let mut wrong = v.clone();
        wrong["contacts"][0]["b"]["member"] = json!("wall");
        assert!(run(&wrong, dxf).is_err());
        wrong = v.clone();
        wrong["frame"]["signed_axes"] = json!([1, 2, -3]);
        assert!(run(&wrong, dxf).is_err());
        wrong = v;
        wrong["execution_authorized"] = json!(true);
        assert!(run(&wrong, dxf).is_err());
    }
    #[test]
    fn actual_lookup_handle_gates_exact_card_component_roles() {
        use crate::construction_knowledge::{KnowledgeIndex, Lookup, LOOKUP_SCHEMA};
        let mut fixture = synthetic_card("test-head", "T3", json!(["synthetic"]));
        fixture["components"][0]["role"] = json!("column");
        fixture["components"][1]["role"] = json!("beam");
        fixture["relations"][0]["from_role"] = json!("column");
        fixture["relations"][0]["to_role"] = json!("beam");
        fixture["modeling_strategy"]["construction_order"] = json!(["column", "beam"]);
        let raw_card = fixture.to_string() + "\n";
        let index = KnowledgeIndex::ingest_jsonl(raw_card.as_bytes()).unwrap();
        let mut a = KnowledgeSession::new(&index, &"1".repeat(64)).unwrap();
        let mut b = KnowledgeSession::new(&index, &"2".repeat(64)).unwrap();
        let query = Lookup::parse(
            &serde_json::to_vec(&json!({"schema":LOOKUP_SCHEMA,
            "system":null,"assembly_type":"rainscreen","tags":[],"roles":["column"],"top_k":1}))
            .unwrap(),
        )
        .unwrap();
        let ha = a.lookup(&query).unwrap()["hits"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        let hb = b.lookup(&query).unwrap()["hits"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(ha, hb);
        let bytes = b"synthetic declared CAD kind, not native parsed";
        let mut s = specimen(bytes);
        let card = a.resolve(&ha).unwrap();
        s["card_canonical_sha256"] = json!(digest(
            &serde_json::to_vec(&serde_json::to_value(card).unwrap()).unwrap()
        ));
        s["members"][0]["card_component_role"] = json!("column");
        s["members"][1]["card_component_role"] = json!("beam");
        s["members"][0]["role"] = json!("column");
        s["members"][1]["role"] = json!("beam");
        s["contacts"][0]["intent"] = json!("bearing_transfer");
        let raw = |v: &Value| serde_json::to_vec(v).unwrap();
        assert!(quarantine_local(&raw(&s), bytes).is_err());
        s["contacts"][0]["source_normal_a_to_b"] = json!([0, 0, 1]);
        let q = quarantine_local(&raw(&s), bytes).unwrap();
        assert_eq!(q["card_component_role_membership_verified"], false);
        let d = review_local(&a, &ha, &raw(&s), bytes).unwrap();
        assert_eq!(d["card_component_role_membership_verified"], true);
        assert_eq!(d["asset_role_geometry_verified"], false);
        assert_eq!(d["contact_geometry_verified"], false);
        assert_eq!(d["structural_safety_assessed"], false);
        assert_eq!(
            review_local(&b, &ha, &raw(&s), bytes).unwrap_err().code,
            ErrorCode::Stale
        );
        let mut wrong = s.clone();
        wrong["members"][0]["card_component_role"] = json!("Column"); // no search-term normalization
        assert!(quarantine_local(&raw(&wrong), bytes).is_ok());
        assert!(review_local(&a, &ha, &raw(&wrong), bytes).is_err());
        wrong["members"][0]
            .as_object_mut()
            .unwrap()
            .remove("card_component_role");
        assert!(review_local(&a, &ha, &raw(&wrong), bytes).is_err());
        wrong = s.clone();
        wrong["contacts"][0]["source_normal_a_to_b"] = json!([1, 0, 1]);
        assert!(quarantine_local(&raw(&wrong), bytes).is_err());
        let next = a.lookup(&query).unwrap()["hits"][0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_ne!(next, ha);
        assert_eq!(
            review_local(&a, &ha, &raw(&s), bytes).unwrap_err().code,
            ErrorCode::Stale
        );
    }
}
