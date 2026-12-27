//! Built-in, bounded skill discovery. Neither third-party text nor a model
//! reply can add a skill or grant tool / geometry execution authority.
use crate::types::{ErrorCode, Fault, Result};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const ID: &str = "reference-architecture-modeling";
pub const VERSION: &str = "12";
const BODY: &str = include_str!("../../skills/reference-architecture-modeling/SKILL.md");
pub(crate) const CONSTRUCTION_RELATIONSHIPS: &str = include_str!(
    "../../skills/reference-architecture-modeling/references/construction-relationships.md"
);
const REFERENCE: &str =
    include_str!("../../skills/reference-architecture-modeling/references/host-workflow.md");

const WISH_BODY: &str = include_str!("../../skills/wishful-masterwork-reconstruction/SKILL.md");
const PUBLIC_METHODS: &str =
    include_str!("../../skills/wishful-masterwork-reconstruction/references/public-methods.md");
const SOURCE_PACK: &str =
    include_str!("../../skills/wishful-masterwork-reconstruction/references/source-pack.md");
const DETAIL_BODY: &str = include_str!("../../skills/architectural-detail-modeling/SKILL.md");
const DETAIL_CARDS: &str = include_str!(
    "../../skills/architectural-detail-modeling/references/construction-knowledge-schema.md"
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillDescriptor {
    pub id: &'static str,
    pub version: &'static str,
    pub load_tool: &'static str,
    pub authority: &'static str,
    pub provider_call_authorized: bool,
    pub execution_authorized: bool,
}
pub fn descriptor() -> SkillDescriptor {
    SkillDescriptor {
        id: ID,
        version: VERSION,
        load_tool: "tomoai_get_skill",
        authority: "planning_and_review_only",
        provider_call_authorized: false,
        execution_authorized: false,
    }
}
pub fn load_skill(id: &str) -> Result<Value> {
    if id != ID {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "unknown built-in skill id",
        ));
    }
    let instructions = format!("{BODY}\n{CONSTRUCTION_RELATIONSHIPS}\n{WISH_BODY}\n{DETAIL_BODY}");
    let digest = Sha256::digest(
        format!("{instructions}\n{REFERENCE}\n{PUBLIC_METHODS}\n{SOURCE_PACK}\n{DETAIL_CARDS}")
            .as_bytes(),
    )
    .iter()
    .map(|x| format!("{x:02x}"))
    .collect::<String>();
    Ok(
        json!({"schema":"tomoai.builtin-skill/1","descriptor":descriptor(),"instructions":instructions,
        "references":[{"name":"host-workflow.md","content":REFERENCE},{"name":"public-methods.md","content":PUBLIC_METHODS},{"name":"source-pack.md","content":SOURCE_PACK},{"name":"construction-knowledge-schema.md","content":DETAIL_CARDS}],"instruction_sha256":digest,
        "stages":[
          {"id":"evidence_identity","gate":"source_identity_epoch_and_scope_review","implemented_local_entry":"prepare-reference-input","source_role_review":"review-acquired-reference-roles","input_schema":"tomoai.reference-input-bundle/2","identity_boundary":"known-other exclusion requires declared review bound to decoded pixels; unverified references remain unbound"},
          {"id":"structure","gate":"visual_mass_and_reversible_level_scheme; measured_claims_require_source_evidence","implemented_local_entry":"prepare-acquired-reference-concept","evidence_tools":["review-acquired-floor-ordinals","review-reference-structural-grid","prepare-typical-section-concept"],"representative_section_execution":"run-typical-section-concept","capability_boundary":"reported modular arithmetic and schematic interlocking section only; actual building floor positions not implemented"},
          {"id":"representative_family","gate":"parametric_unit_prototypes_variants_placements_and_protected_voids","implemented_local_entry":"prepare-source-glazing-loggia-family","planning_tools":["tomoai_prepare_component_layout","tomoai_prepare_analytic_component_layout","tomoai_prepare_architectural_assembly","tomoai_prepare_parametric_wall_blueprint"],"parametric_blueprint_entry":"prepare-parametric-wall-blueprint","parametric_blueprint_tool":"tomoai_prepare_parametric_wall_blueprint","execution_local_entry":"run-source-glazing-loggia-family","capability_boundary":"isolated fixed glazing and default continuous two-flight stair plate parameter recipes; optional legacy mass-stair recipe; fixed cardinal wall Blueprint; live associative family update not implemented"},
          {"id":"native_assembly","gate":"native_closed_placed_components","detail_skill":"architectural-detail-modeling","detail_validation_required":["actual_support_and_contact","assembly_layering","declared_protected_clearance","depth_correct_display"],"implemented_local_entry":"run-acquired-reference-concept","document_assembly_entry":"run-reference-document-assembly","image_concept_entry":"run-reference-image-concept","capability_boundary":"isolated native checkpoints and verified document graph; no desktop/3dm claim"},
          {"id":"visual_comparison","gate":"independent_view_geometry_color_variable_openings_and_public_band_residuals","implemented_local_entry":"review-acquired-reference-details","comparison_local_entry":"compare-reference-views","capability_boundary":"unclassified pixel evidence / same approximate view local edge diagnostics; separate material/type/semantic checks required and not yet automated"},
          {"id":"bounded_repair","gate":"improvement_without_regression","implemented_local_entry":"prepare-reference-grid-concept-repair","execution_local_entry":"run-reference-grid-concept-repair","optional_depth_candidate":["prepare-reference-depth-concept","run-reference-depth-concept"],"capability_boundary":"bounded grid/depth candidate and local pixel acceptance gate; general multi-family repair and independent visual equivalence not implemented"}
        ],"actual_model_calls":0,"actual_network_calls":0,"actual_geometry_generated":false,"execution_authorized":false}),
    )
}
