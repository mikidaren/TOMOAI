//! Strict, read-only delivery transport. These wire records describe
//! caller declarations, not verified receipts or authorization. Every
//! report is produced by the existing scope-specific status functions.
use crate::{
    delivery_status::*,
    goal::parse_goal,
    reference_evidence::parse_reference_evidence,
    request::strict_json,
    types::{ErrorCode, Fault, Result, MAX_SAFE_INTEGER},
};
use serde::{
    de::{value::MapAccessDeserializer, MapAccess, Visitor},
    Deserialize, Deserializer, Serialize,
};
use serde_json::{json, Value};
use std::{fmt, marker::PhantomData};

/// Struct serde can accept positional arrays. This wrapper requires a named
/// map at every transport DTO boundary, including optional nested records.
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Named<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named delivery record")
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
/// Required field with named object or explicit null. Missing fields are
/// not treated as implicit evidence decisions.
struct NullableNamed<T>(Option<Named<T>>);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for NullableNamed<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = NullableNamed<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("named delivery record or null")
            }
            fn visit_none<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(NullableNamed(None))
            }
            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Self::Value, E> {
                Ok(NullableNamed(None))
            }
            fn visit_some<D: Deserializer<'de>>(
                self,
                d: D,
            ) -> std::result::Result<Self::Value, D::Error> {
                Named::deserialize(d).map(|v| NullableNamed(Some(v)))
            }
        }
        d.deserialize_option(V(PhantomData))
    }
}
// Private transport records mirror only declarations. No Deserialize on
// DeliveryStatus, receipt provenance, StageStatus, VerifiedScope or Full.
macro_rules! dto{
    ($dto:ident => $target:ident {$($field:ident:$ty:ty),+ $(,)?})=>{
        #[derive(Deserialize)]
        #[serde(rename_all="camelCase",deny_unknown_fields)]
        struct $dto{$($field:$ty),+}
        impl From<$dto> for $target{
            fn from(v:$dto)->Self{Self{$($field:v.$field.into()),+}}
        }
    }
}
dto!(NativeNominalDto => DeclaredNativeNominal {
    native_receipt_sha256:String,source_sha256:String,checkpoint_sha256:String,
    ap214_sha256:String,ap242_sha256:String
});
dto!(IndependentNominalDto => DeclaredIndependentNominal {
    receipt_sha256:String,native_receipt_sha256:String,source_sha256:String,checkpoint_sha256:String,
    ap214_sha256:String,ap242_sha256:String,dimensions_mm:[u64;3],reported_closed_single_solids:[bool;2]
});
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NominalReceiptsDto {
    source_evidence_sha256: String,
    native: NullableNamed<NativeNominalDto>,
    independent: NullableNamed<IndependentNominalDto>,
}
impl From<NominalReceiptsDto> for DeclaredNominalReceipts {
    fn from(v: NominalReceiptsDto) -> Self {
        Self {
            source_evidence_sha256: v.source_evidence_sha256,
            native: v.native.0.map(|n| n.0.into()),
            independent: v.independent.0.map(|n| n.0.into()),
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum CadRefusalDto {
    EncodingNotCertified,
    UnsupportedOrMalformedSource,
}
impl From<CadRefusalDto> for CadRefusal {
    fn from(v: CadRefusalDto) -> Self {
        match v {
            CadRefusalDto::EncodingNotCertified => Self::EncodingNotCertified,
            CadRefusalDto::UnsupportedOrMalformedSource => Self::UnsupportedOrMalformedSource,
        }
    }
}
dto!(CadDiagnosticDto => DeclaredCadDiagnostic {
    diagnostic_receipt_sha256:String,original_before_sha256:String,original_after_sha256:String,
    modelspace_records:u64,legacy_curves:u64,refusal:CadRefusalDto
});
dto!(SiteDiagnosticDto => DeclaredSiteDiagnostic {
    source_manifest_sha256:String,raw_response_sha256:String,subset_sha256:String,ring_diagnostic_sha256:String,
    raw_bytes:u64,subset_bytes:u64,subset_nodes:u64,subset_ways:u64,subset_relations:u64,
    missing_member_ways:u64,conditional_finer_grid_candidate:bool
});
dto!(SiteNativeDto => DeclaredSiteNativePrism {
    source_oracle_sha256:String,source_profile_sha256:String,source_subset_sha256:String,
    native_topology_receipt_sha256:String,native_cli_sha256:String,checkpoint_sha256:String,body_archive_sha256:String,
    source_nodes:u64,reported_height_mm:u64,
    source_concept_area_m2_fraction:[u64;2],source_concept_volume_m3_fraction:[u64;2],
    reported_native_vertices:u64,reported_native_edges:u64,reported_native_faces:u64,
    reported_closed_shell_and_source_edges:bool
});
dto!(SiteStepRefusalDto => DeclaredSiteStepRefusal {
    receipt_sha256:String,source_profile_sha256:String,native_cli_sha256:String,checkpoint_sha256:String,body_archive_sha256:String,
    ap214_refusal_sha256:String,ap242_refusal_sha256:String,both_refused_convex_only_without_step:bool
});

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum DeliveryRequest {
    Goal {
        goal: Value,
    },
    Nominal {
        #[serde(rename = "referenceEvidence")]
        reference_evidence: Value,
        receipts: Named<NominalReceiptsDto>,
    },
    CadDiagnostic {
        diagnostic: Named<CadDiagnosticDto>,
    },
    OsmData {
        diagnostic: Named<SiteDiagnosticDto>,
    },
    OsmPrism {
        diagnostic: Named<SiteDiagnosticDto>,
        native: Named<SiteNativeDto>,
        refusal: Named<SiteStepRefusalDto>,
    },
}
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeliveryEnvelope {
    Report { report: DeliveryStatus },
    Refuse { code: ErrorCode, message: String },
}
fn failure(f: Fault) -> DeliveryEnvelope {
    DeliveryEnvelope::Refuse {
        code: f.code,
        message: f.message,
    }
}
pub fn bad_delivery_request() -> DeliveryEnvelope {
    failure(Fault::new(
        ErrorCode::InvalidIntent,
        "交付状态入口只接受严格、64KiB内的声明记录，不接受完成度、验证、权限或执行字段。",
    ))
}
/// All transport numbers are unsigned, bounded integers. No silent binary64
/// coercion of large identifiers or exact integer fractions from JS clients.
fn safe_numbers(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.as_u64().is_some_and(|x| x <= MAX_SAFE_INTEGER),
        Value::Array(a) => a.iter().all(safe_numbers),
        Value::Object(m) => m.values().all(safe_numbers),
        _ => true,
    }
}
fn summarize(req: DeliveryRequest) -> Result<DeliveryStatus> {
    match req {
        DeliveryRequest::Goal { goal } => summarize_unrun_goal(&parse_goal(&goal.to_string())?),
        DeliveryRequest::Nominal {
            reference_evidence,
            receipts,
        } => summarize_declared_reference(
            &parse_reference_evidence(&reference_evidence.to_string())?,
            &receipts.0.into(),
        ),
        DeliveryRequest::CadDiagnostic { diagnostic } => {
            summarize_declared_cad_diagnostics(&diagnostic.0.into())
        }
        DeliveryRequest::OsmData { diagnostic } => {
            summarize_declared_site_diagnostics(&diagnostic.0.into())
        }
        DeliveryRequest::OsmPrism {
            diagnostic,
            native,
            refusal,
        } => summarize_declared_site_native_prism(
            &diagnostic.0.into(),
            &native.0.into(),
            &refusal.0.into(),
        ),
    }
}
/// The transport caller must parse raw bytes with request::strict_json first
/// to reject duplicates before a JSON Value could collapse them. Recheck the
/// normalized input budget/depth here for direct typed callers as well.
pub fn run_delivery_request(value: Value) -> (DeliveryEnvelope, i32) {
    let Ok(encoded) = serde_json::to_vec(&value) else {
        return (bad_delivery_request(), 2);
    };
    if !value.is_object() || strict_json(&encoded).is_err() || !safe_numbers(&value) {
        return (bad_delivery_request(), 2);
    }
    if value["kind"] == "nominal"
        && !value["receipts"].as_object().is_some_and(|m| {
            m.len() == 3
                && ["sourceEvidenceSha256", "native", "independent"]
                    .iter()
                    .all(|k| m.contains_key(*k))
        })
    {
        return (bad_delivery_request(), 2);
    }
    let Ok(req) = serde_json::from_value::<DeliveryRequest>(value) else {
        return (bad_delivery_request(), 2);
    };
    match summarize(req) {
        Ok(report) => (DeliveryEnvelope::Report { report }, 0),
        Err(f) => (failure(f), 2),
    }
}

fn closed(properties: Value) -> Value {
    let keys: Vec<_> = properties
        .as_object()
        .expect("static object schema")
        .keys()
        .cloned()
        .collect();
    json!({"type":"object","properties":properties,"required":keys,"additionalProperties":false})
}
fn branch(kind: &str, mut properties: Value) -> Value {
    properties
        .as_object_mut()
        .expect("static object schema")
        .insert("kind".into(), json!({"const":kind}));
    closed(properties)
}
fn fixed_array(n: u64, item: Value) -> Value {
    json!({"type":"array","items":item,"minItems":n,"maxItems":n})
}
fn optional_object(o: Value) -> Value {
    json!({"anyOf":[o,{"type":"null"}]})
}
fn goal_schema() -> Value {
    let level = json!({"const":"hard"});
    let req_bool =
        |key: &str| closed(json!({"key":{"const":key},"level":level,"value":{"const":true}}));
    let preference = closed(
        json!({"key":{"const":"detail_level"},"level":{"const":"preference"},"value":{"enum":["documented_features","main_massing","conceptual"]}}),
    );
    let fact = closed(
        json!({"topic":{"enum":["building_identity","envelope_dimensions","building_levels","interior_dimensions","measurement_datum","source_rights","file_units","plan_elevation_relation","vertical_dimensions","wall_thickness","source_handles","unsupported_entities","objective","protected_scope","baseline_geometry","hard_constraints","independent_metric","region_boundary","coordinate_reference_system","footprints","building_heights","planning_constraints"]},"status":{"enum":["unknown","user_statement","source_reported","derived","assumption","conflict"]}}),
    );
    closed(json!({
        "schema":{"const":"tomoai.goal/1"},
        "goalKind":{"enum":["reference_reconstruction","cad_reconstruction","design_optimization","site_massing"]},
        "userGoal":{"type":"string","minLength":1,"maxLength":16384},
        "source":{"enum":["public_research","local_cad","current_design","open_street_map","unspecified"]},
        "scope":closed(json!({"subjectSlot":{"enum":["reference_building","cad_reference","current_design","site_region"]},"destination":{"const":"isolated_draft"}})),
        "constraints":{"type":"array","items":{"oneOf":[req_bool("preserve_existing_project"),req_bool("editable_exact_geometry"),preference]},"minItems":2,"maxItems":3},
        "requestedFidelity":{"enum":["evidence_bounded","conceptual"]},
        "budgetProfile":{"enum":["standard_preview","local_only"]},
        "factNeeds":{"type":"array","items":fact,"minItems":5,"maxItems":6}
    }))
}
/// Shared CLI/MCP public schema. It advertises declaration-only inputs, not
/// output state or authority. The Rust domain validators still enforce
/// cross-receipt links and conditional goal/geometry invariants.
pub fn delivery_request_schema() -> Value {
    let sha = json!({"type":"string","pattern":"^[0-9a-f]{64}$","minLength":64,"maxLength":64});
    let count = json!({"type":"integer","minimum":0,"maximum":MAX_SAFE_INTEGER});
    let positive = json!({"type":"integer","minimum":1,"maximum":MAX_SAFE_INTEGER});
    let b = json!({"type":"boolean"});
    let native = closed(
        json!({"nativeReceiptSha256":sha,"sourceSha256":sha,"checkpointSha256":sha,"ap214Sha256":sha,"ap242Sha256":sha}),
    );
    let independent = closed(
        json!({"receiptSha256":sha,"nativeReceiptSha256":sha,"sourceSha256":sha,"checkpointSha256":sha,"ap214Sha256":sha,"ap242Sha256":sha,
        "dimensionsMm":fixed_array(3,positive.clone()),"reportedClosedSingleSolids":fixed_array(2,b.clone())}),
    );
    let receipts = closed(
        json!({"sourceEvidenceSha256":sha,"native":optional_object(native),"independent":optional_object(independent)}),
    );
    let cad = closed(
        json!({"diagnosticReceiptSha256":sha,"originalBeforeSha256":sha,"originalAfterSha256":sha,
        "modelspaceRecords":count,"legacyCurves":count,"refusal":{"enum":["encoding_not_certified","unsupported_or_malformed_source"]}}),
    );
    let osm = closed(
        json!({"sourceManifestSha256":sha,"rawResponseSha256":sha,"subsetSha256":sha,"ringDiagnosticSha256":sha,
        "rawBytes":positive,"subsetBytes":positive,"subsetNodes":count,"subsetWays":count,"subsetRelations":count,
        "missingMemberWays":count,"conditionalFinerGridCandidate":b}),
    );
    let prism = closed(
        json!({"sourceOracleSha256":sha,"sourceProfileSha256":sha,"sourceSubsetSha256":sha,"nativeTopologyReceiptSha256":sha,"nativeCliSha256":sha,"checkpointSha256":sha,"bodyArchiveSha256":sha,
        "sourceNodes":{"type":"integer","minimum":3,"maximum":MAX_SAFE_INTEGER/3},"reportedHeightMm":positive,
        "sourceConceptAreaM2Fraction":fixed_array(2,positive.clone()),"sourceConceptVolumeM3Fraction":fixed_array(2,positive.clone()),
        "reportedNativeVertices":count,"reportedNativeEdges":count,"reportedNativeFaces":count,"reportedClosedShellAndSourceEdges":b}),
    );
    let refusal = closed(
        json!({"receiptSha256":sha,"sourceProfileSha256":sha,"nativeCliSha256":sha,"checkpointSha256":sha,"bodyArchiveSha256":sha,
        "ap214RefusalSha256":sha,"ap242RefusalSha256":sha,"bothRefusedConvexOnlyWithoutStep":b}),
    );
    // Reuse the same closed evidence object already advertised by workflow.
    let evidence =
        crate::mcp::workflow_schema()["properties"]["referenceEvidence"]["anyOf"][0].clone();
    json!({"type":"object","oneOf":[
        branch("goal",json!({"goal":goal_schema()})),
        branch("nominal",json!({"referenceEvidence":evidence,"receipts":receipts})),
        branch("cad_diagnostic",json!({"diagnostic":cad})),
        branch("osm_data",json!({"diagnostic":osm})),
        branch("osm_prism",json!({"diagnostic":osm,"native":prism,"refusal":refusal}))
    ]})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goal::{GoalKind, GoalRequest, GoalSource};
    const REF_EVIDENCE: &str =
        include_str!("../../benchmarks/results/marseille-nominal-envelope/source-evidence.json");
    const REF_NATIVE: &str =
        include_str!("../../benchmarks/results/marseille-nominal-envelope/native-receipt.json");
    const REF_READER: &str =
        include_str!("../../benchmarks/results/marseille-nominal-envelope/freecad-receipt.json");
    const CAD: &str = include_str!("../../benchmarks/wish/public-cad/receipt.json");
    const OSM: &str = include_str!("../../benchmarks/wish/real-site-marseille/manifest.json");
    const MATH: &str =
        include_str!("../../benchmarks/results/marseille-osm-prism/source-oracle.json");
    const PRISM_NATIVE: &str =
        include_str!("../../benchmarks/results/marseille-osm-prism/native-topology-receipt.json");
    const PRISM_REFUSAL: &str =
        include_str!("../../benchmarks/results/marseille-osm-prism/step-export-receipt.json");
    fn read(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }
    fn actual_nominal() -> Value {
        let native = read(REF_NATIVE);
        let independent = read(REF_READER);
        let files = &native["files"];
        let source = &files["source-evidence.json"]["sha256"];
        json!({"kind":"nominal","referenceEvidence":read(REF_EVIDENCE),"receipts":{
            "sourceEvidenceSha256":source,
            "native":{"nativeReceiptSha256":independent["native_receipt_sha256"],"sourceSha256":source,
                "checkpointSha256":files["created.checkpoint.json"]["sha256"],"ap214Sha256":files["nominal-ap214.step"]["sha256"],"ap242Sha256":files["nominal-ap242.step"]["sha256"]},
            "independent":{"receiptSha256":"85d9bb174b318aa69ecf10f013c3231711059f9d9d468fab2df7aeb69856c1cc",
                "nativeReceiptSha256":independent["native_receipt_sha256"],"sourceSha256":independent["source_sha256"],"checkpointSha256":independent["checkpoint_sha256"],
                "ap214Sha256":independent["results"][0]["sha256"],"ap242Sha256":independent["results"][1]["sha256"],
                "dimensionsMm":[135000,24000,56000],"reportedClosedSingleSolids":[true,true]}
        }})
    }
    fn actual_cad() -> Value {
        let v = read(CAD);
        assert_eq!(v["strictNativeCheckpointExists"], false);
        let h = &v["source"]["sha256"];
        json!({"kind":"cad_diagnostic","diagnostic":{
            "diagnosticReceiptSha256":"c2965c723c0ed9e1c2d0aea7fbf13756304e2e6ac23baece40b85c8273c7e824",
            "originalBeforeSha256":h,"originalAfterSha256":h,"modelspaceRecords":v["rawInventory"]["modelspaceRecords"],
            "legacyCurves":21,"refusal":"encoding_not_certified"}})
    }
    fn osm_diagnostic() -> Value {
        let v = read(OSM);
        json!({"sourceManifestSha256":"9c76e9838dc6a05ac71aa1b03c1cb181eca7e523bd7cfe0d4a7759ddeb04b218",
            "rawResponseSha256":v["rawSha256"],"subsetSha256":v["subset"]["sha256"],
            "ringDiagnosticSha256":"f7c0e5092b82d43b951e067185e39d2c4c0edc303a6ca74258c8f020b2045d07",
            "rawBytes":v["rawBytes"],"subsetBytes":v["subset"]["bytes"],"subsetNodes":v["subset"]["nodeCount"],
            "subsetWays":v["subset"]["wayCount"],"subsetRelations":v["subset"]["relationCount"],
            "missingMemberWays":v["missingWayMembers"].as_array().unwrap().len(),"conditionalFinerGridCandidate":true})
    }
    fn actual_prism() -> Value {
        let math = read(MATH);
        let native = read(PRISM_NATIVE);
        let denied = read(PRISM_REFUSAL);
        let files = &native["files"];
        let rejects = &denied["files"];
        let frac = |key: &str| {
            let (a, b) = math[key].as_str().unwrap().split_once('/').unwrap();
            [a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap()]
        };
        json!({"kind":"osm_prism","diagnostic":osm_diagnostic(),
            "native":{"sourceOracleSha256":"f4b2b9ec9b6ff4e9835f1031713141d124efbcf7d8c8af780a47f7e1b5893a8e",
              "sourceProfileSha256":math["source_profile_sha256"],"sourceSubsetSha256":math["source_subset_sha256"],
              "nativeTopologyReceiptSha256":"0c51080eaa85fced9b6fc253559c84722e47c789398ce6f549b605b746a892ad",
              "nativeCliSha256":native["native_cli_sha256"],"checkpointSha256":files["created.checkpoint.json"]["sha256"],"bodyArchiveSha256":files["actual-body.json"]["sha256"],
              "sourceNodes":math["node_ids"].as_array().unwrap().len(),"reportedHeightMm":56000,
              "sourceConceptAreaM2Fraction":frac("area_fraction_m2"),"sourceConceptVolumeM3Fraction":frac("volume_fraction_m3"),
              "reportedNativeVertices":70,"reportedNativeEdges":105,"reportedNativeFaces":37,"reportedClosedShellAndSourceEdges":true},
            "refusal":{"receiptSha256":"cd064716e7b727e404fbcb7480beaebde238c15db8e43b62dc996f519d0ea7d2",
              "sourceProfileSha256":rejects["source.json"]["sha256"],"nativeCliSha256":denied["native_cli_sha256"],
              "checkpointSha256":rejects["created.checkpoint.json"]["sha256"],"bodyArchiveSha256":rejects["actual-body.json"]["sha256"],
              "ap214RefusalSha256":rejects["export-ap214.stderr"]["sha256"],"ap242RefusalSha256":rejects["export-ap242.stderr"]["sha256"],
              "bothRefusedConvexOnlyWithoutStep":true}
        })
    }
    fn report(v: Value, completion: Completion) -> DeliveryStatus {
        let (env, code) = run_delivery_request(v);
        assert_eq!(code, 0, "{env:?}");
        let DeliveryEnvelope::Report { report } = env else {
            panic!("report expected")
        };
        assert_eq!(report.completion(), completion);
        assert_eq!(report.verified_scope(), VerifiedScope::None);
        report
    }
    fn invalid(v: Value) {
        let (env, code) = run_delivery_request(v);
        assert_eq!(code, 2, "{env:?}");
        assert!(matches!(env, DeliveryEnvelope::Refuse { .. }));
    }
    #[test]
    fn all_five_real_record_shapes_are_declaration_only() {
        let goal = GoalRequest::new(
            GoalKind::ReferenceReconstruction,
            "用户愿望".into(),
            GoalSource::PublicResearch,
        );
        report(
            json!({"kind":"goal","goal":goal}),
            Completion::NeedsEvidence,
        );
        let n = report(actual_nominal(), Completion::Partial);
        assert!(matches!(
            n.scope(),
            DeliveredScope::NominalRectangularEnvelope {
                dimensions_mm: [135000, 24000, 56000],
                ..
            }
        ));
        let d = report(actual_cad(), Completion::Blocked);
        assert!(matches!(
            d.scope(),
            DeliveredScope::CadDiagnosticsOnly {
                modelspace_records: 35,
                legacy_curves: 21
            }
        ));
        let d = report(
            json!({"kind":"osm_data","diagnostic":osm_diagnostic()}),
            Completion::Partial,
        );
        assert!(matches!(
            d.scope(),
            DeliveredScope::OsmDataDiagnosticsOnly {
                missing_member_ways: 1,
                ..
            }
        ));
        let p = report(actual_prism(), Completion::Partial);
        assert!(matches!(
            p.scope(),
            DeliveredScope::OsmNativePrismTopologyOnly {
                reported_native_vertices: 70,
                reported_native_edges: 105,
                reported_native_faces: 37,
                ..
            }
        ));
    }
    #[test]
    fn rejects_forged_authority_status_positional_omissions_and_links() {
        for (key, v) in [
            ("completion", json!("full")),
            ("verifiedScope", json!("nominal_rectangular_envelope")),
            ("writeAuthorized", json!(true)),
            ("commit", json!(true)),
            ("tool", json!("execute")),
        ] {
            let mut request = actual_nominal();
            request[key] = v;
            invalid(request);
        }
        let mut request = actual_nominal();
        request["receipts"]["independent"]["provenance"] = json!("runner_bound");
        invalid(request);
        let mut request = actual_nominal();
        request["receipts"]["native"] = json!([]);
        invalid(request);
        let mut request = actual_nominal();
        request["receipts"]
            .as_object_mut()
            .unwrap()
            .remove("independent");
        invalid(request);
        let mut request = actual_nominal();
        request["receipts"]["independent"]["checkpointSha256"] = json!("0".repeat(64));
        invalid(request);
        let mut request = actual_prism();
        request["native"]["reportedNativeEdges"] = json!(MAX_SAFE_INTEGER + 1);
        invalid(request);
        let mut request = actual_prism();
        request["refusal"]["bothRefusedConvexOnlyWithoutStep"] = json!(false);
        invalid(request);
        let mut request = actual_prism();
        request["refusal"]["stepArtifact"] = json!("fake.step");
        invalid(request);
        invalid(json!({"kind":"osm_data","diagnostic":[]}));
        invalid(json!({"kind":"verified","report":{}}));
        invalid(json!({"kind":"goal","goal":[]}));
        assert!(strict_json(br#"{"kind":"goal","\u006bind":"nominal"}"#).is_err());
        let mut request = actual_nominal();
        request["receipts"]["native"] = Value::Null;
        request["receipts"]["independent"] = Value::Null;
        report(request, Completion::Partial);
    }
    #[test]
    fn schema_has_exact_closed_branches_and_required_nullable_receipts() {
        let schema = delivery_request_schema();
        let cases = schema["oneOf"].as_array().unwrap();
        assert_eq!(cases.len(), 5);
        assert_eq!(
            cases
                .iter()
                .map(|c| c["properties"]["kind"]["const"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["goal", "nominal", "cad_diagnostic", "osm_data", "osm_prism"]
        );
        assert!(cases.iter().all(|c| c["additionalProperties"] == false));
        let receipts = &cases[1]["properties"]["receipts"];
        for k in ["native", "independent"] {
            assert!(receipts["required"].as_array().unwrap().contains(&json!(k)));
            assert_eq!(receipts["properties"][k]["anyOf"][1]["type"], "null");
        }
    }
}
