//! One complete IFC mapping over an actual ordered native append history.
//! Original stage source identities remain authoritative; no rekeying,
//! geometry edits, guessed layer heights or reference-answer data.
use crate::{
    cad2bim_ifc_mapping::{
        actual_explicit_plate_witness, actual_foundation_raft_witness, fault, hash_file,
        prepare_cad2bim_ifc_factorized_mapping, read_json, required, uuid, Cad2bimIfcMapping,
    },
    cad2bim_ifc_opening_exchange::{export_bound, OpeningIfcExport},
    types::{ErrorCode, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize, Serialize, PartialEq)]
pub struct ProgressiveOccurrenceBinding {
    pub component_id: String,
    pub source_body_id: String,
    pub source_object_id: String,
    pub source_instance_path: Vec<String>,
    pub actual_body_id: String,
    pub actual_object_id: String,
    pub actual_instance_path: Vec<String>,
    pub identity_verified: bool,
}
#[derive(Debug, Deserialize)]
pub struct ProgressiveSourceStage {
    pub stage_id: String,
    pub component_draft_path: PathBuf,
    pub component_draft_sha256: String,
    pub checkpoint_path: PathBuf,
    pub checkpoint_sha256: String,
    pub source_collection_sha256: String,
    #[serde(default)]
    pub occurrence_bindings: Vec<ProgressiveOccurrenceBinding>,
}
#[derive(Debug, Deserialize)]
pub struct ProgressiveAppendProof {
    #[serde(alias = "receipt_path")]
    pub path: PathBuf,
    #[serde(alias = "receipt_sha256")]
    pub sha256: String,
    #[serde(default)]
    pub source_checkpoint_sha256: String,
    #[serde(default)]
    pub source_checkpoint_sha256s: Vec<String>,
    pub target_before_sha256: String,
    pub successor_checkpoint_sha256: String,
    pub actual_prior_graph_and_history_preserved: bool,
    #[serde(default)]
    pub successor_checkpoint_path: Option<PathBuf>,
    #[serde(default)]
    pub native_history_transition_context_path: Option<PathBuf>,
    #[serde(default)]
    pub native_history_transition_context_sha256: Option<String>,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct RetiredLogicalComponent {
    pub component_id: String,
    pub stage_id: String,
    pub original_occurrence_bindings: Vec<ProgressiveOccurrenceBinding>,
    pub source_reclassification_evidence: Value,
    pub actual_removed_root_ids: Vec<String>,
}
#[derive(Debug, Deserialize, Serialize)]
pub struct ProgressiveCorrectionProof {
    pub before_checkpoint_sha256: String,
    pub after_checkpoint_sha256: String,
    pub after_checkpoint_path: PathBuf,
    pub receipt_path: PathBuf,
    pub receipt_sha256: String,
    pub command_batch_path: PathBuf,
    pub command_batch_sha256: String,
    pub actual_prior_nonselected_geometry_verified: bool,
    pub actual_removed_root_ids: Vec<String>,
    pub native_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_history_transition_context_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_history_transition_context_sha256: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct ProgressiveComponentReceipt {
    pub schema: String,
    pub native_checkpoint_sha256: String,
    pub native_revision: u64,
    pub native_graph_verified: bool,
    #[serde(default)]
    pub native_checkpoint_schema: Option<String>,
    pub source_stages_unchanged: bool,
    pub actual_native_occurrence_count: usize,
    pub logical_component_count: usize,
    pub stages: Vec<ProgressiveSourceStage>,
    pub append_receipts: Vec<ProgressiveAppendProof>,
    #[serde(default)]
    pub retired_components: Vec<RetiredLogicalComponent>,
    #[serde(default)]
    pub correction_proofs: Vec<ProgressiveCorrectionProof>,
}
fn err(message: impl Into<String>) -> crate::types::Fault {
    fault(ErrorCode::Stale, message)
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| err("actual progressive rows missing"))
}
fn path(base: &Path, p: &Path) -> Result<PathBuf> {
    fs::canonicalize(if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    })
    .map_err(|e| err(e.to_string()))
}
fn pin(base: &Path, p: &Path, sha: &str) -> Result<PathBuf> {
    let file = path(base, p)?;
    if hash_file(&file)? != sha {
        return Err(err("actual progressive source or receipt digest differs"));
    }
    Ok(file)
}
fn strings(v: &Value) -> Result<Vec<String>> {
    rows(v)?
        .iter()
        .map(|x| {
            x.as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| err("actual occurrence path missing"))
        })
        .collect()
}
// A stage-local "level-1" is an allocation label, not physical building
// identity. Only the paired-source pipeline's actual selected scope and datum
// evidence can supply a shared source-level key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PhysicalLevel {
    registration: String,
    sources: Vec<(String, String, String)>,
    key: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct DatumPair {
    receipt_sha256: String,
    architectural_mm: i64,
    structural_mm: i64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct StoreyClaim {
    level: PhysicalLevel,
    role: String,
    basis: String,
    nominal_mm: i64,
    pair: Option<DatumPair>,
    owner_upper: Option<(String, String, i64)>,
}
// A plate's top belongs to a source structural interval. Its product
// containment belongs to the actual occupied lower physical level.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PlateInterval {
    registration: String,
    source_id: String,
    source_sha256: String,
    inventory_sha256: String,
    source_scope: String,
    table_sha256: String,
    top_key: String,
    top_mm: i64,
    lower_nominal_mm: i64,
}

