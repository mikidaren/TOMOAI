//! Output-only plan for an isolated source-bound CAD concept.
//! Native TOMO3D performs exchange; this module grants no host authority.
use crate::{
    architectural_reference_batch::{bind_isolated_concept_box, IsolatedConceptBatch},
    architectural_reference_box::{ArchitecturalReferenceBoxProposal, AssumedHeight},
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::CadReferenceSelection,
    types::{ErrorCode, Fault, Result},
};
use serde::Serialize;
use serde_json::{json, Value};
const CHECKPOINT: &str = "concept.checkpoint.json";
const MAPPING: &str = "concept.mapping.json";
const REVISION: u64 = 1;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConceptExportScope {
    IsolatedConcept,
    SourceBuildingBim,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConceptExportFormat {
    StepAp214,
    StepAp242,
    Ifc4,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConceptExportProvenance<'a> {
    pub schema: &'static str,
    pub scope: ConceptExportScope,
    pub format: ConceptExportFormat,
    pub fixture_body_id: &'a str,
    pub expected_isolated_revision: u64,
    pub candidate: &'a ArchitecturalReferenceBoxProposal,
    pub source_identity_binding_only: bool,
    pub height_is_hypothetical: bool,
    pub source_building_title: Option<&'a str>,
    pub source_author: Option<&'a str>,
    pub source_date: Option<&'a str>,
    pub synthetic_ifc_containment: bool,
    pub is_existing_building_bim: bool,
    pub execution_performed: bool,
    pub export_independently_verified: bool,
}
#[derive(Debug)]
pub struct ConceptExportPlan {
    batch: IsolatedConceptBatch,
    format: ConceptExportFormat,
}
impl ConceptExportPlan {
    pub fn body_id(&self) -> &str {
        self.batch.body_id()
    }
    pub fn batch_json(&self) -> Result<String> {
        self.batch.batch_json()
    }
    pub fn argv(&self) -> Vec<&str> {
        let id = self.body_id();
        match self.format {
            ConceptExportFormat::StepAp214 => vec![
                "kernel",
                "step",
                CHECKPOINT,
                "--body-id",
                id,
                "--schema",
                "ap214",
                "--out",
                "concept-ap214.step",
            ],
            ConceptExportFormat::StepAp242 => vec![
                "kernel",
                "step",
                CHECKPOINT,
                "--body-id",
                id,
                "--schema",
                "ap242",
                "--out",
                "concept-ap242.step",
            ],
            ConceptExportFormat::Ifc4 => vec![
                "kernel",
                "ifc-export",
                CHECKPOINT,
                "--body-id",
                id,
                "--mapping",
                MAPPING,
                "--out",
                "concept.ifc",
            ],
        }
    }
    pub fn mapping_json(&self) -> Result<Option<String>> {
        if self.format != ConceptExportFormat::Ifc4 {
            return Ok(None);
        }
        serde_json::to_string(&ifc_mapping(self.body_id()))
            .map(Some)
            .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "无法编码隔离 IFC 概念映射"))
    }
    pub fn provenance(&self) -> ConceptExportProvenance<'_> {
        ConceptExportProvenance {
            schema: "tomoai.concept-export-provenance/1",
            scope: ConceptExportScope::IsolatedConcept,
            format: self.format,
            fixture_body_id: self.body_id(),
            expected_isolated_revision: REVISION,
            candidate: self.batch.proposal(),
            source_identity_binding_only: true,
            height_is_hypothetical: true,
            source_building_title: None,
            source_author: None,
            source_date: None,
            synthetic_ifc_containment: self.format == ConceptExportFormat::Ifc4,
            is_existing_building_bim: false,
            execution_performed: false,
            export_independently_verified: false,
        }
    }
}
/// Caller choice is not authority to execute, publish, overwrite or disclose.
pub fn plan_concept_export(
    raw: &[u8],
    evidence: &CadDiagnosticEvidence<'_>,
    selection: &[CadReferenceSelection],
    height: &AssumedHeight,
    candidate: &ArchitecturalReferenceBoxProposal,
    scope: ConceptExportScope,
    format: ConceptExportFormat,
) -> Result<ConceptExportPlan> {
    if scope != ConceptExportScope::IsolatedConcept {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "概念棱柱不能导出为真实建筑 BIM",
        ));
    }
    let batch = bind_isolated_concept_box(raw, evidence, selection, height, candidate)?;
    Ok(ConceptExportPlan { batch, format })
}
// Fixed fixture-only UUIDs, never suitable for IFC federation or real BIM.
fn uuid(n: u8) -> String {
    format!("00000000-0000-4000-8000-{n:012x}")
}
fn placeholder(id: &str, kind: &str, parent: &str, name: &str, n: u8) -> Value {
    json!({"id":id,"uuid":uuid(n),"name":name,"parent_id":parent,"aggregation_uuid":uuid(n+1),"kind":kind,
 "world_frame":{"origin":{"x":0.,"y":0.,"z":0.},"x_axis":{"x":1.,"y":0.,"z":0.},"y_axis":{"x":0.,"y":1.,"z":0.},"normal":{"x":0.,"y":0.,"z":1.}}})
}
fn ifc_mapping(id: &str) -> Value {
    json!({"schema":"tomo.ifc-exact-mapping/1","expected_revision":REVISION,"body_id":id,"mapping":{
      "project":{"id":"concept-project","uuid":uuid(1),"name":"Concept only - synthetic project container"},
      "spatial":[
        placeholder("concept-site","site","concept-project","Synthetic site - no real site",2),
        placeholder("concept-building","building","concept-site","Synthetic building container - no real building",4),
        placeholder("concept-storey","storey","concept-building","Synthetic storey container - no real storey",6)],
      "materials":[],"occurrences":[{"body_id":id,"uuid":uuid(8),"name":"Concept volume - hypothetical height",
        "storey_id":"concept-storey","containment_uuid":uuid(9),"class":"building_element_proxy","layer":null,"material":null,"quantity":null}]
    }})
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::architectural_reference_box::{propose_architectural_reference_box, HeightBasis};
    const RAW: &[u8] =
        include_bytes!("../../benchmarks/wish/public-cad-followup/strict-inspect.json");
    const SRC: &[u8] = include_bytes!("../../benchmarks/wish/public-cad-followup/house-plan.dxf");
    fn evidence() -> CadDiagnosticEvidence<'static> {
        CadDiagnosticEvidence {
            source_sha256: Some("ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"),
            report_sha256: Some("94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239"),
            source_bytes: Some(SRC),
        }
    }
    fn keys() -> [CadReferenceSelection; 4] {
        std::array::from_fn(|i| CadReferenceSelection {
            source_ordinal: 1,
            fragment_index: i,
        })
    }
    fn height() -> AssumedHeight {
        AssumedHeight {
            height_mm: 3000,
            basis: HeightBasis::UserExplicitConceptual,
        }
    }
    fn candidate() -> ArchitecturalReferenceBoxProposal {
        propose_architectural_reference_box(RAW, &evidence(), &keys(), &height()).unwrap()
    }
    fn plan(format: ConceptExportFormat) -> ConceptExportPlan {
        plan_concept_export(
            RAW,
            &evidence(),
            &keys(),
            &height(),
            &candidate(),
            ConceptExportScope::IsolatedConcept,
            format,
        )
        .unwrap()
    }
    #[test]
    fn exact_step_routes_and_full_provenance() {
        let candidate = candidate();
        for (format, token, slot) in [
            (
                ConceptExportFormat::StepAp214,
                "ap214",
                "concept-ap214.step",
            ),
            (
                ConceptExportFormat::StepAp242,
                "ap242",
                "concept-ap242.step",
            ),
        ] {
            let p = plan(format);
            assert_eq!(
                p.argv(),
                [
                    "kernel",
                    "step",
                    CHECKPOINT,
                    "--body-id",
                    p.body_id(),
                    "--schema",
                    token,
                    "--out",
                    slot
                ]
            );
            assert!(p.mapping_json().unwrap().is_none());
            let s = p.provenance();
            assert_eq!(s.candidate, &candidate);
            assert_eq!(s.candidate.source.diagnostic.omitted_records, 67);
            assert_eq!(s.candidate.source.unselected_fragment_count, 438);
            assert!(
                s.height_is_hypothetical
                    && !s.synthetic_ifc_containment
                    && !s.execution_performed
                    && !s.export_independently_verified
            );
        }
    }
    #[test]
    fn ifc_public_wire_proxy_only() {
        let p = plan(ConceptExportFormat::Ifc4);
        assert_eq!(
            p.argv(),
            [
                "kernel",
                "ifc-export",
                CHECKPOINT,
                "--body-id",
                p.body_id(),
                "--mapping",
                MAPPING,
                "--out",
                "concept.ifc"
            ]
        );
        let v: Value = serde_json::from_str(&p.mapping_json().unwrap().unwrap()).unwrap();
        assert_eq!(v["schema"], "tomo.ifc-exact-mapping/1");
        assert_eq!(v["expected_revision"], 1);
        let m = &v["mapping"];
        assert_eq!(m["occurrences"].as_array().unwrap().len(), 1);
        assert_eq!(m["materials"], json!([]));
        let o = &m["occurrences"][0];
        assert_eq!(o["class"], "building_element_proxy");
        assert_eq!(o["body_id"], p.body_id());
        for key in ["material", "quantity", "layer"] {
            assert!(o.get(key).is_some_and(Value::is_null));
        }
        assert!(m["project"]["name"].as_str().unwrap().contains("synthetic"));
        for row in m["spatial"].as_array().unwrap() {
            assert!(row["name"].as_str().unwrap().starts_with("Synthetic"));
        }
        let s = p.provenance();
        assert!(
            s.synthetic_ifc_containment && !s.is_existing_building_bim && !s.execution_performed
        );
        assert!(
            s.source_building_title.is_none()
                && s.source_author.is_none()
                && s.source_date.is_none()
        );
    }
    #[test]
    fn refuses_scope_receipt_height_and_candidate_drift() {
        let mut c = candidate();
        let f = ConceptExportFormat::Ifc4;
        let s = ConceptExportScope::IsolatedConcept;
        assert!(plan_concept_export(
            RAW,
            &evidence(),
            &keys(),
            &height(),
            &c,
            ConceptExportScope::SourceBuildingBim,
            f
        )
        .is_err());
        let mut h = height();
        h.height_mm += 500;
        assert!(plan_concept_export(RAW, &evidence(), &keys(), &h, &c, s, f).is_err());
        let mut e = evidence();
        e.report_sha256 = e.source_sha256;
        assert!(plan_concept_export(RAW, &e, &keys(), &height(), &c, s, f).is_err());
        c.executable = true;
        assert!(plan_concept_export(RAW, &evidence(), &keys(), &height(), &c, s, f).is_err());
    }
}
