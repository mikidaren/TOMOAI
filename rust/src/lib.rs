//! TOMOAI Rust core; TOMO3D remains the sole geometry authority.
pub mod construction_cad_sidecar;
pub mod construction_knowledge;
pub mod construction_knowledge_import;
pub mod contracts;
pub mod explicit_host_context;
pub mod feedback;
pub mod goal;
pub mod goal_planner;
pub mod host;
pub mod host_readonly_review;
pub mod isolated_draft_request;
#[cfg(feature = "kernel-fixture")]
pub mod kernel_bridge;
pub mod mcp;
pub mod planner;
pub mod request;
pub mod semantics;
pub mod site_evidence;
pub mod source_resolution_policy;
pub mod types;

pub mod architectural_reference_batch;
pub mod architectural_reference_box;
pub mod ask;
pub mod cad_diagnostic;
pub mod cad_height_conversation;
pub mod cad_height_decision;
pub mod cad_height_reply;
pub mod cad_reference;
pub mod cad_reference_batch;
pub mod cad_reference_request;
pub mod cad_reviewed_evidence;
pub mod cad_source_audit;
pub mod cad_user_review;
pub mod cad_wall_band;
pub mod cad_wall_draft;
pub mod cad_wall_execute;
pub mod concept_export_plan;
pub mod delivery_request;
pub mod delivery_status;
pub mod durable_native_review;
pub mod edit_intent;
pub mod goal_workflow;
pub mod model_review;
pub mod move_contract;
pub mod move_planner;
pub mod move_semantics;
pub mod native_component_review;
pub mod native_review_view;
pub mod opening_contract;
pub mod opening_evidence;
pub mod opening_native_review;
pub mod opening_planner;
pub mod optimization;
pub mod optimization_evidence;
pub mod osm_inventory;
pub mod osm_site_request;
pub mod osm_site_review;
pub mod provider_contract;
pub mod recovery_journal;
pub mod reference_batch;
pub mod reference_evidence;
pub mod site_profile;
pub mod site_profile_batch;
pub mod source_receipt;

pub mod architectural_assembly;

pub mod roof_evidence;

pub mod facade_observation;
pub mod facade_pattern;

pub mod reference_session;

pub mod reference_runner;

pub mod drawing_annotation;
pub mod evidence_reference_concept;
pub mod local_facade_planes;
pub mod local_roof_silhouette;
pub mod public_source_acquisition;
pub mod reference_authority_catalog;
pub mod reference_camera;
pub mod reference_identity;
pub mod reference_identity_media;
pub mod reference_identity_summary;
pub mod reference_identity_transport;
pub mod reference_numeric_ledger;
pub mod reference_perception_host;
pub mod reference_provider;
pub mod reference_public_discovery;
pub mod reference_roof_fit;
pub mod reference_roof_variant;
pub mod reference_source_variant;
pub mod reference_subject_scope;

pub mod acquired_reference_concept;

pub mod reference_role_selection;

pub mod reference_image_roi;

pub(crate) mod preliminary_design_review;
pub mod reference_skill;

pub mod reference_input;

pub mod reference_loggia_family;

pub mod reference_structural_grid;

pub mod reference_floor_ordinals;

pub mod reference_grid_concept_repair;

pub mod reference_depth_concept;

pub mod reference_visual_qa;

pub mod reference_typical_section;

mod reference_section_stack;

pub mod reference_section_stack_variant;

pub mod reference_document_assembly;
mod selected_cad_views;

pub mod parametric_wall_blueprint;

pub mod provider_usage;

pub mod simple_box_intent;

#[path = "bin/agent_compatible_cli.rs"]
pub mod agent_compatible_cli;
#[cfg(not(target_arch = "wasm32"))]
pub mod desktop_agent_embedded;
#[cfg(not(target_arch = "wasm32"))]
pub mod desktop_agent_run;
pub mod desktop_plan;
pub mod desktop_session;

pub mod analytic_native_runner;
pub mod component_layout;
pub mod component_layout_analytic;
mod curtain_wall_family;
mod door_family;
pub mod planar_region;
mod profile_prism;
mod railing_family;
mod raw_rect_loft;
mod rectangular_panel_grid;
pub mod reference_building_plan;
mod simple_profile;
mod stair_family;
mod stair_plate_family;
mod tier_nominal;
mod wall_opening_family;
pub mod window_family;

pub mod agent_cad_binding;
pub mod agent_loop;
pub mod agent_loopback;
pub mod agent_numeric_binding;
pub mod architectural_intent;
pub mod associated_wall;
mod floor_registration;
pub mod wall_ui_session;

pub mod agent_provider;
pub mod visual_feedback;

pub mod public_research_mcp;

pub(crate) mod commons_image;

pub mod opencode_provider;

mod architectural_dyadic;

pub mod parametric_building;

pub mod parametric_building_native;

mod axis_grid_fingerprint;
#[cfg(not(target_arch = "wasm32"))]
pub mod cad2bim_ifc_mapping;
#[cfg(not(target_arch = "wasm32"))]
pub mod cad2bim_ifc_opening_exchange;
#[cfg(not(target_arch = "wasm32"))]
pub mod cad2bim_ifc_progressive_mapping;
mod cad_axis_registration;
mod cad_ink_roi;
mod cad_reference_set_reader;
mod cad_sheet_titles;
mod cad_untitled_ink;
mod crop_role_evidence;
pub mod desktop_reference_progress;
pub mod dwg_reference_set;
pub(crate) mod dxf_building_evidence;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_case_envelope;
#[cfg(not(target_arch = "wasm32"))]
mod dxf_case_families;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_case_family_review;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_case_horizontal;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_case_input;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_case_mcp;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_case_pipeline;
pub mod dxf_component_draft;
pub mod dxf_level_tables;
pub mod dxf_prepared_pages;
pub mod dxf_progressive_append;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_reconstruct_case;
pub mod dxf_reference_collection;
mod dxf_reference_title_association;
pub mod dxf_semantic_inventory;
pub mod dxf_sheet_registration;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_source_explicit_plates;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_source_family_execute;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_source_family_register;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_source_family_stage;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_source_joint_material;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_source_vertical_datums;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_source_visual_roi;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_spatial_roi_candidates;
#[cfg(not(target_arch = "wasm32"))]
pub mod dxf_stair_railing_source;
#[cfg(not(target_arch = "wasm32"))]
pub mod explicit_ifc_export;
mod local_cad_region;
pub mod local_cad_source;
pub mod local_pdf_drawing;
pub mod local_pdf_scan_agent;
pub mod native_preview_capture;
pub mod native_reference_document;
pub mod reference_visual_revision;
pub mod source_schedule_resume;

mod room_enclosure_family;

mod dxf_roof_receiving;
pub mod dxf_source_roof;
pub mod dxf_source_wall_hosts;
mod pitched_plate;
pub mod professional_floor_resume;
mod profile_to_plane;
mod sloped_column;
mod switchback_stair_family;
mod wall_side_opening;
