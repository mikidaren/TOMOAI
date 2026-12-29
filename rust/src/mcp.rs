//! Read-only, bounded MCP stdio transport for the Rust planner. No CAD writes.
use crate::delivery_request::{delivery_request_schema, run_delivery_request};
use crate::request::{
    run_goal_request, run_model_review_request, run_move_request, run_opening_request, run_request,
    run_workflow_request, strict_json, strict_json_bounded, MAX_INPUT_BYTES,
};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

mod knowledge_review;
pub use knowledge_review::KnowledgeReviewMcp;
const MAX_FRAMES: usize = 256;
pub(crate) const MAX_AGENT_MCP_FRAME_BYTES: usize = crate::agent_loop::REPLY + 1024;
/// Trusted local compiled-plan response; the agent sends only its compact
/// observation to the provider. Keep the wire envelope within the existing
/// agent MCP reader's bound, not the former unrelated 128 KiB tool limit.
pub(crate) const MAX_AGENT_MCP_REPLY_BYTES: usize = 2 * 1024 * 1024;
const MAX_COMPILED_LAYOUT_REPLY_BYTES: usize = MAX_AGENT_MCP_REPLY_BYTES - 1024;
const VERSION: &str = "2025-11-25";
const TOOL: &str = "tomoai_plan";
const GOAL_TOOL: &str = "tomoai_goal_intake";
const MOVE_TOOL: &str = "tomoai_move";
const OPENING_TOOL: &str = "tomoai_opening_check";
const WORKFLOW_TOOL: &str = "tomoai_goal_workflow";
const DELIVERY_TOOL: &str = "tomoai_delivery_report";
const ASK_TOOL: &str = "tomoai_ask";
const OPTIMIZE_TOOL: &str = "tomoai_optimize_column_grid";
const OSM_SITE_TOOL: &str = "tomoai_osm_site_review";
const REVIEW_TOOL: &str = "tomoai_review_external_proposal";
const NATIVE_REVIEW_TOOL: &str = "tomoai_review_native_evidence";
const DESKTOP_PLAN_TOOL: &str = "tomoai_desktop_plan";
const USAGE_TOOL: &str = "tomoai_review_provider_usage";
const PARAM_BUILD_TOOL: &str = "tomoai_prepare_parametric_building";
const PARAM_WALL_TOOL: &str = "tomoai_prepare_parametric_wall_blueprint";
const SKILL_TOOL: &str = "tomoai_get_skill";
const REFERENCE_SESSION_TOOL: &str = "tomoai_plan_reference_session";
const FACADE_TOOL: &str = "tomoai_review_facade";
const ROOF_GRID_TOOL: &str = "tomoai_review_roof_grid";
const FAMILY_LAYOUT_TOOL: &str = "tomoai_prepare_family_layout";
const COMPONENT_LAYOUT_TOOL: &str = "tomoai_prepare_component_layout";
const ANALYTIC_LAYOUT_TOOL: &str = "tomoai_prepare_analytic_component_layout";
const ASSEMBLY_TOOL: &str = "tomoai_prepare_architectural_assembly";
const ISOLATED_PREPARE_TOOL: &str = "tomoai_prepare_isolated_draft";
fn allowed(v: &Value, required: &[&str], optional: &[&str]) -> bool {
    v.as_object().is_some_and(|m| {
        required.iter().all(|k| m.contains_key(*k))
            && m.keys()
                .all(|k| required.contains(&k.as_str()) || optional.contains(&k.as_str()))
    })
}
fn valid_id(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.len() <= 128)
        || v.as_i64()
            .is_some_and(|n| n.unsigned_abs() <= crate::types::MAX_SAFE_INTEGER)
}
fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn response(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
fn closed(properties: Value) -> Value {
    let required: Vec<_> = properties.as_object().unwrap().keys().cloned().collect();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
pub fn tool_schema() -> Value {
    let s = json!({"type":"string","minLength":1});
    let n = json!({"type":"integer","minimum":0,"maximum":crate::types::MAX_SAFE_INTEGER});
    let b = json!({"type":"boolean"});
    closed(json!({
        "input":{"type":"string"},
        "capability": closed(json!({"protocolMajor":n,"hostVersion":s,"operations":{"type":"array","items":s,"maxItems":4096,"uniqueItems":true},"maxNew":n,"preview":b,"undo":b,"writeAuthorized":b})),
        "snapshot":closed(json!({"session":s,"document":s,"revision":n,"selectionVersion":n,"planeVersion":n,"selectionCount":n,"selectionEditable":b,"selectionExact":b}))
    }))
}
pub fn opening_schema() -> Value {
    let string = json!({"type":"string"});
    let uint = json!({"type":"integer","minimum":0,"maximum":crate::types::MAX_SAFE_INTEGER});
    let coord = json!({"type":"integer","minimum":-(crate::types::MAX_SAFE_INTEGER as i64),"maximum":crate::types::MAX_SAFE_INTEGER});
    let vector = |n| json!({"type":"array","items":coord,"minItems":n,"maxItems":n});
    let optional = |v| json!({"anyOf":[v,{"type":"null"}]});
    let owner = closed(
        json!({"session":string,"document":string,"revision":uint,"selection_version":uint,"plane_version":uint,"wall_body_id":string,"opening_id":string,"entry_face_id":string,"exit_face_id":string,"entry_rim_loop_id":string,"exit_rim_loop_id":string,"jamb_face_ids":{"type":"array","items":string,"minItems":4,"maxItems":4},"declared_body_archive_sha256":string}),
    );
    let evidence = closed(
        json!({"grade":{"enum":["unverified","synthetic_fixture","caller_supplied_owner_evidence"]},"owner":optional(owner),"frame":{"enum":["world_xz_thickness_y","other_or_unknown"]},"wall":optional(closed(json!({"min":vector(3),"max":vector(3)}))),"opening":optional(closed(json!({"x":vector(2),"y":vector(2),"z":vector(2)}))),"declared_rectangular_wall":{"type":"boolean"},"declared_through_opening":{"type":"boolean"},"opening_count":optional(json!({"type":"integer","minimum":0}))}),
    );
    json!({"type":"object","properties":{"input":{"type":"string"},"evidence":optional(evidence)},"required":["input"],"additionalProperties":false})
}
pub fn workflow_schema() -> Value {
    let string = json!({"type":"string","minLength":1});
    let positive = json!({"type":"integer","minimum":1,"maximum":1000000000});
    let source = closed(json!({"url":string,"title":string,"retrievedDate":string}));
    let claim = closed(
        json!({"claimId":string,"axis":{"enum":["length","width","height"]},"valueMm":positive,"precision":{"anyOf":[{"enum":["reported_nominal","unknown"]},closed(json!({"measured_with_resolution_mm":positive}))]},"status":{"enum":["reported","observed","derived","assumed"]},"source":source}),
    );
    let evidence = closed(
        json!({"schema":{"const":"tomoai.reference-evidence/1"},"subject":string,"claims":{"type":"array","items":claim,"maxItems":64}}),
    );
    json!({"type":"object","properties":{"input":{"type":"string"},"referenceEvidence":{"anyOf":[evidence,{"type":"null"}]}},"required":["input"],"additionalProperties":false})
}
pub fn optimize_schema() -> Value {
    let mm = json!({"type":"integer","minimum":1,"maximum":1000000000});
    let baseline = closed(
        json!({"source":{"const":"single_selected_column"},"evidence":{"const":"caller_declared"},"countIncludingSource":{"type":"integer","minimum":2,"maximum":257},"axis":{"enum":["positive_x","negative_x","positive_y","negative_y"]},"spacingMm":mm,"columnWidthMm":mm}),
    );
    let constraints = closed(
        json!({"minClearGapMm":mm,"maxSpanMm":{"anyOf":[mm,{"type":"null"}]},"preserveSource":{"const":true},"preserveCount":{"const":true},"preserveColumnWidth":{"const":true},"protectUnselected":{"const":true}}),
    );
    closed(
        json!({"schema":{"const":"tomoai.optimization-evidence/1"},"objective":{"const":"compress_span"},"baseline":baseline,"constraints":constraints}),
    )
}
#[derive(Default, PartialEq)]
enum State {
    #[default]
    New,
    Negotiated,
    Ready,
}
#[derive(Default)]
struct Server {
    state: State,
    research: Option<crate::public_research_mcp::Session>,
    pdf: Option<crate::local_pdf_drawing::PdfPageReview>,
    cad_region: Option<crate::local_cad_region::CadRegionSession>,
    scoped_box: Option<Value>,
    #[cfg(not(target_arch = "wasm32"))]
    source_replacements: Option<crate::dxf_progressive_append::SourceReplacementSession>,
    #[cfg(not(target_arch = "wasm32"))]
    source_families: Option<crate::dxf_source_family_register::RegisteredSourceFamilySession>,
    #[cfg(not(target_arch = "wasm32"))]
    dxf_case: Option<crate::dxf_case_mcp::DxfCaseSession>,
}
impl Server {
    fn dxf_case_tool_enabled(&self, name: &Value) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            name == crate::dxf_case_mcp::TOOL && self.dxf_case.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            false
        }
    }
    fn source_replacement_tool_enabled(&self, name: &Value) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            name == crate::dxf_progressive_append::SOURCE_REPLACEMENT_TOOL
                && self.source_replacements.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            false
        }
    }

    fn source_family_tool_enabled(&self, name: &Value) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            name == crate::dxf_source_family_register::TOOL && self.source_families.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = name;
            false
        }
    }
    fn dispatch(&mut self, raw: Value) -> Option<Value> {
        self.dispatch_at(
            raw,
            std::time::Instant::now() + std::time::Duration::from_secs(90),
        )
    }
    fn dispatch_at(&mut self, raw: Value, deadline: std::time::Instant) -> Option<Value> {
        let id = if valid_id(&raw["id"]) {
            raw["id"].clone()
        } else {
            Value::Null
        };
        if !allowed(&raw, &["jsonrpc", "method"], &["id", "params"])
            || raw["jsonrpc"] != "2.0"
            || raw["method"].as_str().is_none()
            || (raw.get("id").is_some() && id.is_null())
        {
            return Some(error(id, -32600, "Invalid Request"));
        }
        let method = raw["method"].as_str().unwrap();
        let p = raw.get("params");
        if id.is_null() {
            if method == "notifications/initialized"
                && self.state == State::Negotiated
                && p.is_none_or(|v| allowed(v, &[], &["_meta"]))
            {
                self.state = State::Ready;
            }
            return None;
        }
        let mut result = match method {
            "ping" => {
                if p.is_none_or(|v| allowed(v, &[], &["_meta"])) {
                    response(id, json!({}))
                } else {
                    error(id, -32602, "Invalid params")
                }
            }
            "initialize" => {
                if self.state != State::New {
                    error(id, -32600, "Already initialized")
                } else if let Some(v) = p.filter(|v| {
                    allowed(
                        v,
                        &["protocolVersion", "capabilities", "clientInfo"],
                        &["_meta"],
                    ) && v["protocolVersion"].is_string()
                        && v["capabilities"].is_object()
                        && v["clientInfo"]["name"].is_string()
                        && v["clientInfo"]["version"].is_string()
                }) {
                    let asked = v["protocolVersion"].as_str().unwrap();
                    let chosen =
                        if ["2024-11-05", "2025-03-26", "2025-06-18", VERSION].contains(&asked) {
                            asked
                        } else {
                            VERSION
                        };
                    self.state = State::Negotiated;
                    response(
                        id,
                        json!({"protocolVersion":chosen,"capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"tomoai-offline-plan","version":env!("CARGO_PKG_VERSION")}}),
                    )
                } else {
                    error(id, -32602, "Invalid initialize params")
                }
            }
            _ if self.state != State::Ready => error(id, -32002, "Initialize first"),
            "tools/list" => {
                if p.is_none_or(|v| allowed(v, &[], &["_meta"])) {
                    response(
                        id,
                        json!({"tools":[{"name":TOOL,"description":"Offline TOMOAI intent and descriptive preview. No CAD connection, object binding, execution, commit or model call.","inputSchema":tool_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":GOAL_TOOL,"description":"Classify architectural wishes into an isolated, evidence-bounded goal intake or ask for missing evidence. No retrieval, model call, or geometry execution.","inputSchema":closed(json!({"input":{"type":"string"}})),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":MOVE_TOOL,"description":"Offline selected-root world displacement proposal. No CAD connection, object binding, or execution.","inputSchema":tool_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":OPENING_TOOL,"description":"Read-only existing-window opening proposal and optional conditional integer evidence check. Real host binding is unsupported; never executes CAD.","inputSchema":opening_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":WORKFLOW_TOOL,"description":"Bounded evidence workflow and nominal envelope candidate from caller data. Does not retrieve sources, generate CAD, execute, or authorize writes.","inputSchema":workflow_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":DELIVERY_TOOL,"description":"Scope-limited report of declared source and geometry evidence, not authenticated or executed CAD.","inputSchema":delivery_request_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":ASK_TOOL,"description":"Unified natural language intake. Route one complete edit or architectural goal, clarify ambiguity, never execute.","inputSchema":closed(json!({"input":{"type":"string"}})),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":OPTIMIZE_TOOL,"description":"Exact conditional fixed-count one-axis column spacing comparison with explicit minimum gap; no existing model edit, compliance or real optimization claim.","inputSchema":optimize_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":REVIEW_TOOL,"description":"Review separately supplied untrusted model candidate only when local ask is unrecognized. No provider invocation, network, binding, approval, preview or execution.","inputSchema":closed(json!({"input":{"type":"string"},"externalOutput":{"type":"string"},"allowedOperations":{"type":"array","items":{"enum":["array_linear","move","reference_reconstruction","cad_reconstruction","design_optimization","site_massing"]},"maxItems":6,"uniqueItems":true}})),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":OSM_SITE_TOOL,"description":"Read-only versioned small OSM building way review from exact local XML and source receipt. Does not fetch, infer height, or generate CAD.","inputSchema":crate::osm_site_request::osm_site_request_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":NATIVE_REVIEW_TOOL,"description":"Review supplied isolated native evidence. No paths, URLs, CAD or write authority. Encoded MCP frame limit 64 KiB; use local CLI stdin for larger packets (total encoded budget 32 MiB, per-artifact limits apply).","inputSchema":crate::native_review_view::native_review_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":ISOLATED_PREPARE_TOOL,"description":"Prepare an unexecuted batch candidate for a new isolated checkpoint from supported supplied evidence. No CAD connection or write authority. Large packets require local CLI stdin.","inputSchema":crate::isolated_draft_request::isolated_prepare_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":ASSEMBLY_TOOL,"description":"Compile declared conceptual building component families to unexecuted isolated native batches, with no host or write authority. Large packets use local CLI stdin.","inputSchema":crate::architectural_assembly::assembly_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":ROOF_GRID_TOOL,"description":"Review a supplied numeric roof surface grid and derive bounded sampled-height patch candidates. No network, semantic recognition or CAD execution. Large input via local CLI.","inputSchema":crate::roof_evidence::roof_grid_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":FACADE_TOOL,"description":"Review supplied RGB pixels and declared plane calibration to derive opening hypotheses and isolated component candidate. No model or user project writes; large packets use local CLI.","inputSchema":crate::facade_observation::facade_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":REFERENCE_SESSION_TOOL,"description":"Route a natural language reference reconstruction goal, consume supplied evidence observations and plan an isolated native draft. No provider/network calls or model writes. Large packets use CLI stdin.","inputSchema":crate::reference_session::reference_session_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":DESKTOP_PLAN_TOOL,"description":"Versioned local desktop planning handoff. Only unbound typed intent and correlation ID; no project authority or geometry execution.","inputSchema":crate::desktop_plan::schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":USAGE_TOOL,"description":"Review only supplied service usage counters, null if missing. No provider request, keys, prices, prompt, project data or CAD access.","inputSchema":crate::provider_usage::schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":PARAM_WALL_TOOL,"description":"Compile fixed straight wall centerlines and editable thickness controls into a native Blueprint and isolated exact bake candidate. No CAD execution or live associative update.","inputSchema":crate::parametric_wall_blueprint::schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":COMPONENT_LAYOUT_TOOL,"description":"Compile declared reusable orthogonal component prototypes, instances, material slots and protected voids to an unexecuted assembly plan and document template. Optional hosted_window_families selects self-authored fixed_rectangular_window/1 dimensions and paired host placements; stair_families selects straight_solid_stair/1 total rise, risers, width, tread depth, direction and optional landing. These expand ordinary reusable native members; no live family binding. Optional support_graph declares exact instance/part/repeat selectors and intended vertical bearing; version 2 may explicitly declare X/Y lateral non-bearing contacts. Nominal check first, independent native cold proof required. No inferred support, structural assessment, source identity proof or host write.","inputSchema":crate::component_layout::layout_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":SKILL_TOOL,"description":"Load the fixed built-in reference architecture modeling workflow selected by tomoai_ask; no provider, network, CAD or write authority.","inputSchema":closed(json!({"id":{"type":"string","enum":[crate::reference_skill::ID]}})),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":ANALYTIC_LAYOUT_TOOL,"description":"Compile reusable precise rectangular prisms, circular cylinders, annular closed walls, simple cardinal profile extrusions (concave allowed), and continuous stair_plate_families with an integral landing and sloped underside, two-station rectangular lofts (parallel XY rectangles, independent sizes and top offset), thin exact two-station rounded corner bands with fixed or common-datum scaled centers and certified separating planes, and convex straight-edged profile prisms (axis 0/1/2, local polygon on cyclic other axes; 3–16 points; no holes) into an unexecuted Block-instance manifest, materials and analytic protected volumes. Also accepts planar_plate_prism with explicit outer and inner rings, optional cardinal axis (Z default), and straight wall_opening_families with true ground notches and window inner rings. Separate native execution admits nominal integer-mm simple and multi-ring profiles; other analytic carriers retain their certified 125 mm grid; no rounding; never mesh or STEP fallback. No host writes.","inputSchema":crate::component_layout_analytic::analytic_layout_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":PARAM_BUILD_TOOL,"description":"Prepare an explicit assumption-only orthogonal building recipe: portal frames, deck, repeated unit prototypes, door/window voids, floor groups and roof, with a partial editable wall Blueprint. No survey, structural or actual geometry claim; no execution authority.","inputSchema":crate::parametric_building::schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}},{"name":FAMILY_LAYOUT_TOOL,"description":"Family-only placement: fixed_rectangular_window/1 (wall, frame, glass). Read-only isolated concept plan; no live resize, exact raw contact or Boolean host cut claim.","inputSchema":crate::window_family::family_layout_schema(),"annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}}]}),
                    )
                } else {
                    error(id, -32602, "Invalid tool list params")
                }
            }
            "tools/call" => {
                if let Some(v) = p.filter(|v| {
                    allowed(v, &["name", "arguments"], &["_meta"])
                        && (v["name"] == TOOL
                            || v["name"] == GOAL_TOOL
                            || v["name"] == MOVE_TOOL
                            || v["name"] == OPENING_TOOL
                            || v["name"] == WORKFLOW_TOOL
                            || v["name"] == DELIVERY_TOOL
                            || v["name"] == ASK_TOOL
                            || v["name"] == OPTIMIZE_TOOL
                            || v["name"] == REVIEW_TOOL
                            || v["name"] == OSM_SITE_TOOL
                            || v["name"] == NATIVE_REVIEW_TOOL
                            || v["name"] == ISOLATED_PREPARE_TOOL
                            || v["name"] == ASSEMBLY_TOOL
                            || v["name"] == ROOF_GRID_TOOL
                            || v["name"] == FACADE_TOOL
                            || v["name"] == REFERENCE_SESSION_TOOL
                            || (v["name"] == crate::local_pdf_drawing::TOOL && self.pdf.is_some())
                            || (v["name"]
                                == crate::reference_runner::component_split::scoped_box::TOOL
                                && self.scoped_box.is_some())
                            || (v["name"] == crate::local_cad_region::TOOL
                                && self.cad_region.is_some())
                            || (v["name"] == crate::public_research_mcp::TOOL
                                && self.research.is_some())
                            || self.dxf_case_tool_enabled(&v["name"])
                            || self.source_family_tool_enabled(&v["name"])
                            || self.source_replacement_tool_enabled(&v["name"])
                            || v["name"] == FAMILY_LAYOUT_TOOL
                            || v["name"] == COMPONENT_LAYOUT_TOOL
                            || v["name"] == ANALYTIC_LAYOUT_TOOL
                            || v["name"] == SKILL_TOOL
                            || v["name"] == PARAM_BUILD_TOOL
                            || v["name"] == PARAM_WALL_TOOL
                            || v["name"] == USAGE_TOOL
                            || v["name"] == DESKTOP_PLAN_TOOL)
                        && v["arguments"].is_object()
                }) {
                    #[cfg(not(target_arch = "wasm32"))]
                    if v["name"] == crate::dxf_case_mcp::TOOL {
                        let body = match self
                            .dxf_case
                            .as_mut()
                            .expect("host-bound case")
                            .query(&v["arguments"])
                        {
                            Ok(r) => {
                                json!({"content":[{"type":"text","text":"Actual isolated local deterministic source-case status; no project edit or measured claim."}],"structuredContent":r,"isError":false})
                            }
                            Err(e) => {
                                json!({"content":[{"type":"text","text":e.message}],"isError":true})
                            }
                        };
                        return Some(response(id, body));
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if v["name"] == crate::dxf_source_family_register::TOOL {
                        let body = match self
                            .source_families
                            .as_mut()
                            .expect("host-bound source family")
                            .query(&v["arguments"])
                        {
                            Ok(r) => {
                                json!({"content":[{"type":"text","text":"Actual local source-family evidence and adjustable recipe only; no native CAD write or verified engineering claim."}],"structuredContent":r,"isError":false})
                            }
                            Err(e) => {
                                json!({"content":[{"type":"text","text":e.message}],"isError":true})
                            }
                        };
                        return Some(response(id, body));
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if v["name"] == crate::dxf_progressive_append::SOURCE_REPLACEMENT_TOOL {
                        let body = match self
                            .source_replacements
                            .as_mut()
                            .expect("host source review")
                            .query(&v["arguments"])
                        {
                            Ok(r) => {
                                json!({"content":[{"type":"text","text":"Actual source review; current owner confirmation required before any native edit."}],"structuredContent":r,"isError":false})
                            }
                            Err(e) => {
                                json!({"content":[{"type":"text","text":e.message}],"isError":true})
                            }
                        };
                        return Some(response(id, body));
                    }
                    if v["name"] == crate::reference_runner::component_split::scoped_box::TOOL {
                        let body = match crate::reference_runner::component_split::scoped_box::prepare_choice(self.scoped_box.as_ref().expect("host-selected scope"), &v["arguments"]) {
                            Ok(r)=>json!({"content":[{"type":"text","text":"Selected same-topology box reduction proposal; host retains isolated write authority."}],"structuredContent":r,"isError":false}),
                            Err(e)=>json!({"content":[{"type":"text","text":e.message}],"isError":true}),
                        };
                        return Some(response(id, body));
                    }
                    if v["name"] == crate::local_cad_region::TOOL {
                        let body = match self
                            .cad_region
                            .as_mut()
                            .expect("host-bound CAD region")
                            .query_for_receipt(id.as_u64(), &v["arguments"])
                        {
                            Ok(r) => {
                                json!({"content":[{"type":"text","text":"Actual local native CAD region evidence; source units, not verified building scale."}],"structuredContent":r,"isError":false})
                            }
                            Err(e) => {
                                json!({"content":[{"type":"text","text":e.message}],"isError":true})
                            }
                        };
                        return Some(response(id, body));
                    }
                    if v["name"] == crate::local_pdf_drawing::TOOL {
                        let body = match crate::local_pdf_drawing::call(
                            self.pdf.as_ref().expect("host-selected PDF"),
                            &v["arguments"],
                        ) {
                            Ok(r) => {
                                json!({"content":[{"type":"text","text":"Local PDF drawing evidence; paper space, not verified model scale."}],"structuredContent":r,"isError":false})
                            }
                            Err(e) => {
                                json!({"content":[{"type":"text","text":e.message}],"isError":true})
                            }
                        };
                        return Some(response(id, body));
                    }
                    if v["name"] == crate::public_research_mcp::TOOL {
                        let receipt = self
                            .research
                            .as_mut()
                            .expect("offered host scope")
                            .call(v["arguments"].to_string().as_bytes(), deadline);
                        let body = match receipt {
                            Ok(r) => {
                                json!({"content":[{"type":"text","text":"Scoped public research tool returned data; check receipt."}],"structuredContent":r,"isError":false})
                            }
                            Err(e) => {
                                json!({"content":[{"type":"text","text":"Scoped public research tool refused."}],"structuredContent":{"schema":"tomoai.public-research-error/1","code":e.code,"message":e.message},"isError":true})
                            }
                        };
                        return Some(response(id, body));
                    }
                    if v["name"] == FAMILY_LAYOUT_TOOL
                        || v["name"] == COMPONENT_LAYOUT_TOOL
                        || v["name"] == ANALYTIC_LAYOUT_TOOL
                        || v["name"] == PARAM_BUILD_TOOL
                    {
                        let input = v["arguments"].to_string();
                        let compiled = if v["name"] == PARAM_BUILD_TOOL {
                            crate::parametric_building::prepare_connected(input.as_bytes())
                        } else if v["name"] == FAMILY_LAYOUT_TOOL {
                            crate::window_family::prepare_family_layout(input.as_bytes())
                        } else if v["name"] == ANALYTIC_LAYOUT_TOOL {
                            crate::component_layout_analytic::prepare_analytic_component_layout(
                                input.as_bytes(),
                            )
                        } else {
                            crate::component_layout::prepare_component_layout(input.as_bytes())
                        };
                        let result = match compiled {
                            Ok(plan)
                                if plan.to_string().len() <= MAX_COMPILED_LAYOUT_REPLY_BYTES =>
                            {
                                json!({"content":[{"type":"text","text":"Component layout planned; geometry not executed."}],"structuredContent":plan,"isError":false})
                            }
                            Ok(_) => {
                                json!({"content":[{"type":"text","text":"Component layout result limit exceeded; reduce scope."}],"structuredContent":{"schema":"tomoai.component-layout-error/1","message":"result limit exceeded"},"isError":true})
                            }
                            Err(fault) => {
                                json!({"content":[{"type":"text","text":"Component layout refused."}],"structuredContent":{"schema":"tomoai.component-layout-error/1","code":fault.code,"message":fault.message},"isError":true})
                            }
                        };
                        return Some(response(id, result));
                    }
                    let (encoded, code) = if v["name"] == GOAL_TOOL {
                        let (out, code) = run_goal_request(v["arguments"].clone());
                        (serde_json::to_string(&out), code)
                    } else if v["name"] == MOVE_TOOL {
                        let (out, code) = run_move_request(v["arguments"].clone());
                        (serde_json::to_string(&out), code)
                    } else if v["name"] == OPENING_TOOL {
                        let (out, code) = run_opening_request(v["arguments"].clone());
                        (serde_json::to_string(&out), code)
                    } else if v["name"] == WORKFLOW_TOOL {
                        let (out, code) = run_workflow_request(v["arguments"].clone());
                        (serde_json::to_string(&out), code)
                    } else if v["name"] == DELIVERY_TOOL {
                        let (out, code) = run_delivery_request(v["arguments"].clone());
                        (serde_json::to_string(&out), code)
                    } else if v["name"] == ASK_TOOL {
                        if !allowed(&v["arguments"], &["input"], &[])
                            || !v["arguments"]["input"].is_string()
                        {
                            (Ok(String::new()), 2)
                        } else {
                            if let Some(session) = self.research.as_mut() {
                                if session
                                    .arm(v["arguments"]["input"].as_str().unwrap())
                                    .is_err()
                                {
                                    return Some(error(
                                        id,
                                        -32602,
                                        "Public research scope needs the exact original prompt",
                                    ));
                                }
                            }
                            (
                                serde_json::to_string(&crate::ask::ask(
                                    v["arguments"]["input"].as_str().unwrap(),
                                )),
                                0,
                            )
                        }
                    } else if v["name"] == DESKTOP_PLAN_TOOL {
                        match crate::desktop_plan::review(v["arguments"].to_string().as_bytes()) {
                            Ok(out) => (serde_json::to_string(&out), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == USAGE_TOOL {
                        match crate::provider_usage::review(v["arguments"].to_string().as_bytes()) {
                            Ok(out) => (serde_json::to_string(&out), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == PARAM_WALL_TOOL {
                        match crate::parametric_wall_blueprint::prepare(
                            v["arguments"].to_string().as_bytes(),
                        ) {
                            Ok(out) => (serde_json::to_string(&out), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == SKILL_TOOL {
                        if !allowed(&v["arguments"], &["id"], &[])
                            || !v["arguments"]["id"].is_string()
                        {
                            (Ok(String::new()), 2)
                        } else {
                            match crate::reference_skill::load_skill(
                                v["arguments"]["id"].as_str().unwrap(),
                            ) {
                                Ok(out) => (serde_json::to_string(&out), 0),
                                Err(_) => (Ok(String::new()), 2),
                            }
                        }
                    } else if v["name"] == REFERENCE_SESSION_TOOL {
                        match crate::reference_session::plan_reference_session(
                            v["arguments"].to_string().as_bytes(),
                        ) {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == FACADE_TOOL {
                        match crate::facade_observation::review_facade(
                            v["arguments"].to_string().as_bytes(),
                        ) {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == ROOF_GRID_TOOL {
                        match crate::roof_evidence::review_roof_grid(
                            v["arguments"].to_string().as_bytes(),
                        ) {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == ASSEMBLY_TOOL {
                        match crate::architectural_assembly::prepare_assembly(
                            v["arguments"].to_string().as_bytes(),
                        ) {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == ISOLATED_PREPARE_TOOL {
                        match crate::isolated_draft_request::run_isolated_draft_prepare(
                            v["arguments"].to_string().as_bytes(),
                        ) {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == NATIVE_REVIEW_TOOL {
                        match crate::native_review_view::run_native_review(
                            v["arguments"].to_string().as_bytes(),
                        ) {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == OSM_SITE_TOOL {
                        match crate::osm_site_request::run_osm_site_request(&v["arguments"]) {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else if v["name"] == REVIEW_TOOL {
                        let (out, code) = run_model_review_request(v["arguments"].clone());
                        (serde_json::to_string(&out), code)
                    } else if v["name"] == OPTIMIZE_TOOL {
                        match crate::optimization_evidence::parse_optimization(
                            &v["arguments"].to_string(),
                        )
                        .and_then(|r| crate::optimization::optimize_column_grid(&r))
                        {
                            Ok(o) => (serde_json::to_string(&o), 0),
                            Err(_) => (Ok(String::new()), 2),
                        }
                    } else {
                        let (out, code) = run_request(v["arguments"].clone());
                        (serde_json::to_string(&out), code)
                    };
                    match code {
                        0 => match encoded {
                            Ok(text) => response(
                                id,
                                json!({"content":[{"type":"text","text":text}],"isError":false}),
                            ),
                            Err(_) => error(id, -32603, "Serialization failed"),
                        },
                        2 => error(id, -32602, "Invalid strict planning request"),
                        _ => error(id, -32603, "Local planner failed"),
                    }
                } else {
                    error(id, -32602, "Unknown tool or invalid arguments")
                }
            }
            _ => error(id, -32601, "Method not found"),
        };
        if method == "tools/list" && self.research.is_some() {
            if let Some(tools) = result["result"]["tools"].as_array_mut() {
                tools.push(json!({"name":crate::public_research_mcp::TOOL,"description":"Host-authorized public research for original named building. Search, select returned page ID and acquire one host-catalog lead; no arbitrary URL or source claims.","inputSchema":crate::public_research_mcp::schema_for_browser(self.research.as_ref().is_some_and(|s|s.browser_research_enabled())),"annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":true}}));
            }
        }
        if method == "tools/list" {
            if let (Some(controls), Some(tools)) = (
                self.scoped_box.as_ref(),
                result["result"]["tools"].as_array_mut(),
            ) {
                tools.push(crate::reference_runner::component_split::scoped_box::tool(
                    controls,
                ));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if method == "tools/list" && self.dxf_case.is_some() {
            if let Some(tools) = result["result"]["tools"].as_array_mut() {
                tools.push(json!({"name":crate::dxf_case_mcp::TOOL,
                    "description":"Start or continue the host-selected architectural and structural DXF reconstruction in an isolated native draft, or read actual stage status. Local deterministic engineering, no provider call, project write, source measurement or automatic approval. Start/continue returns while the local worker runs; read for results. Unknown source remains unknown.",
                    "inputSchema":crate::dxf_case_mcp::tool_schema(),"annotations":{"readOnlyHint":false,"destructiveHint":false,"openWorldHint":false}}));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if method == "tools/list" && self.source_families.is_some() {
            if let Some(tools) = result["result"]["tools"].as_array_mut() {
                tools.push(json!({"name":crate::dxf_source_family_register::TOOL,"description":"Read host-bound actual DXF stair/railing catalog, inspect a source scope by ID, or prepare an explicit adjustable native family recipe and retain exact source binding. No source paths, CAD write, measured level or implicit guard/stair selection.","inputSchema":crate::dxf_source_family_register::tool_schema(),"annotations":{"readOnlyHint":true,"openWorldHint":false}}));
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if method == "tools/list" && self.source_replacements.is_some() {
            if let Some(tools) = result["result"]["tools"].as_array_mut() {
                tools.push(json!({"name":crate::dxf_progressive_append::SOURCE_REPLACEMENT_TOOL,
                    "description":"Review actual host-bound source conflict candidates, inspect old/new source/native evidence, or prepare one explicit pending owner approval. Never applies geometry or accepts actor approval.",
                    "inputSchema":crate::dxf_progressive_append::source_replacement_tool_schema(),"annotations":{"readOnlyHint":true,"openWorldHint":false}}));
            }
        }
        if method == "tools/list" && self.cad_region.is_some() {
            if let Some(tools) = result["result"]["tools"].as_array_mut() {
                tools.push(json!({"name":crate::local_cad_region::TOOL,"description":"Read an actual host-selected DWG region in raw source XY, exact supported curve rows, decoded annotation text, or a genuine native regional visual zoom appended to the next request. Page numeric/text rows with next_offset; optionally compare_axis_candidates between two actual source_curves receipt IDs from distinct regions; recall_observation returns an earlier same-run page or its original indexed rows without another native query. With a host-bound reference set, reference_set_catalog pages actual sheet/level candidates and reference_set_sheet attaches the exact retained native crop by stable sheet ID without a native query. Optional elevation_candidates groups identical decoded raw labels/suffixes from already observed source_elevations pages, retaining original receipt/index and unique anchored occurrence counts; not floor decisions. Optional find_sheet_candidates searches actual decoded annotation title substring (text_contains), ranks nearby actual navigation regions with optional rank_keywords; use a subsequent visual crop, no semantic certainty. No writes, paths, measured scale or claim of full coverage.","inputSchema":crate::local_cad_region::schema(),"annotations":{"readOnlyHint":true,"openWorldHint":false}}));
            }
        }
        if method == "tools/list" && self.pdf.is_some() {
            if let Some(tools) = result["result"]["tools"].as_array_mut() {
                tools.push(json!({"name":crate::local_pdf_drawing::TOOL,"description":"Inspect host-selected PDF page paper-space line evidence and text; prepare selected native reference lines with explicit scale assumption. No execution, measured scale or external disclosure.","inputSchema":crate::local_pdf_drawing::schema(),"annotations":{"readOnlyHint":true,"openWorldHint":false}}));
            }
        }
        Some(result)
    }
}
fn write_frame(out: &mut impl Write, value: &Value) -> std::io::Result<()> {
    serde_json::to_writer(&mut *out, value)?;
    out.write_all(b"\n")?;
    out.flush()
}
/// Run on the caller's stdio only; bound frame length before accumulation.
pub fn serve(input: impl BufRead, out: impl Write) -> std::io::Result<i32> {
    let mut server = Server::default();
    serve_frames(input, out, |v| server.dispatch(v))
}
pub fn serve_local_pdf(
    review: crate::local_pdf_drawing::PdfPageReview,
    input: impl BufRead,
    out: impl Write,
) -> std::io::Result<i32> {
    let mut server = Server {
        pdf: Some(review),
        ..Default::default()
    };
    serve_frames(input, out, |v| server.dispatch(v))
}
fn large_layout_frame(value: &Value) -> bool {
    value["method"] == "tools/call"
        && matches!(
            value["params"]["name"].as_str(),
            Some(COMPONENT_LAYOUT_TOOL | ANALYTIC_LAYOUT_TOOL)
        )
}
fn serve_frames(
    mut input: impl BufRead,
    mut out: impl Write,
    mut dispatch: impl FnMut(Value) -> Option<Value>,
) -> std::io::Result<i32> {
    let mut frame = Vec::new();
    let mut seen = 0;
    loop {
        let buf = input.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        let consumed = if let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            pos + 1
        } else {
            buf.len()
        };
        let ended = buf[consumed - 1] == b'\n';
        let data = &buf[..consumed - usize::from(ended)];
        if frame.len() + data.len() > MAX_AGENT_MCP_FRAME_BYTES {
            write_frame(&mut out, &error(Value::Null, -32600, "Frame too large"))?;
            return Ok(2);
        }
        frame.extend_from_slice(data);
        input.consume(consumed);
        if ended {
            seen += 1;
            if seen > MAX_FRAMES {
                write_frame(
                    &mut out,
                    &error(Value::Null, -32600, "Frame budget exceeded"),
                )?;
                return Ok(2);
            }
            let parsed = if frame.len() <= MAX_INPUT_BYTES {
                strict_json(&frame)
            } else {
                let parsed = strict_json_bounded(&frame, MAX_AGENT_MCP_FRAME_BYTES);
                if !parsed.as_ref().is_ok_and(large_layout_frame) {
                    write_frame(&mut out, &error(Value::Null, -32600, "Frame too large"))?;
                    return Ok(2);
                }
                parsed
            };
            let response = match parsed {
                Ok(v) => dispatch(v),
                Err(_) => Some(error(Value::Null, -32700, "Parse error")),
            };
            if let Some(v) = response {
                write_frame(&mut out, &v)?;
            }
            frame.clear();
        }
    }
    if !frame.is_empty() {
        if frame.len() > MAX_INPUT_BYTES {
            // Only a complete, typed layout frame can use the larger carrier.
            write_frame(&mut out, &error(Value::Null, -32600, "Frame too large"))?;
            return Ok(2);
        }
        write_frame(&mut out, &error(Value::Null, -32700, "Unterminated frame"))?;
        return Ok(2);
    }
    Ok(0)
}

/// In-process instance of the same protocol server, for the application agent.
/// It uses strict JSON framing and dispatch; not a separate tool resolver.
#[derive(Default)]
pub struct LocalAgentMcp(Server);
impl LocalAgentMcp {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_dxf_case(session: crate::dxf_case_mcp::DxfCaseSession) -> Self {
        Self(Server {
            dxf_case: Some(session),
            ..Default::default()
        })
    }
    /// The actual local host consumes the full source-case status and notices;
    /// the protocol tool returns only the compact path-free model view.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn dxf_case_host_status(&mut self) -> Option<Value> {
        self.0
            .dxf_case
            .as_mut()
            .map(|session| session.host_status())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_source_replacements(
        session: crate::dxf_progressive_append::SourceReplacementSession,
    ) -> Self {
        Self(Server {
            source_replacements: Some(session),
            ..Default::default()
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn has_pending_source_replacement(&self) -> bool {
        self.0
            .source_replacements
            .as_ref()
            .is_some_and(|s| s.has_pending())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_pending_source_replacement(
        &mut self,
    ) -> Option<crate::dxf_progressive_append::PendingSourceReplacement> {
        self.0.source_replacements.as_mut()?.take_pending()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_registered_source_families(
        session: crate::dxf_source_family_register::RegisteredSourceFamilySession,
    ) -> Self {
        Self(Server {
            source_families: Some(session),
            ..Default::default()
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_registered_source_family_artifacts(&mut self) -> Option<std::path::PathBuf> {
        self.0.source_families.as_mut()?.take_prepared()
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn has_registered_source_family_artifacts(&self) -> bool {
        self.0
            .source_families
            .as_ref()
            .is_some_and(|s| s.has_prepared())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn take_registered_source_family_artifacts_pinned(
        &mut self,
    ) -> Option<crate::dxf_source_family_register::PreparedSourceFamilyArtifacts> {
        self.0.source_families.as_mut()?.take_prepared_pinned()
    }
    pub(crate) fn with_scoped_box(controls: Value) -> Self {
        Self(Server {
            scoped_box: Some(controls),
            ..Default::default()
        })
    }
    pub(crate) fn with_local_cad_region(
        session: crate::local_cad_region::CadRegionSession,
    ) -> Self {
        Self(Server {
            cad_region: Some(session),
            ..Default::default()
        })
    }
    pub(crate) fn restore_cad_source_curve_receipts(
        &mut self,
        rows: &[(u32, Value)],
    ) -> crate::types::Result<()> {
        self.0
            .cad_region
            .as_mut()
            .ok_or_else(|| {
                crate::types::Fault::new(
                    crate::types::ErrorCode::InvalidIntent,
                    "continued CAD session absent",
                )
            })?
            .restore_source_curve_receipts(rows)
    }
    pub(crate) fn take_cad_region_image(&mut self) -> Option<(std::path::PathBuf, String, Value)> {
        self.0.cad_region.as_mut()?.take_query_image()
    }
    pub(crate) fn recheck_local_cad_region(&self) -> crate::types::Result<()> {
        self.0
            .cad_region
            .as_ref()
            .ok_or_else(|| {
                crate::types::Fault::new(
                    crate::types::ErrorCode::Stale,
                    "CAD source context absent",
                )
            })?
            .recheck()
    }
    /// Host-selected, locally reviewed document. No remote disclosure is implied.
    pub fn with_local_pdf(review: crate::local_pdf_drawing::PdfPageReview) -> Self {
        Self(Server {
            pdf: Some(review),
            ..Default::default()
        })
    }
    pub fn with_public_research(session: crate::public_research_mcp::Session) -> Self {
        Self(Server {
            state: State::New,
            research: Some(session),
            pdf: None,
            cad_region: None,
            scoped_box: None,
            #[cfg(not(target_arch = "wasm32"))]
            source_families: None,
            #[cfg(not(target_arch = "wasm32"))]
            source_replacements: None,
            #[cfg(not(target_arch = "wasm32"))]
            dxf_case: None,
        })
    }
    pub(crate) fn recheck_researched_assumption_sources(
        &self,
        pins: &[Value],
    ) -> crate::types::Result<()> {
        self.0
            .research
            .as_ref()
            .ok_or_else(|| {
                crate::types::Fault::new(
                    crate::types::ErrorCode::WriteNotAuthorized,
                    "no research session",
                )
            })?
            .recheck_researched_assumption_sources(pins)
    }
    pub(crate) fn has_numeric_envelope(&self) -> bool {
        self.0
            .research
            .as_ref()
            .is_some_and(|s| s.has_numeric_envelope())
    }
    pub(crate) fn bind_numeric(
        &self,
        b: Option<&crate::agent_numeric_binding::EnvelopeBinding>,
        args: &Value,
    ) -> crate::types::Result<Option<Value>> {
        if let Some(s) = &self.0.research {
            s.bind_numeric(b, args)
        } else if b.is_some() {
            Err(crate::types::Fault::new(
                crate::types::ErrorCode::InvalidIntent,
                "no active public research scope",
            ))
        } else {
            Ok(None)
        }
    }
    pub(crate) fn admitted_public_image(&self) -> crate::types::Result<Option<(Vec<u8>, Value)>> {
        if let Some(s) = &self.0.research {
            s.admitted_image()
        } else {
            Ok(None)
        }
    }
    pub(crate) fn take_local_candidate_image(
        &mut self,
    ) -> Option<crate::public_research_mcp::AcquiredReferenceAsset> {
        self.0
            .research
            .as_mut()
            .and_then(|s| s.take_local_candidate_image())
    }
    pub(crate) fn local_secondary_page_receipt(
        &self,
        lead_id: u16,
    ) -> crate::types::Result<crate::source_receipt::SourceReceipt> {
        self.0
            .research
            .as_ref()
            .ok_or_else(|| {
                crate::types::Fault::new(
                    crate::types::ErrorCode::InvalidIntent,
                    "no active public research scope",
                )
            })?
            .local_secondary_page_receipt(lead_id)
    }
    pub(crate) fn bind_browser_research(
        &mut self,
        carrier: Box<dyn crate::public_research_mcp::BrowserResearchCarrier>,
    ) -> crate::types::Result<()> {
        self.0
            .research
            .as_mut()
            .ok_or_else(|| {
                crate::types::Fault::new(
                    crate::types::ErrorCode::InvalidIntent,
                    "no active public research scope",
                )
            })?
            .bind_browser_research(carrier)
    }
    pub(crate) fn take_browser_candidate_image(
        &mut self,
    ) -> Option<crate::public_research_mcp::AcquiredBrowserReferenceAsset> {
        self.0
            .research
            .as_mut()
            .and_then(|s| s.take_browser_candidate_image())
    }
    pub fn exchange(
        &mut self,
        frame: &[u8],
        deadline: std::time::Instant,
    ) -> crate::types::Result<Option<Vec<u8>>> {
        use crate::types::{ErrorCode, Fault};
        if std::time::Instant::now() >= deadline {
            return Err(Fault::new(ErrorCode::LimitExceeded, "MCP deadline"));
        }
        let value = crate::request::strict_json_bounded(frame, MAX_AGENT_MCP_FRAME_BYTES)
            .map_err(|_| Fault::new(ErrorCode::InvalidIntent, "invalid bounded MCP frame"))?;
        if frame.len() > MAX_INPUT_BYTES && !large_layout_frame(&value) {
            return Err(Fault::new(
                ErrorCode::InvalidIntent,
                "invalid bounded MCP frame",
            ));
        }
        self.0
            .dispatch_at(value, deadline)
            .map(|r| {
                serde_json::to_vec(&r)
                    .map_err(|_| Fault::new(ErrorCode::Unknown, "MCP response encoding"))
            })
            .transpose()
    }
}
pub(crate) mod dwg_reference;
