use serde_json::{json, Value};
use tomoai_core::{
    architectural_reference_box::{propose_architectural_reference_box, AssumedHeight},
    cad_diagnostic::CadDiagnosticEvidence,
    cad_reference::CadReferenceSelection,
    concept_export_plan::{plan_concept_export, ConceptExportFormat, ConceptExportScope},
    types::Snapshot,
};
pub const CAD: &[u8] = include_bytes!("../../../wish/public-cad-followup/house-plan.dxf");
pub const REPORT: &[u8] =
    include_bytes!("../../../wish/public-cad-followup/strict-inspect.json");
pub const PROMPT: &str = "我给你一份CAD，帮我按这张图做一个概念模型。";
pub fn evidence() -> CadDiagnosticEvidence<'static> {
    CadDiagnosticEvidence {
        source_sha256: Some("ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"),
        report_sha256: Some("94e94313d24d4e2ede2cb1097c0309c2d8fd9da2fb80d465e1636464c949a239"),
        source_bytes: Some(CAD),
    }
}
pub fn selections() -> [CadReferenceSelection; 4] {
    [0, 1, 2, 3].map(|fragment_index| CadReferenceSelection {
        source_ordinal: 1,
        fragment_index,
    })
}
pub fn snapshot() -> Snapshot {
    Snapshot {
        session: "m15-fixture-session".into(),
        document: "m15-fixture-document".into(),
        revision: 7,
        selection_version: 2,
        plane_version: 1,
        selection_count: 0,
        selection_editable: false,
        selection_exact: false,
    }
}
/// Explicit isolated approval by the *test harness* to create a new fixture
/// body. This does not reinterpret the test answer as a user authorization.
pub fn prepare_isolated_export(height: &AssumedHeight) -> Value {
    let ev = evidence();
    let keys = selections();
    let c = propose_architectural_reference_box(REPORT, &ev, &keys, height).unwrap();
    let plan = |format| {
        plan_concept_export(
            REPORT,
            &ev,
            &keys,
            height,
            &c,
            ConceptExportScope::IsolatedConcept,
            format,
        )
        .unwrap()
    };
    let a = plan(ConceptExportFormat::StepAp214);
    let b = plan(ConceptExportFormat::StepAp242);
    let av = a.batch_json().unwrap();
    assert_eq!(av, b.batch_json().unwrap());
    json!({
        "batch":serde_json::from_str::<Value>(&av).unwrap(),
        "body_id":a.body_id(),"ap214":a.argv(),"ap242":b.argv(),
        "source_provenance":a.provenance()
    })
}