fn plate_interval(c: &Value, collection: &Value) -> Option<PlateInterval> {
    if !actual_explicit_plate_witness(c, collection) {
        return None;
    }
    let source = &collection["source"];
    let top = &c["actual_source_top_level"];
    if top["state"] != "consistent_source_table_elevation"
        || source["source_id"] != "structural"
        || c["source_id"] != "structural"
    {
        return None;
    }
    let top_mm = top["nominal_elevation_m"].as_f64()? * 1000.0;
    if !top_mm.is_finite() || (top_mm - top_mm.round()).abs() > 1e-6 {
        return None;
    }
    Some(PlateInterval {
        registration: collection["registration_sha256"].as_str()?.to_owned(),
        source_id: source["source_id"].as_str()?.to_owned(),
        source_sha256: source["source_sha256"].as_str()?.to_owned(),
        inventory_sha256: source["inventory_sha256"].as_str()?.to_owned(),
        source_scope: c["source_scope_id"].as_str()?.to_owned(),
        table_sha256: collection["level_table_sha256"].as_str()?.to_owned(),
        top_key: top["level_key"].as_str()?.to_owned(),
        top_mm: top_mm.round() as i64,
        lower_nominal_mm: c["nominal_level_elevation_mm"].as_i64()?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FoundationStorey {
    registration: String,
    structural_source: (String, String, String),
    key: String,
    pair: DatumPair,
}

fn foundation_storey(c: &Value, collection: &Value) -> Option<FoundationStorey> {
    if !actual_foundation_raft_witness(c, collection) {
        return None;
    }
    let source = &collection["source"];
    let evidence = &c["architectural_datum_evidence"];
    let key = c["source_level_key"].as_str()?;
    if source["source_id"] != "structural"
        || evidence["source_level_key"] != key
        || c["nominal_level_elevation_mm"].as_i64()?
            != evidence["architectural_elevation_mm"].as_i64()?
        || c["actual_source_top_level"]["state"] != "consistent_source_table_elevation"
    {
        return None;
    }
    Some(FoundationStorey {
        registration: collection["registration_sha256"].as_str()?.to_owned(),
        structural_source: (
            source["source_id"].as_str()?.to_owned(),
            source["source_sha256"].as_str()?.to_owned(),
            source["inventory_sha256"].as_str()?.to_owned(),
        ),
        key: key.to_owned(),
        pair: DatumPair {
            receipt_sha256: evidence["actual_architectural_datum_receipt_sha256"]
                .as_str()?
                .to_owned(),
            architectural_mm: evidence["architectural_elevation_mm"].as_i64()?,
            structural_mm: evidence["structural_datum_mm"].as_i64()?,
        },
    })
}

fn horizontal_interval(c: &Value, claim: &StoreyClaim) -> Option<PlateInterval> {
    if claim.role != "structural"
        || c["logical_level_instance"]
            .as_str()?
            .strip_prefix("horizontal_")?
            != claim.level.key
    {
        return None;
    }
    let evidence = &c["vertical_datum_evidence"];
    if evidence["mode"] != "top_structure_level"
        || evidence["lower"]["level_key"] != claim.level.key
    {
        return None;
    }
    let (source_id, source_sha256, inventory_sha256) = claim
        .level
        .sources
        .iter()
        .find(|(id, _, _)| id == "structural")?;
    Some(PlateInterval {
        registration: claim.level.registration.clone(),
        source_id: source_id.clone(),
        source_sha256: source_sha256.clone(),
        inventory_sha256: inventory_sha256.clone(),
        source_scope: c["source_scope_id"].as_str()?.to_owned(),
        table_sha256: evidence["source_level_table_receipt_sha256"]
            .as_str()?
            .to_owned(),
        top_key: evidence["upper"]["level_key"].as_str()?.to_owned(),
        top_mm: evidence["upper"]["nominal_elevation_mm"].as_i64()?,
        lower_nominal_mm: claim.nominal_mm,
    })
}

fn component_storey_claim(c: &Value, collection: &Value) -> Option<StoreyClaim> {
    let role = c["source_id"].as_str()?;
    let logical = c["logical_level_instance"].as_str()?;
    let basis = c["nominal_level_basis"].as_str()?;
    let nominal_mm = c["nominal_level_elevation_mm"].as_i64()?;
    let scope_id = c["source_scope_id"].as_str()?;
    // The accepted source selection, not a generated name alone, owns this key.
    let scopes = collection["selected_actual_scopes"].as_array()?;
    let matching = scopes
        .iter()
        .map(|s| &s["scope"])
        .filter(|s| {
            s["source_id"] == role
                && s["sheet_grid_candidate_id"] == scope_id
                && s["logical_level_instance"] == logical
                && s["nominal_level_basis"] == basis
        })
        .collect::<Vec<_>>();
    let scope = *matching.first()?;
    let registration = collection["registration_sha256"].as_str()?.to_owned();
    let mut sources = collection["source_inventories"]
        .as_array()?
        .iter()
        .map(|s| {
            Some((
                s["source_id"].as_str()?.to_owned(),
                s["source_sha256"].as_str()?.to_owned(),
                s["inventory_sha256"].as_str()?.to_owned(),
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    sources.sort();
    let structural = sources.iter().find(|(id, _, _)| id == "structural")?;
    sources.iter().find(|(id, _, _)| id == "architectural")?;
    // The owner FFL may be known even where the structural lower datum is
    // a foundation top. Match the witnessed upper endpoint of that interval.
    let owner_upper = (|| {
        if basis != "owner_finished_floor" {
            return None;
        }
        let e = &c["vertical_datum_evidence"];
        let u = &e["upper"];
        let key = u["level_key"].as_str()?;
        let mm = u["nominal_elevation_mm"].as_i64()?;
        if e["table_source_id"] != "structural"
            || e["table_source_sha256"] != structural.1.as_str()
            || scope["vertical_level_binding"]["upper_level_key"] != key
            || mm <= nominal_mm
            || u["actual_source_row_count"].as_u64()? == 0
            || matching
                .iter()
                .any(|s| s["vertical_level_binding"]["upper_level_key"] != key)
        {
            return None;
        }
        Some((
            e["source_level_table_receipt_sha256"].as_str()?.to_owned(),
            key.to_owned(),
            mm,
        ))
    })();
    let (key, pair) = match role {
        "architectural" if basis == "owner_finished_floor" => {
            let (_, upper, _) = owner_upper.as_ref()?;
            let key = logical.strip_prefix("architectural_")?;
            if upper != &format!("interval_{key}_upper")
                || c["vertical_datum_evidence"]["mode"] != "owner_bottom_to_structure_top"
                || !c["vertical_datum_evidence"]["lower"].is_null()
                || !scope["vertical_level_binding"]["lower_level_key"].is_null()
                || collection["architectural_datum_receipt"]["sha256"]
                    .as_str()?
                    .is_empty()
            {
                return None;
            }
            (key, None)
        }
        "architectural" if basis == "source_architectural_finished_floor_candidate" => {
            let key = scope["architectural_level_key"].as_str()?;
            if logical != format!("architectural_{key}")
                || matching.iter().any(|s| s["architectural_level_key"] != key)
            {
                return None;
            }
            let e = &c["architectural_datum_evidence"];
            let sha = e["actual_architectural_datum_receipt_sha256"].as_str()?;
            if e["source_level_key"] != key
                || e["architectural_elevation_mm"].as_i64()? != nominal_mm
                || collection["architectural_datum_receipt"]["sha256"] != sha
            {
                return None;
            }
            (
                key,
                Some(DatumPair {
                    receipt_sha256: sha.to_owned(),
                    architectural_mm: nominal_mm,
                    structural_mm: e["structural_datum_mm"].as_i64()?,
                }),
            )
        }
        "structural"
            if matches!(
                basis,
                "source_structural_interval_lower" | "owner_finished_floor"
            ) =>
        {
            if c["vertical_datum_evidence"]["table_source_id"] != "structural"
                || c["vertical_datum_evidence"]["table_source_sha256"] != structural.1.as_str()
            {
                return None;
            }
            // These prefixes are emitted by the actual structural interval and
            // horizontal planners. Member-specific endpoint keys may differ
            // legitimately; do not infer a storey from the member's minimum Z.
            let key = logical
                .strip_prefix("interval_")
                .or_else(|| logical.strip_prefix("horizontal_"))?;
            if key.is_empty() || scope["vertical_level_binding"].is_null() {
                return None;
            }
            (key, None)
        }
        _ => return None,
    };
    Some(StoreyClaim {
        level: PhysicalLevel {
            registration,
            sources,
            key: key.to_owned(),
        },
        role: role.to_owned(),
        basis: basis.to_owned(),
        nominal_mm,
        pair,
        owner_upper,
    })
}

// Verified source-wall replacements inherit their original source-level
// claim, but never infer it from the replacement's name or elevation.
fn replacement_storey_claims(
    draft: &Value,
    retired: &[RetiredLogicalComponent],
    prior: &BTreeMap<(String, String), StoreyClaim>,
) -> BTreeMap<String, StoreyClaim> {
    let mut claims = BTreeMap::<String, Option<StoreyClaim>>::new();
    for line in draft["wall_replacement_lineage"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let old = line["old_component_id"].as_str().unwrap_or("");
        let mut matches = retired.iter().filter(|r| {
            r.component_id == old
                && r.source_reclassification_evidence["wall_replacement_lineage"] == *line
        });
        let claim = matches.next().and_then(|r| {
            if matches.next().is_some() {
                None
            } else {
                prior
                    .get(&(r.stage_id.clone(), r.component_id.clone()))
                    .cloned()
            }
        });
        for id in std::iter::once(&line["new_host_component_id"])
            .chain(
                line["new_host_component_ids"]
                    .as_array()
                    .into_iter()
                    .flatten(),
            )
            .chain(
                line["retained_remainders"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| &r["component_id"]),
            )
            .filter_map(Value::as_str)
        {
            claims
                .entry(id.to_owned())
                .and_modify(|old_claim| {
                    if *old_claim != claim {
                        *old_claim = None;
                    }
                })
                .or_insert_with(|| claim.clone());
        }
    }
    claims
        .into_iter()
        .filter_map(|(id, c)| c.map(|c| (id, c)))
        .collect()
}
fn actual_component_storey_claim(
    c: &Value,
    collection: &Value,
    inherited: &BTreeMap<String, StoreyClaim>,
) -> Option<StoreyClaim> {
    component_storey_claim(c, collection).or_else(|| {
        let claim = inherited.get(c["component_id"].as_str()?)?;
        (c["source_id"] == claim.role.as_str()
            && c["nominal_level_elevation_mm"].as_i64() == Some(claim.nominal_mm))
        .then_some(claim.clone())
    })
}
// The family recipe retains the exact registered architectural scope rather
// than the regular component planner's stage-local level label.
type FamilyScopeKey = (String, String, String, String);
type FamilyScopeClaims = BTreeMap<FamilyScopeKey, Option<StoreyClaim>>;

fn family_storey_claim(
    c: &Value,
    collection: &Value,
    prior: &FamilyScopeClaims,
) -> Option<StoreyClaim> {
    if collection["schema"] != "tomoai.dxf-registered-source-family-evidence/1"
        || c["source_id"] != "architectural"
        || c["native_binding_verified"] != true
        || !matches!(c["class"].as_str(), Some("stair" | "railing"))
    {
        return None;
    }
    let w = &c["vertical_datum_evidence"]["source_witness"];
    let scope_id = c["source_scope_id"].as_str()?;
    if w["scope_id"] != scope_id {
        return None;
    }
    let mut scopes = collection["source_scope_evidence"]
        .as_array()?
        .iter()
        .filter(|scope| {
            scope["scope_id"] == scope_id
                && scope["source_id"] == "architectural"
                && scope["source_review_sha256"] == w["source_review_sha256"]
                && scope["nominal_registration_state"] == "actual_nominal_mapping"
        });
    let scope = scopes.next()?;
    if scopes.next().is_some() {
        return None;
    }
    let candidate_id = w["candidate_id"].as_str()?;
    let mut selections = scope["observed_source_family_selections"]
        .as_array()?
        .iter()
        .filter(|e| {
            e["scope_id"] == scope_id
                && e["candidate_id"] == candidate_id
                && e["source_id"] == "architectural"
                && e["kind"] == c["class"]
        });
    let selection = selections.next()?;
    if selections.next().is_some() {
        return None;
    }
    let key = (
        collection["registration_sha256"].as_str()?.to_owned(),
        scope["source_sha256"].as_str()?.to_owned(),
        scope["source_inventory_sha256"].as_str()?.to_owned(),
        scope_id.to_owned(),
    );
    let claim = prior.get(&key)?.as_ref()?;
    let datum = c["nominal_level_elevation_mm"].as_i64()?;
    if claim.nominal_mm != datum || claim.pair.is_none() {
        return None;
    }
    // Scope identity supplies the physical level. Numeric datum equality
    // only confirms the already selected source scope; never select by Z.
    if c["class"] == "stair" {
        let interval = &w["actual_structural_interval"];
        if interval["lower_level_key"] != scope_id
            || interval["interval_key"] != selection["interval_key"]
            || interval["lower_elevation_m"].as_f64()? * 1000.0 != datum as f64
            || !scope["actual_finished_interval_candidates"]
                .as_array()?
                .contains(interval)
        {
            return None;
        }
    } else if w["declared_nominal_railing_datum_mm"].as_i64()? != datum {
        return None;
    }
    Some(claim.clone())
}

fn stage_storey_claim(
    group: &str,
    actual_draft: &Value,
    collection: &Value,
    retired: &BTreeSet<&str>,
    inherited: &BTreeMap<String, StoreyClaim>,
    family_scopes: &FamilyScopeClaims,
) -> Option<StoreyClaim> {
    let mut components = actual_draft["accepted_component_candidates"]
        .as_array()?
        .iter()
        .filter(|c| {
            c["level_group"] == group
                && !c["component_id"]
                    .as_str()
                    .is_some_and(|id| retired.contains(id))
        });
    let get_claim = |c: &Value| {
        actual_component_storey_claim(c, collection, inherited)
            .or_else(|| family_storey_claim(c, collection, family_scopes))
            .or_else(|| {
                // A source-plan filling may omit the already established
                // structural upper witness. Its actual selected source scope
                // remains the owner of containment, not the opening's Z.
                if !matches!(c["class"].as_str(), Some("door" | "window"))
                    || c["nominal_level_basis"] != "owner_finished_floor"
                    || !c["vertical_datum_evidence"].is_null()
                    || c["source_scope_id"].as_str()?.is_empty()
                {
                    return None;
                }
                let mut witnesses = actual_draft["accepted_component_candidates"]
                    .as_array()?
                    .iter()
                    .filter(|w| {
                        w["class"] == "wall"
                            && w["level_group"] == c["level_group"]
                            && w["source_id"] == c["source_id"]
                            && w["source_scope_id"] == c["source_scope_id"]
                            && w["logical_level_instance"] == c["logical_level_instance"]
                            && w["nominal_level_basis"] == c["nominal_level_basis"]
                            && w["nominal_level_elevation_mm"] == c["nominal_level_elevation_mm"]
                    })
                    .filter_map(|w| component_storey_claim(w, collection));
                let first = witnesses.next()?;
                witnesses.all(|w| w == first).then_some(first)
            })
    };
    let first = get_claim(components.next()?)?;
    components
        .all(|c| get_claim(c).as_ref() == Some(&first))
        .then_some(first)
}

fn shared_level_datum(claims: &[&StoreyClaim]) -> Option<(i64, Option<DatumPair>)> {
    let first = *claims.first()?;
    let pair = claims.iter().find_map(|c| c.pair.as_ref());
    if let Some(pair) = pair {
        // Nominal pair identity is exact; an owner finished floor can already
        // use the architectural datum, but structural source datum is retained.
        let compatible = claims.iter().all(|c| match c.role.as_str() {
            "architectural" => {
                c.pair.as_ref() == Some(pair) && c.nominal_mm == pair.architectural_mm
            }
            "structural" if c.basis == "owner_finished_floor" => {
                c.nominal_mm == pair.architectural_mm
            }
            "structural" => c.nominal_mm == pair.structural_mm,
            _ => false,
        });
        compatible.then_some((pair.architectural_mm, Some(pair.clone())))
    } else {
        // Cross-role owner floors require the same actual table and upper
        // interval witness. The unknown lower endpoint stays unknown.
        let same_owner_interval = first.owner_upper.as_ref().is_some_and(|upper| {
            claims.iter().all(|c| {
                c.basis == "owner_finished_floor"
                    && c.nominal_mm == first.nominal_mm
                    && c.owner_upper.as_ref() == Some(upper)
            })
        });
        (same_owner_interval
            || claims
                .iter()
                .all(|c| c.role == first.role && c.nominal_mm == first.nominal_mm))
        .then_some((first.nominal_mm, None))
    }
}

// A typed stair assembly is a representation partition, not an extra
// material product. Old receipts without the optional native member roles
// retain their original single logical IfcStair exchange.
fn compose_typed_stair_assemblies(
    typed: &[(String, Value)],
    spatial: &[Value],
    occurrences: &mut [Value],
    bindings: &mut [Value],
    logical: &mut Vec<Value>,
) -> Result<Vec<Value>> {
    let mut assemblies = Vec::new();
    for (component_id, roles) in typed {
        let parts = bindings
            .iter()
            .enumerate()
            .filter(|(_, b)| b["component_id"] == component_id.as_str())
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        // Explicitly retired source components are no longer represented.
        if parts.is_empty() {
            continue;
        }
        let first = &bindings[parts[0]];
        let parent = required(first, "ifc_uuid")?.to_owned();
        let storey = required(first, "cumulative_storey_id")?.to_owned();
        let idx = logical
            .iter()
            .position(|g| g["uuid"] == parent)
            .ok_or_else(|| err("typed stair logical product missing"))?;
        let parent_bodies = strings(&logical[idx]["body_ids"])?;
        let roles = rows(roles)?;
        if parts.len() != roles.len() || parent_bodies.len() != parts.len() {
            return Err(err(
                "typed stair roles must cover every actual native material part",
            ));
        }
        let mut member_uuids = Vec::new();
        let mut leaves = BTreeMap::<String, Vec<String>>::new();
        let mut used_roles = BTreeSet::new();
        for i in parts {
            let part = &mut bindings[i];
            if part["ifc_class"] != "stair"
                || part["ifc_uuid"] != parent
                || part["cumulative_storey_id"] != storey
            {
                return Err(err(
                    "typed stair parts do not share the admitted parent and storey",
                ));
            }
            let native = &part["native_occurrence"];
            let path = strings(&native["instance_path"])?;
            let mut matched = roles.iter().enumerate().filter(|(_, role)| {
                role["body_id"] == native["source_body_id"]
                    && role["object_uuid"] == native["object_id"]
                    && role["definition_uuid"] == native["definition_id"]
                    && path.len() == 1
                    && role["instance_uuid"].as_str() == path.first().map(String::as_str)
            });
            let (role_index, role) = matched
                .next()
                .ok_or_else(|| err("typed stair role does not bind actual native identity"))?;
            if matched.next().is_some() || !used_roles.insert(role_index) {
                return Err(err(
                    "typed stair role is not one-to-one with actual native identity",
                ));
            }
            let role_key = required(role, "role")?;
            let (class, predefined) = match role_key {
                "flight_1" | "flight_2" => ("stair_flight", "STRAIGHT"),
                "landing" => ("slab", "LANDING"),
                _ => return Err(err("unknown typed stair member role")),
            };
            if !matches!(role["material_role"].as_str(), Some("structure" | "finish")) {
                return Err(err("typed stair member has no authored material role"));
            }
            let leaf = uuid("tomoai.cad2bim-stair-leaf/1", role_key, &parent);
            let body_id = required(part, "ifc_body_id")?.to_owned();
            if !parent_bodies.contains(&body_id) {
                return Err(err(
                    "typed stair role refers outside parent material representation",
                ));
            }
            let occurrence = occurrences
                .iter_mut()
                .find(|o| o["body_id"] == body_id)
                .ok_or_else(|| err("typed stair occurrence missing"))?;
            member_uuids.push(required(occurrence, "uuid")?.to_owned());
            occurrence["class"] = json!(class);
            occurrence["predefined_type"] = json!(predefined);
            part["ifc_parent_uuid"] = json!(parent);
            part["ifc_parent_class"] = json!("stair");
            part["ifc_uuid"] = json!(leaf);
            part["ifc_class"] = json!(class);
            part["ifc_predefined_type"] = json!(predefined);
            part["actual_stair_member_role"] = role.clone();
            leaves.entry(leaf).or_default().push(body_id);
        }
        if leaves.len() != 3 || used_roles.len() != roles.len() {
            return Err(err("typed stair requires two flights and one landing"));
        }
        let frame = spatial
            .iter()
            .find(|s| s["id"] == storey)
            .ok_or_else(|| err("typed stair physical storey missing"))?["world_frame"]
            .clone();
        assemblies.push(json!({"uuid":parent,"name":format!("stair-{component_id}"),"class":"stair",
            "storey_id":storey,"world_frame":frame,"containment_uuid":uuid("tomoai.cad2bim-stair-assembly/1","containment",&parent),
            "aggregation_uuid":uuid("tomoai.cad2bim-stair-assembly/1","aggregation",&parent),"member_uuids":member_uuids}));
        logical.remove(idx);
        logical.extend(
            leaves
                .into_iter()
                .map(|(uuid, body_ids)| json!({"uuid":uuid,"body_ids":body_ids})),
        );
    }
    Ok(assemblies)
}

fn coalesce_physical_storeys(
    spatial: &mut Vec<Value>,
    occurrences: &mut [Value],
    bindings: &mut [Value],
    claims: &BTreeMap<String, StoreyClaim>,
) {
    let mut groups = BTreeMap::<PhysicalLevel, Vec<(usize, String, &StoreyClaim)>>::new();
    for (i, row) in spatial.iter().enumerate() {
        if let Some(id) = row["id"].as_str() {
            if let Some(claim) = claims.get(id) {
                groups
                    .entry(claim.level.clone())
                    .or_default()
                    .push((i, id.to_owned(), claim));
            }
        }
    }
    let mut aliases = BTreeMap::<String, String>::new();
    let mut evidence = BTreeMap::<String, Value>::new();
    for (level, group) in &groups {
        let cs = group.iter().map(|(_, _, c)| *c).collect::<Vec<_>>();
        // If actual paired statements conflict, do not merge the candidates.
        let Some((z, pair)) = shared_level_datum(&cs) else {
            for (i, _, claim) in group {
                spatial[*i]["name"] = json!(format!(
                    "{} ({} datum {} mm)",
                    level.key, claim.role, claim.nominal_mm
                ));
            }
            continue;
        };
        let (i, first, _) = &group[0];
        // Keep earliest stage storey GUID/id/aggregation for stable successors.
        // Native occurrence world matrices are not edited; the native IFC
        // writer computes local placements relative to the new storey frame.
        spatial[*i]["name"] = json!(level.key);
        spatial[*i]["world_frame"]["origin"]["z"] = json!(z as f64 / 1000.0);
        let ev = json!({"physical_level_key":level.key,
            "ifc_storey_elevation_mm":z,
            "storey_binding_basis":if pair.is_some() {"actual_nominal_architectural_structural_datum_pair"} else {"same_actual_source_level_and_nominal_datum"},
            "source_datum_pair":pair.as_ref().map(|p|json!({"actual_architectural_datum_receipt_sha256":p.receipt_sha256,
                "architectural_elevation_mm":p.architectural_mm,"structural_datum_mm":p.structural_mm,"measurement_verified":false}))});
        for (_, id, _) in group {
            if id != first {
                aliases.insert(id.clone(), first.clone());
            }
            evidence.insert(id.clone(), ev.clone());
        }
    }
    for row in occurrences {
        if let Some(id) = row["storey_id"].as_str() {
            if let Some(alias) = aliases.get(id) {
                row["storey_id"] = json!(alias);
            }
        }
    }
    for row in bindings {
        let Some(id) = row["cumulative_storey_id"].as_str().map(str::to_owned) else {
            continue;
        };
        if let Some(ev) = evidence.get(&id) {
            for (key, value) in ev.as_object().unwrap() {
                row[key] = value.clone();
            }
        }
        if let Some(alias) = aliases.get(&id) {
            row["cumulative_storey_id"] = json!(alias);
        }
    }
    spatial.retain(|s| !s["id"].as_str().is_some_and(|id| aliases.contains_key(id)));
}

type OccurrenceKey = (String, String, Vec<String>);
fn verify_stage_occurrences(
    stage: &ProgressiveSourceStage,
    b: &Cad2bimIfcMapping,
    appended: bool,
) -> Result<()> {
    let source = rows(&b.manifest["source_occurrences"])?;
    if stage.occurrence_bindings.is_empty() && !appended {
        return Ok(());
    }
    let mut actual = BTreeMap::<OccurrenceKey, &ProgressiveOccurrenceBinding>::new();
    for m in &stage.occurrence_bindings {
        // Native append currently explicitly preserves identities and rejects
        // collisions; no unproven caller remap is accepted.
        if !m.identity_verified
            || m.source_body_id != m.actual_body_id
            || m.source_object_id != m.actual_object_id
            || m.source_instance_path != m.actual_instance_path
        {
            return Err(err(
                "actual append changed occurrence identity; native rekey proof required",
            ));
        }
        let key = (
            m.source_body_id.clone(),
            m.source_object_id.clone(),
            m.source_instance_path.clone(),
        );
        if actual.insert(key, m).is_some() {
            return Err(err("duplicate actual stage occurrence binding"));
        }
    }
    let parts = rows(&b.source_binding["components"])?;
    for s in source {
        let key = (
            required(s, "source_body_id")?.to_owned(),
            required(s, "object_id")?.to_owned(),
            strings(&s["instance_path"])?,
        );
        let m = actual
            .remove(&key)
            .ok_or_else(|| err("actual cumulative occurrence binding missing"))?;
        let part = parts
            .iter()
            .find(|x| x["ifc_body_id"] == s["body_id"])
            .ok_or_else(|| err("stage logical source binding missing"))?;
        if part["component_id"] != m.component_id {
            return Err(err(
                "actual stage logical component differs from append proof",
            ));
        }
    }
    if !actual.is_empty() {
        return Err(err("append proof names unknown stage occurrences"));
    }
    Ok(())
}

fn verify_native_transition_context(
    dir: &Path,
    p: Option<&Path>,
    sha: Option<&str>,
    prior_pin: &str,
    next_pin: &str,
    prior_revision: u64,
    added_edits: u64,
) -> Result<()> {
    let (p, sha) = match (p, sha) {
        (None, None) => return Ok(()),
        (Some(p), Some(s)) => (p, s),
        _ => return Err(err("native transition context pin pair differs")),
    };
    let c = read_json(&pin(dir, p, sha)?)?;
    let t = &c["history_transition"];
    if c["schema"] != "tomo.native-checkpoint-context/1"
        || c["ok"] != true
        || c["checkpoint_sha256"] != next_pin
        || c["checkpoint_schema"] != "tomo.session-history/7"
        || c["revision"].as_u64() != prior_revision.checked_add(added_edits)
        || t["schema"] != "tomo.native-forward-history-prefix/1"
        || t["prior_checkpoint_sha256"] != prior_pin
        || t["prior_revision"] != prior_revision
        || t["successor_revision"] != c["revision"]
        || t["added_edits"] != added_edits
        || t["ordered_prior_history_prefix_preserved"] != true
        || t["prior_entity_ids_reserved"] != true
        || t["prior_topology_ids_reserved"] != true
        || t["prior_document_ids_reserved"] != true
    {
        return Err(err("actual native compact transition context differs"));
    }
    Ok(())
}
fn apply_correction_proof(
    dir: &Path,
    c: &ProgressiveCorrectionProof,
    known_retired_roots: &BTreeSet<String>,
    corrected_roots: &mut BTreeSet<String>,
    prior_pin: &mut String,
    prior_revision: &mut u64,
) -> Result<()> {
    let receipt = read_json(&pin(dir, &c.receipt_path, &c.receipt_sha256)?)?;
    let batch = read_json(&pin(dir, &c.command_batch_path, &c.command_batch_sha256)?)?;
    let successor = pin(dir, &c.after_checkpoint_path, &c.after_checkpoint_sha256)?;
    let command = rows(&batch["commands"])?;
    let declared_roots: BTreeSet<_> = c.actual_removed_root_ids.iter().cloned().collect();
    if !c.actual_prior_nonselected_geometry_verified
        || c.before_checkpoint_sha256 != *prior_pin
        || prior_revision.checked_add(1) != Some(c.native_revision)
        || receipt["command"] != "kernel apply"
        || receipt["ok"] != true
        || receipt["base_revision"].as_u64() != Some(*prior_revision)
        || receipt["revision"].as_u64() != Some(c.native_revision)
        || receipt["command_count"] != 1
        || receipt["changed_count"] != 1
        || batch["schema"] != "tomo.cli.kernel-batch/1"
        || batch["expected_revision"].as_u64() != Some(*prior_revision)
        || command.len() != 1
        || command[0]["type"] != "document_edit"
        || command[0]["edit"]["kind"] != "remove"
        || declared_roots.is_empty()
        || !declared_roots.is_subset(known_retired_roots)
        || !declared_roots.is_disjoint(corrected_roots)
        || strings(&command[0]["edit"]["edit"])?
            .into_iter()
            .collect::<BTreeSet<_>>()
            != declared_roots
        || path(dir, Path::new(required(&receipt, "checkpoint_out")?))? != successor
    {
        return Err(err(
            "actual native single removal correction proof differs from retired logical roots",
        ));
    }
    verify_native_transition_context(
        dir,
        c.native_history_transition_context_path.as_deref(),
        c.native_history_transition_context_sha256.as_deref(),
        prior_pin,
        &c.after_checkpoint_sha256,
        *prior_revision,
        1,
    )?;
    corrected_roots.extend(declared_roots);
    *prior_pin = c.after_checkpoint_sha256.clone();
    *prior_revision = c.native_revision;
    Ok(())
}
pub fn prepare_cad2bim_ifc_progressive_mapping(
    receipt: &Path,
    checkpoint: &Path,
) -> Result<Cad2bimIfcMapping> {
    let r: ProgressiveComponentReceipt = serde_json::from_value(read_json(receipt)?)
        .map_err(|e| err(format!("invalid actual progressive receipt: {e}")))?;
    if r.schema != "tomoai.dxf-progressive-component-draft/1"
        || !r.native_graph_verified
        || !r.source_stages_unchanged
        || r.stages.is_empty()
        || r.append_receipts
            .iter()
            .map(|a| a.source_checkpoint_sha256s.len().max(1))
            .sum::<usize>()
            + 1
            != r.stages.len()
        || hash_file(checkpoint)? != r.native_checkpoint_sha256
    {
        return Err(err(
            "expected complete verified actual progressive checkpoint and ordered append chain",
        ));
    }
    let receipt_path = fs::canonicalize(receipt).map_err(|e| err(e.to_string()))?;
    let dir = receipt_path
        .parent()
        .ok_or_else(|| err("progressive receipt parent missing"))?;
    let mut prior_pin = String::new();
    let mut prior_revision = 0;
    let mut project = Value::Null;
    let mut spatial = Vec::<Value>::new();
    let mut storey_claims = BTreeMap::<String, StoreyClaim>::new();
    let mut plate_storeys = BTreeMap::<String, PlateInterval>::new();
    let mut foundation_storeys = BTreeMap::<String, FoundationStorey>::new();
    let mut family_scopes = FamilyScopeClaims::new();
    let mut horizontal_intervals = BTreeMap::<PlateInterval, Option<StoreyClaim>>::new();
    let mut prior_component_storey_claims = BTreeMap::<(String, String), StoreyClaim>::new();
    let mut occurrences = Vec::new();
    let mut profiles = Vec::new();
    let mut native_occurrences = Vec::new();
    let mut logical = Vec::new();
    let mut typed_stairs = Vec::new();
    let mut bindings = Vec::new();
    let mut stages = Vec::new();
    let mut append_chain = Vec::new();
    let mut opening_rows = Vec::new();
    let mut stage_ids = BTreeSet::new();
    let mut logical_ids = BTreeSet::new();
    let mut exchange_ids = BTreeSet::new();
    let mut physical_registration = true;
    let mut applied_corrections = 0;
    let mut corrected_roots = BTreeSet::new();
    let mut retired_parts = BTreeSet::new();
    let mut retired_components_seen = BTreeSet::new();
    let mut retired_roots = BTreeSet::new();
    if r.retired_components.is_empty() != r.correction_proofs.is_empty() {
        return Err(err(
            "actual native correction and retired logical products must be supplied together",
        ));
    }
    let mut measurement = true;
    let mut append_index = 0usize;
    let mut series_offset = 0usize;
    for (i, stage) in r.stages.iter().enumerate() {
        if stage.stage_id.is_empty() || !stage_ids.insert(&stage.stage_id) {
            return Err(err("duplicate or empty actual stage identity"));
        }
        let draft = pin(
            dir,
            &stage.component_draft_path,
            &stage.component_draft_sha256,
        )?;
        let cp = pin(dir, &stage.checkpoint_path, &stage.checkpoint_sha256)?;
        let b = prepare_cad2bim_ifc_factorized_mapping(&draft, &cp)?;
        if b.source_binding["source_collection_sha256"] != stage.source_collection_sha256 {
            return Err(err("original stage source collection identity differs"));
        }
        let revision = b.manifest["expected_revision"]
            .as_u64()
            .ok_or_else(|| err("actual stage revision missing"))?;
        verify_stage_occurrences(stage, &b, i > 0)?;
        if i == 0 {
            prior_pin = stage.checkpoint_sha256.clone();
            prior_revision = revision;
        } else {
            if series_offset == 0 {
                while let Some(c) = r.correction_proofs.get(applied_corrections) {
                    if c.before_checkpoint_sha256 != prior_pin {
                        break;
                    }
                    apply_correction_proof(
                        dir,
                        c,
                        &retired_roots,
                        &mut corrected_roots,
                        &mut prior_pin,
                        &mut prior_revision,
                    )?;
                    applied_corrections += 1;
                }
            }
            let a = r
                .append_receipts
                .get(append_index)
                .ok_or_else(|| err("native append proof missing"))?;
            if !a.source_checkpoint_sha256s.is_empty() {
                let proof_path = pin(dir, &a.path, &a.sha256)?;
                let proof = read_json(&proof_path)?;
                let count = a.source_checkpoint_sha256s.len();
                let row = proof["batches"]
                    .as_array()
                    .filter(|r| r.len() == count)
                    .and_then(|r| r.get(series_offset))
                    .ok_or_else(|| err("native series edit missing"))?;
                if !a.source_checkpoint_sha256.is_empty()
                    || !a.actual_prior_graph_and_history_preserved
                    || proof["schema"] != "tomo.cli.document-append-batch-receipt/1"
                    || proof["ok"] != true
                    || a.target_before_sha256 != prior_pin
                    || proof["target_sha256"] != prior_pin
                    || proof["checkpoint_sha256"] != a.successor_checkpoint_sha256
                    || proof["base_revision"] != prior_revision
                    || proof["revision"] != prior_revision + count as u64
                    || proof["redo_depth"] != 0
                    || a.source_checkpoint_sha256s.get(series_offset)
                        != Some(&stage.checkpoint_sha256)
                    || row["source_sha256"] != stage.checkpoint_sha256
                    || row["source_revision"] != revision
                    || row["base_revision"] != prior_revision + series_offset as u64
                    || row["revision"] != prior_revision + series_offset as u64 + 1
                    || row["redo_depth"] != 0
                {
                    return Err(err("native append series ordered stage identity differs"));
                }
                if series_offset + 1 == count {
                    let successor = path(
                        dir,
                        a.successor_checkpoint_path
                            .as_deref()
                            .ok_or_else(|| err("native series successor checkpoint path"))?,
                    )?;
                    if hash_file(&successor)? != a.successor_checkpoint_sha256 {
                        return Err(err("native series successor pin differs"));
                    }
                    if a.native_history_transition_context_path.is_none()
                        || a.native_history_transition_context_sha256.is_none()
                    {
                        return Err(err("native series history transition missing"));
                    }
                    verify_native_transition_context(
                        dir,
                        a.native_history_transition_context_path.as_deref(),
                        a.native_history_transition_context_sha256.as_deref(),
                        &prior_pin,
                        &a.successor_checkpoint_sha256,
                        prior_revision,
                        count as u64,
                    )?;
                    append_chain.push(json!({"append_receipt_sha256":a.sha256,"source_checkpoint_sha256s":a.source_checkpoint_sha256s,"target_before_sha256":prior_pin,"successor_checkpoint_sha256":a.successor_checkpoint_sha256,"native_revision":proof["revision"],"native_history_transition_context_sha256":a.native_history_transition_context_sha256}));
                    prior_pin = a.successor_checkpoint_sha256.clone();
                    prior_revision = proof["revision"].as_u64().unwrap();
                    append_index += 1;
                    series_offset = 0;
                } else {
                    series_offset += 1;
                }
            } else {
                let proof_path = pin(dir, &a.path, &a.sha256)?;
                let proof = read_json(&proof_path)?;
                if !a.actual_prior_graph_and_history_preserved
                    || proof["schema"] != "tomo.cli.document-append-receipt/1"
                    || proof["ok"] != true
                    || a.source_checkpoint_sha256 != stage.checkpoint_sha256
                    || a.target_before_sha256 != prior_pin
                    || proof["source_sha256"] != a.source_checkpoint_sha256
                    || proof["target_sha256"] != a.target_before_sha256
                    || proof["checkpoint_sha256"] != a.successor_checkpoint_sha256
                    || proof["source_revision"].as_u64() != Some(revision)
                    || proof["base_revision"].as_u64() != Some(prior_revision)
                    || proof["revision"].as_u64() != prior_revision.checked_add(1)
                    || proof["redo_depth"].as_u64() != Some(0)
                {
                    return Err(err(
                    "native append receipt does not prove ordered identity-preserving successor",
                ));
                }
                let successor = if let Some(p) = &a.successor_checkpoint_path {
                    path(dir, p)?
                } else {
                    path(
                        proof_path.parent().unwrap_or(dir),
                        Path::new(required(&proof, "checkpoint_out")?),
                    )?
                };
                if hash_file(&successor)? != a.successor_checkpoint_sha256 {
                    return Err(err("actual append successor bytes differ"));
                }
                verify_native_transition_context(
                    dir,
                    a.native_history_transition_context_path.as_deref(),
                    a.native_history_transition_context_sha256.as_deref(),
                    &prior_pin,
                    &a.successor_checkpoint_sha256,
                    prior_revision,
                    1,
                )?;
                prior_pin = a.successor_checkpoint_sha256.clone();
                prior_revision = proof["revision"].as_u64().unwrap();
                let mut chain_row = json!({"stage_id":stage.stage_id,"append_receipt_sha256":a.sha256,"source_checkpoint_sha256":a.source_checkpoint_sha256,"target_before_sha256":a.target_before_sha256,"successor_checkpoint_sha256":a.successor_checkpoint_sha256,"native_revision":prior_revision});
                if let Some(ref sha) = a.native_history_transition_context_sha256 {
                    chain_row["native_history_transition_context_sha256"] = json!(sha);
                }
                append_chain.push(chain_row);
                append_index += 1;
            }
        }
        for retired in r
            .retired_components
            .iter()
            .filter(|x| x.stage_id == stage.stage_id)
        {
            if !retired_components_seen.insert((&retired.stage_id, &retired.component_id)) {
                return Err(err("duplicate retired logical identity"));
            }
            let mut actual_roots = BTreeSet::new();
            let mut actual_bindings = Vec::new();
            for part in rows(&b.source_binding["components"])?
                .iter()
                .filter(|p| p["component_id"] == retired.component_id)
            {
                let body = required(part, "ifc_body_id")?;
                let src = rows(&b.manifest["source_occurrences"])?
                    .iter()
                    .find(|x| x["body_id"] == body)
                    .ok_or_else(|| err("retired native part missing"))?;
                let instance_path = strings(&src["instance_path"])?;
                actual_roots.insert(
                    instance_path
                        .first()
                        .ok_or_else(|| err("retired component must name actual native root"))?
                        .clone(),
                );
                let body_id = required(src, "source_body_id")?.to_owned();
                let object_id = required(src, "object_id")?.to_owned();
                actual_bindings.push(ProgressiveOccurrenceBinding {
                    component_id: retired.component_id.clone(),
                    source_body_id: body_id.clone(),
                    actual_body_id: body_id,
                    source_object_id: object_id.clone(),
                    actual_object_id: object_id,
                    source_instance_path: instance_path.clone(),
                    actual_instance_path: instance_path,
                    identity_verified: true,
                });
                if !retired_parts.insert(body.to_owned()) {
                    return Err(err("duplicate retired component part"));
                }
            }
            if actual_bindings.is_empty()
                || actual_bindings.len() != retired.original_occurrence_bindings.len()
                || !actual_bindings
                    .iter()
                    .all(|x| retired.original_occurrence_bindings.contains(x))
                || actual_roots != retired.actual_removed_root_ids.iter().cloned().collect()
                || retired.source_reclassification_evidence.is_null()
            {
                return Err(err(
                    "retired component does not bind actual original parts/root identities and source evidence",
                ));
            }
            retired_roots.extend(actual_roots);
        }
        let actual_draft = read_json(&draft)?;
        for c in rows(&actual_draft["accepted_component_candidates"])? {
            if c["class"] == "stair" && c["native_binding_verified"] == true {
                if let Some(roles) = c["native_family_relation"].get("actual_stair_member_roles") {
                    typed_stairs.push((required(c, "component_id")?.to_owned(), roles.clone()));
                }
            }
        }
        let collection = read_json(
            &draft
                .parent()
                .unwrap_or(dir)
                .join(required(&actual_draft, "source_collection")?),
        )?;
        let retired_ids = r
            .retired_components
            .iter()
            .filter(|x| x.stage_id == stage.stage_id)
            .map(|x| x.component_id.as_str())
            .collect::<BTreeSet<_>>();
        let inherited = replacement_storey_claims(
            &actual_draft,
            &r.retired_components,
            &prior_component_storey_claims,
        );
        for c in rows(&actual_draft["accepted_component_candidates"])? {
            if let Some(claim) = actual_component_storey_claim(c, &collection, &inherited) {
                if let Some(interval) = horizontal_interval(c, &claim) {
                    horizontal_intervals
                        .entry(interval)
                        .and_modify(|old| {
                            if old.as_ref() != Some(&claim) {
                                *old = None;
                            }
                        })
                        .or_insert_with(|| Some(claim.clone()));
                }
                // Retain direct source scope identity even when a later
                // verified wall correction retires the original wall root.
                if claim.role == "architectural" && claim.pair.is_some() {
                    if let (Some(scope), Some((_, sha, inventory))) = (
                        c["source_scope_id"].as_str(),
                        claim
                            .level
                            .sources
                            .iter()
                            .find(|(id, _, _)| id == "architectural"),
                    ) {
                        family_scopes
                            .entry((
                                claim.level.registration.clone(),
                                sha.clone(),
                                inventory.clone(),
                                scope.to_owned(),
                            ))
                            .and_modify(|old| {
                                if old.as_ref() != Some(&claim) {
                                    *old = None;
                                }
                            })
                            .or_insert_with(|| Some(claim.clone()));
                    }
                }
                prior_component_storey_claims.insert(
                    (
                        stage.stage_id.clone(),
                        required(c, "component_id")?.to_owned(),
                    ),
                    claim,
                );
            }
        }
        let mut storey_ids = BTreeMap::<String, String>::new();
        if i == 0 {
            project = b.manifest["mapping"]["project"].clone();
        }
        for row in rows(&b.manifest["mapping"]["spatial"])? {
            let id = required(row, "id")?;
            if row["kind"] != "storey" {
                if i == 0 {
                    spatial.push(row.clone());
                }
                continue;
            }
            // Keep source-keyed stage identities separate until the paired
            // datum pass. Older unkeyed drafts retain exact-frame grouping.
            let claim = stage_storey_claim(
                required(row, "name")?,
                &actual_draft,
                &collection,
                &retired_ids,
                &inherited,
                &family_scopes,
            );
            let group = required(row, "name")?;
            let mut plate_rows = rows(&actual_draft["accepted_component_candidates"])?
                .iter()
                .filter(|c| c["level_group"] == group);
            let plate = plate_rows
                .next()
                .and_then(|c| plate_interval(c, &collection))
                .filter(|first| {
                    plate_rows.all(|c| plate_interval(c, &collection).as_ref() == Some(first))
                });
            let mut foundation_rows = rows(&actual_draft["accepted_component_candidates"])?
                .iter()
                .filter(|c| c["level_group"] == group);
            let foundation = foundation_rows
                .next()
                .and_then(|c| foundation_storey(c, &collection))
                .filter(|first| {
                    foundation_rows
                        .all(|c| foundation_storey(c, &collection).as_ref() == Some(first))
                });
            let same = if claim.is_none() && plate.is_none() && foundation.is_none() {
                spatial.iter().find(|s| {
                    s["kind"] == "storey"
                        && s["world_frame"] == row["world_frame"]
                        && s["id"].as_str().is_none_or(|id| {
                            !storey_claims.contains_key(id)
                                && !plate_storeys.contains_key(id)
                                && !foundation_storeys.contains_key(id)
                        })
                })
            } else {
                None
            };
            let final_id = if let Some(s) = same {
                required(s, "id")?.to_owned()
            } else {
                if spatial
                    .iter()
                    .any(|s| s["id"] == id || s["uuid"] == row["uuid"])
                {
                    return Err(err("different actual storeys have colliding identity"));
                }
                spatial.push(row.clone());
                if let Some(claim) = claim {
                    storey_claims.insert(id.to_owned(), claim);
                }
                if let Some(plate) = plate {
                    plate_storeys.insert(id.to_owned(), plate);
                }
                if let Some(foundation) = foundation {
                    foundation_storeys.insert(id.to_owned(), foundation);
                }
                id.to_owned()
            };
            storey_ids.insert(id.to_owned(), final_id);
        }
        if !rows(&b.manifest["mapping"]["materials"])?.is_empty() {
            return Err(err(
                "progressive material association needs explicit common mapping",
            ));
        }
        for s in rows(&b.manifest["mapping"]["occurrences"])? {
            if !exchange_ids.insert(required(s, "body_id")?.to_owned()) {
                return Err(err("duplicate appended native part identity"));
            }
            let mut row = s.clone();
            row["storey_id"] = json!(storey_ids
                .get(required(s, "storey_id")?)
                .ok_or_else(|| err("stage storey not mapped"))?);
            occurrences.push(row);
        }
        profiles.extend(rows(&b.manifest["profiles"])?.iter().cloned());
        native_occurrences.extend(rows(&b.manifest["source_occurrences"])?.iter().cloned());
        for g in rows(&b.manifest["logical_products"])? {
            if !logical_ids.insert(required(g, "uuid")?.to_owned()) {
                return Err(err(
                    "source logical IFC identity appears in multiple stages",
                ));
            }
            logical.push(g.clone());
        }
        for part in rows(&b.source_binding["components"])? {
            let mut p = part.clone();
            let stage_part = rows(&b.manifest["mapping"]["occurrences"])?
                .iter()
                .find(|x| x["body_id"] == part["ifc_body_id"])
                .ok_or_else(|| err("actual stage part mapping missing"))?;
            p["progressive_stage_id"] = json!(stage.stage_id);
            p["source_stage_collection_sha256"] = json!(stage.source_collection_sha256);
            p["source_stage_checkpoint_sha256"] = json!(stage.checkpoint_sha256);
            p["cumulative_storey_id"] = json!(storey_ids
                .get(required(stage_part, "storey_id")?)
                .ok_or_else(|| err("stage part storey missing"))?);
            bindings.push(p);
        }
        if let Some(os) = actual_draft["accepted_opening_bindings"].as_array() {
            opening_rows.extend(os.iter().cloned());
        }
        physical_registration &= b.source_binding["physical_registration_verified"] == true;
        measurement &= b.source_binding["measurement_verified"] == true;
        stages.push(json!({"stage_id":stage.stage_id,"component_draft_sha256":stage.component_draft_sha256,"source_collection_sha256":stage.source_collection_sha256,"stage_checkpoint_sha256":stage.checkpoint_sha256,"stage_revision":revision,"actual_occurrence_count":rows(&b.manifest["source_occurrences"])?.len(),"logical_product_count":rows(&b.manifest["logical_products"])?.len(),"identity_preserved_in_append":true}));
    }
    if !r.correction_proofs.is_empty() {
        while let Some(c) = r.correction_proofs.get(applied_corrections) {
            if c.before_checkpoint_sha256 != prior_pin {
                break;
            }
            apply_correction_proof(
                dir,
                c,
                &retired_roots,
                &mut corrected_roots,
                &mut prior_pin,
                &mut prior_revision,
            )?;
            applied_corrections += 1;
        }
        if applied_corrections != r.correction_proofs.len()
            || corrected_roots != retired_roots
            || retired_parts.is_empty()
            || retired_components_seen.len() != r.retired_components.len()
        {
            return Err(err("actual correction not bound to ordered native chain"));
        }
        for row in &native_occurrences {
            if strings(&row["instance_path"])?
                .first()
                .is_some_and(|root| retired_roots.contains(root))
                && !retired_parts.contains(required(row, "body_id")?)
            {
                return Err(err(
                    "retired native root also contains a retained logical product",
                ));
            }
        }
        let live = |row: &Value| {
            !row["body_id"]
                .as_str()
                .is_some_and(|id| retired_parts.contains(id))
        };
        occurrences.retain(live);
        profiles.retain(live);
        native_occurrences.retain(live);
        bindings.retain(|row| {
            !row["ifc_body_id"]
                .as_str()
                .is_some_and(|id| retired_parts.contains(id))
        });
        logical.retain(|row| {
            !row["body_ids"].as_array().is_some_and(|ids| {
                ids.iter()
                    .all(|id| id.as_str().is_some_and(|s| retired_parts.contains(s)))
            })
        });
    }
    if native_occurrences.len() != r.actual_native_occurrence_count
        || logical.len() != r.logical_component_count
    {
        return Err(err(
            "verified cumulative native occurrence/logical component inventory differs",
        ));
    }
    if append_index != r.append_receipts.len() || series_offset != 0 {
        return Err(err("native append chain incomplete"));
    }
    if prior_pin != r.native_checkpoint_sha256 || prior_revision != r.native_revision {
        return Err(err(
            "ordered append proof does not terminate at actual current checkpoint",
        ));
    }
    // Resolve after the complete ordered chain: exact source plate stage may
    // precede the authentic horizontal interval stage.
    for (id, interval) in plate_storeys {
        if let Some(Some(claim)) = horizontal_intervals.get(&interval) {
            for row in bindings
                .iter_mut()
                .filter(|b| b["cumulative_storey_id"] == id)
            {
                row["source_plate_interval_evidence"] = json!({
                    "source_id":interval.source_id,"source_scope_id":interval.source_scope,
                    "source_level_table_receipt_sha256":interval.table_sha256,
                    "source_top_level_key":interval.top_key,"source_top_elevation_mm":interval.top_mm,
                    "lower_physical_level_key":claim.level.key,"source_lower_nominal_mm":interval.lower_nominal_mm,
                    "measurement_verified":false
                });
            }
            storey_claims.insert(id, claim.clone());
        }
    }
    // A raft is not a horizontal floor interval. Only the actual independent
    // owner datum pair and registered structural source can bind its storey.
    for (id, foundation) in foundation_storeys {
        let candidates = storey_claims
            .values()
            .filter(|claim| {
                claim.role == "architectural"
                    && claim.level.registration == foundation.registration
                    && claim.level.key == foundation.key
                    && claim.level.sources.contains(&foundation.structural_source)
                    && claim.pair.as_ref() == Some(&foundation.pair)
            })
            .collect::<Vec<_>>();
        if let Some(first) = candidates.first() {
            if candidates.iter().all(|claim| claim.level == first.level) {
                let claim = (**first).clone();
                for row in bindings
                    .iter_mut()
                    .filter(|b| b["cumulative_storey_id"] == id)
                {
                    row["source_foundation_storey_evidence"] = json!({
                        "source_level_key": foundation.key, "actual_architectural_datum_receipt_sha256":foundation.pair.receipt_sha256,
                        "architectural_elevation_mm":foundation.pair.architectural_mm,
                        "structural_datum_mm":foundation.pair.structural_mm,
                        "measurement_verified":false
                    });
                }
                storey_claims.insert(id, claim);
            }
        }
    }
    coalesce_physical_storeys(
        &mut spatial,
        &mut occurrences,
        &mut bindings,
        &storey_claims,
    );
    let assemblies = compose_typed_stair_assemblies(
        &typed_stairs,
        &spatial,
        &mut occurrences,
        &mut bindings,
        &mut logical,
    )?;
    let mut manifest = json!({"schema":"tomo.ifc-exact-model-mapping/1","expected_revision":r.native_revision,"mapping":{"project":project,"spatial":spatial,"materials":[],"occurrences":occurrences},"profiles":profiles,"openings":[],"fills":[],"source_occurrences":native_occurrences,"logical_products":logical});
    if !assemblies.is_empty() {
        manifest["mapping"]["assemblies"] = json!(assemblies);
    }
    let mut unlinked_fillings = BTreeMap::new();
    for b in &bindings {
        if matches!(b["ifc_class"].as_str(), Some("door" | "window")) {
            let id = required(b, "component_id")?;
            unlinked_fillings.insert(id.to_owned(),json!({"filling_component_id":id,"ifc_uuid":b["ifc_uuid"],"class":b["ifc_class"],"reason":"native opening relationship export not performed in material mapping"}));
        }
    }
    let unlinked_fillings = unlinked_fillings.into_values().collect::<Vec<_>>();
    let opening_state = if opening_rows.is_empty() && unlinked_fillings.is_empty() {
        "not_requested"
    } else {
        "unlinked_until_native_opening_export_verified"
    };
    let mut binding = json!({"schema":"tomoai.cad2bim-ifc-source-binding/1","progressive_receipt_sha256":hash_file(receipt)?,"native_checkpoint_sha256":r.native_checkpoint_sha256,"native_revision":r.native_revision,"stages":stages,"append_receipts":append_chain,"retired_components":r.retired_components,"correction_proofs":r.correction_proofs,"components":bindings,"logical_products":logical,"accepted_opening_bindings":opening_rows,"opening_relationship_state":opening_state,"unlinked_filling_components":unlinked_fillings,"physical_registration_verified":physical_registration,"measurement_verified":measurement,"identity_basis":"stable_original_stage_logical_component_id","native_graph_verified":true,"ifc_export_performed":false});
    if !assemblies.is_empty() {
        binding["ifc_assemblies"] = json!(assemblies);
        binding["source_logical_component_count"] = json!(r.logical_component_count);
        binding["ifc_represented_leaf_count"] = json!(logical.len());
    }
    if let Some(codec) = r.native_checkpoint_schema {
        binding["native_checkpoint_schema"] = json!(codec);
    }
    Ok(Cad2bimIfcMapping {
        manifest,
        source_binding: binding,
    })
}

/// Export actual source-bound openings on an immutable progressive source.
/// The original document remains untouched; only the isolated exchange copy
/// receives verified native cutter geometry.
pub fn export_cad2bim_ifc_progressive(
    receipt: &Path,
    checkpoint: &Path,
    native_cli: &Path,
    pin: &str,
    out: &Path,
) -> Result<OpeningIfcExport> {
    let base = prepare_cad2bim_ifc_progressive_mapping(receipt, checkpoint)?;
    let intents = base.source_binding["accepted_opening_bindings"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    export_bound(receipt, checkpoint, native_cli, pin, out, base, &intents)
}

#[cfg(test)]
mod physical_storey_tests {
    use super::*;
    fn claim(key: &str, role: &str, nominal_mm: i64, pair: Option<DatumPair>) -> StoreyClaim {
        StoreyClaim {
            level: PhysicalLevel {
                registration: "common-registration".into(),
                sources: vec![
                    ("architectural".into(), "a".into(), "a-inventory".into()),
                    ("structural".into(), "s".into(), "s-inventory".into()),
                ],
                key: key.into(),
            },
            role: role.into(),
            basis: if role == "structural" {
                "source_structural_interval_lower"
            } else {
                "source_architectural_finished_floor_candidate"
            }
            .into(),
            nominal_mm,
            pair,
            owner_upper: None,
        }
    }
    #[test]
    fn owner_finished_floor_requires_same_actual_upper_interval() {
        let mut architectural = claim("floor_1", "architectural", 0, None);
        let mut structural = claim("floor_1", "structural", 0, None);
        architectural.basis = "owner_finished_floor".into();
        structural.basis = "owner_finished_floor".into();
        let witness = ("actual-table".into(), "interval_floor_1_upper".into(), 3800);
        architectural.owner_upper = Some(witness.clone());
        structural.owner_upper = Some(witness);
        assert_eq!(
            shared_level_datum(&[&architectural, &structural]),
            Some((0, None))
        );
        structural.owner_upper.as_mut().unwrap().0 = "different-table".into();
        assert_eq!(shared_level_datum(&[&architectural, &structural]), None);
    }
    #[test]
    fn shared_source_wall_lineage_inherits_each_native_host() {
        let owner = claim(
            "upper",
            "architectural",
            3200,
            Some(DatumPair {
                receipt_sha256: "actual-pair".into(),
                architectural_mm: 3200,
                structural_mm: 3050,
            }),
        );
        let plural = json!({
            "old_component_id": "old-shared-wall",
            "new_host_component_ids": ["host-left", "host-right"],
            "retained_remainders": [{"component_id":"remainder"}]
        });
        let single = json!({
            "old_component_id": "old-adjacent-wall",
            "new_host_component_id": "host-left",
            "retained_remainders": []
        });
        let draft = json!({"wall_replacement_lineage":[plural.clone(), single.clone()]});
        let retired = [("old-shared-wall", plural), ("old-adjacent-wall", single)]
            .into_iter()
            .map(|(id, line)| RetiredLogicalComponent {
                component_id: id.into(),
                stage_id: "old-stage".into(),
                original_occurrence_bindings: vec![],
                source_reclassification_evidence: json!({"wall_replacement_lineage":line}),
                actual_removed_root_ids: vec![],
            })
            .collect::<Vec<_>>();
        let prior = BTreeMap::from([
            (
                ("old-stage".into(), "old-shared-wall".into()),
                owner.clone(),
            ),
            (
                ("old-stage".into(), "old-adjacent-wall".into()),
                owner.clone(),
            ),
        ]);
        let inherited = replacement_storey_claims(&draft, &retired, &prior);
        assert_eq!(inherited.len(), 3);
        for id in ["host-left", "host-right", "remainder"] {
            assert_eq!(inherited.get(id), Some(&owner));
        }
    }

    #[test]
    fn source_pair_coalesces_containment_without_grouping_same_name_or_nearby_z() {
        let pair = DatumPair {
            receipt_sha256: "actual-pair".into(),
            architectural_mm: 3200,
            structural_mm: 3050,
        };
        let claims = BTreeMap::from([
            (
                "structural-row".into(),
                claim("upper", "structural", 3050, None),
            ),
            (
                "architectural-row".into(),
                claim("upper", "architectural", 3200, Some(pair.clone())),
            ),
            (
                "separate-row".into(),
                claim("other", "structural", 3200, None),
            ),
            (
                "conflict-structural".into(),
                claim("conflict", "structural", 3049, None),
            ),
            (
                "conflict-architectural".into(),
                claim("conflict", "architectural", 3200, Some(pair)),
            ),
        ]);
        let mut spatial = claims
            .iter()
            .map(|(id, c)| {
                json!({
                    "id":id,"kind":"storey","name":"level-1","uuid":id,"aggregation_uuid":id,
                    "world_frame":{"origin":{"z": c.nominal_mm as f64 / 1000.0}}
                })
            })
            .collect::<Vec<_>>();
        // The first stage identity survives, not the sorted key.
        spatial.sort_by_key(|s| if s["id"] == "structural-row" { 0 } else { 1 });
        let mut occurrences = spatial
            .iter()
            .map(|r| {
                json!({"storey_id":r["id"],
            "uuid":r["id"],"world_identity_unchanged":true})
            })
            .collect::<Vec<_>>();
        let before_occurrences = occurrences.clone();
        let mut bindings = spatial.iter().map(|r|json!({
            "cumulative_storey_id":r["id"],"nominal_elevation_mm":claims[r["id"].as_str().unwrap()].nominal_mm
        })).collect::<Vec<_>>();
        coalesce_physical_storeys(&mut spatial, &mut occurrences, &mut bindings, &claims);
        assert_eq!(spatial.len(), 4);
        let storey = spatial
            .iter()
            .find(|s| s["id"] == "structural-row")
            .unwrap();
        assert_eq!(storey["uuid"], "structural-row");
        assert_eq!(storey["name"], "upper");
        assert_eq!(storey["world_frame"]["origin"]["z"], 3.2);
        for (new, old) in occurrences.iter().zip(before_occurrences) {
            assert_eq!(new["uuid"], old["uuid"]);
            assert_eq!(
                new["world_identity_unchanged"],
                old["world_identity_unchanged"]
            );
            if old["storey_id"] == "architectural-row" {
                assert_eq!(new["storey_id"], "structural-row");
            } else {
                assert_eq!(new["storey_id"], old["storey_id"]);
            }
        }
        assert_eq!(bindings[0]["nominal_elevation_mm"], 3050);
        assert_eq!(bindings[0]["ifc_storey_elevation_mm"], 3200);
        assert_eq!(
            bindings[0]["source_datum_pair"]["structural_datum_mm"],
            3050
        );
        assert!(spatial
            .iter()
            .any(|s| s["id"] == "separate-row" && s["name"] == "other"));
        assert!(spatial.iter().any(|s| s["id"] == "conflict-structural"));
        assert!(spatial.iter().any(|s| s["id"] == "conflict-architectural"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "retained actual source-bound progressive IFC export"]
    fn actual_retained_progressive_storey_export() {
        let env_path = |name| PathBuf::from(std::env::var_os(name).expect(name));
        let cp = env_path("TOMO_PROGRESSIVE_NATIVE_CP");
        let receipt = env_path("TOMO_PROGRESSIVE_DRAFT_RECEIPT");
        let out = env_path("TOMO_PROGRESSIVE_IFC_PROOF");
        let native = env_path("TOMO_CAD2BIM_NATIVE_CLI");
        let native_pin = std::env::var("TOMO_CAD2BIM_NATIVE_PIN").unwrap();
        let expected_levels: usize = std::env::var("TOMO_EXPECTED_PHYSICAL_STOREYS")
            .unwrap()
            .parse()
            .unwrap();
        let cp_before = hash_file(&cp).unwrap();
        let receipt_before = hash_file(&receipt).unwrap();
        assert!(!out.exists());
        let prepared = prepare_cad2bim_ifc_progressive_mapping(&receipt, &cp).unwrap();
        let levels = rows(&prepared.manifest["mapping"]["spatial"])
            .unwrap()
            .iter()
            .filter(|s| s["kind"] == "storey")
            .collect::<Vec<_>>();
        eprintln!(
            "actual retained storeys: {}",
            json!(levels.iter().map(|s| {
            let parts = rows(&prepared.manifest["mapping"]["occurrences"]).unwrap();
            json!({"id":s["id"],"name":s["name"],"elevation_m":s["world_frame"]["origin"]["z"],
                "actual_part_count":parts.iter().filter(|p| p["storey_id"] == s["id"]).count()})
        }).collect::<Vec<_>>())
        );
        assert_eq!(levels.len(), expected_levels);
        assert_eq!(
            levels
                .iter()
                .map(|s| s["name"].as_str().unwrap())
                .collect::<BTreeSet<_>>()
                .len(),
            expected_levels
        );
        let exported =
            export_cad2bim_ifc_progressive(&receipt, &cp, &native, &native_pin, &out).unwrap();
        assert_eq!(exported.result["actual_ifc_exported"], true);
        assert_eq!(exported.result["source_unchanged"], true);
        assert!(exported.ifc.is_file());
        assert_eq!(hash_file(&cp).unwrap(), cp_before);
        assert_eq!(hash_file(&receipt).unwrap(), receipt_before);
    }
}
