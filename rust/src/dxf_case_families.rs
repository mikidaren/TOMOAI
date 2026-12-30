//! Optional registered source family choices in the isolated DXF case host.
//! Model-facing MCP arguments contain only typed choices, never local paths.
use crate::{
    dxf_source_family_register::{RegisteredSourceFamilySession, TOOL},
    mcp::LocalAgentMcp,
    reference_runner::digest_file,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn raw(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| bad("family stage JSON"))
}
fn save(p: &Path, v: &Value) -> Result<()> {
    fs::write(p, raw(v)?).map_err(|_| bad("source family receipt publication"))
}
fn pin(p: &Path) -> Result<String> {
    digest_file(p, u64::MAX)
}
fn rpc(host: &mut LocalAgentMcp, id: u64, method: &str, params: Value) -> Result<Value> {
    let q = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    let r = host
        .exchange(&raw(&q)?, Instant::now() + Duration::from_secs(60))?
        .ok_or_else(|| bad("MCP source family response missing"))?;
    serde_json::from_slice(&r).map_err(|_| bad("source family RPC result"))
}
fn bind(req: &Value) -> Result<LocalAgentMcp> {
    let session = RegisteredSourceFamilySession::open(&raw(req)?)?;
    let mut host = LocalAgentMcp::with_registered_source_families(session);
    let init = rpc(
        &mut host,
        1,
        "initialize",
        json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"tomoai-local-dxf-case-host","version":"1"}}),
    )?;
    if !init["result"].is_object() {
        return Err(bad("family MCP initialization"));
    }
    host.exchange(
        br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        Instant::now() + Duration::from_secs(60),
    )?;
    let list = rpc(&mut host, 2, "tools/list", json!({}))?;
    if !list["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|x| x["name"] == TOOL)
    {
        return Err(bad("bound family MCP unavailable"));
    }
    Ok(host)
}
fn call(host: &mut LocalAgentMcp, id: u64, args: Value) -> Result<Value> {
    let r = rpc(
        host,
        id,
        "tools/call",
        json!({"name":TOOL,"arguments":args}),
    )?;
    if r["result"]["isError"] != false {
        return Err(bad("registered source family MCP call refused"));
    }
    Ok(r)
}
/// Host-only source root and exact inventory/registration/table pins; the
/// following compact catalog is built by the ordinary registered-family MCP.
pub(crate) fn review(
    out: &Path,
    native: &Path,
    native_sha: &str,
    inventories: &Value,
    registration: &Path,
    registration_sha: &str,
    level_table: &Path,
    level_table_sha: &str,
) -> Result<Value> {
    review_with_datum_mode(
        out,
        native,
        native_sha,
        inventories,
        registration,
        registration_sha,
        level_table,
        level_table_sha,
        None,
        crate::source_resolution_policy::SourceResolutionMode::StrictReview,
    )
}
pub(crate) fn review_with_datum_mode(
    out: &Path,
    native: &Path,
    native_sha: &str,
    inventories: &Value,
    registration: &Path,
    registration_sha: &str,
    level_table: &Path,
    level_table_sha: &str,
    datum: Option<&Path>,
    mode: crate::source_resolution_policy::SourceResolutionMode,
) -> Result<Value> {
    fs::create_dir(out).map_err(|_| bad("fresh family review directory"))?;
    let mut reviews = vec![];
    for (index, source) in inventories
        .as_array()
        .ok_or_else(|| bad("family inventory pins"))?
        .iter()
        .enumerate()
    {
        let evidence = crate::dxf_stair_railing_source::run_source_request(&raw(
            &json!({"schema":"tomoai.dxf-stair-railing-request/1","source":source,"native":native,"native_sha256":native_sha,"nominal_rounding_tolerance_mm":0.5}),
        )?)?;
        let p = out.join(format!("source-{index:03}-review.json"));
        save(&p, &evidence)?;
        reviews.push(json!({"path":p,"sha256":pin(&p)?}));
    }
    let mut req = json!({"schema":"tomoai.dxf-source-family-registration-request/1","source_reviews":reviews,"registration":{"path":registration,"sha256":registration_sha},"level_table":{"path":level_table,"sha256":level_table_sha},"out":out.join("catalog-host")});
    if mode.permits_autonomous_draft() {
        if let Some(datum) = datum.filter(|p| p.is_file()) {
            req["source_resolution_mode"] = json!(mode);
            req["source_datums"] = json!({"path":datum,"sha256":pin(datum)?});
        }
    }
    let mut host = bind(&req)?;
    let mut pages = vec![];
    let mut scopes = vec![];
    let mut offset = 0;
    let mut id = 3;
    let mut source_audit = Value::Null;
    let mut intervals = Value::Null;
    loop {
        let result = call(
            &mut host,
            id,
            json!({"operation":"catalog","offset":offset,"limit":64}),
        )?;
        let p = &result["result"]["structuredContent"];
        if source_audit.is_null() {
            source_audit = p["source_evidence_sha256"].clone();
            intervals = p["actual_structural_interval_candidates"].clone();
        }
        if source_audit != p["source_evidence_sha256"] {
            return Err(bad("family catalog pin changed"));
        }
        scopes.extend(
            p["scopes"]
                .as_array()
                .ok_or_else(|| bad("family catalog scopes"))?
                .clone(),
        );
        pages.push(result);
        let next = pages
            .last()
            .and_then(|v| v["result"]["structuredContent"]["next_offset"].as_u64());
        let Some(next) = next else { break };
        if next <= offset {
            return Err(bad("family catalog next offset"));
        }
        offset = next;
        id += 1;
    }
    let actual_mapped_candidate_count = scopes
        .iter()
        .filter(|s| s["nominal_registration_state"] == "actual_nominal_mapping")
        .map(|s| {
            s["railing_candidates"].as_array().map_or(0, Vec::len)
                + s["stair_return_candidates"].as_array().map_or(0, Vec::len)
        })
        .sum::<usize>();
    let v = json!({"schema":"tomoai.dxf-case-family-catalog/1","state":"source_family_catalog_ready","host_request":req,"source_evidence_sha256":source_audit,"actual_mapped_candidate_count":actual_mapped_candidate_count,"scopes":scopes,"actual_structural_interval_candidates":intervals,"actual_catalog_mcp_responses":pages,"native_geometry_written":false,"provider_calls":0,"project_write_authorized":false});
    save(&out.join("catalog.json"), &v)?;
    Ok(v)
}
/// Derived only from the actual registered source-family catalog; no model
/// supplies source coordinates. The caller's isolated case grant permits a
/// proposal, not automatic append before cross-material/opening proof.
pub(crate) fn observed_isolated_decision(catalog: &Value, catalog_sha256: &str) -> Option<Value> {
    let selections = catalog["scopes"]
        .as_array()?
        .iter()
        .flat_map(|s| {
            s["observed_source_family_selections"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
        })
        .collect::<Vec<_>>();
    if selections.is_empty() {
        return None;
    }
    Some(
        json!({"catalog_sha256":catalog_sha256,"isolated_draft_approved":true,"source_bound_isolated_proposal":true,"tool_arguments":{"operation":"prepare","recipe_base":{"schema":"tomoai.component-layout/2","destination":"new_isolated_checkpoint","units":"mm","building_key":"source-observed-stair-guard","evidence":{"kind":"explicit_concept"},"materials":[{"key":"nominal-stair-structure","rgb":[190,190,190]},{"key":"nominal-stair-finish","rgb":[214,210,204]},{"key":"nominal-guard-metal","rgb":[112,118,124]}],"prototypes":[],"instances":[]},"selections":selections},"append_eligible":false,"append_pending_reason":"actual upper floor opening, adjacent wall/plate material and terminal support contact require assembled native proof; no automatic project write"}),
    )
}
pub(crate) fn execute(
    out: &Path,
    catalog: &Value,
    decision: &Value,
    native: &Path,
    native_sha: &str,
) -> Result<Value> {
    execute_with_prior(out, catalog, decision, native, native_sha, None)
}

pub(crate) fn execute_with_prior(
    out: &Path,
    catalog: &Value,
    decision: &Value,
    native: &Path,
    native_sha: &str,
    prior: Option<(&Path, &str)>,
) -> Result<Value> {
    if decision["isolated_draft_approved"] != true
        || decision["tool_arguments"]["operation"] != "prepare"
    {
        return Err(bad("explicit isolated family choice approval required"));
    }
    fs::create_dir(out).map_err(|_| bad("fresh family execution directory"))?;
    let mut host_req = catalog["host_request"].clone();
    host_req["out"] = json!(out.join("execute-host"));
    let mut host = bind(&host_req)?;
    let cat = call(&mut host, 3, json!({"operation":"catalog","limit":1}))?;
    if cat["result"]["structuredContent"]["source_evidence_sha256"]
        != catalog["source_evidence_sha256"]
    {
        return Err(bad("selected family evidence differs"));
    }
    let prepared = call(&mut host, 4, decision["tool_arguments"].clone())?;
    save(&out.join("actual-prepare-mcp-response.json"), &prepared)?;
    let prepared_result = &prepared["result"]["structuredContent"];
    if prepared_result["receipt"]["explicit_accepted_family_count"]
        .as_u64()
        .unwrap_or(0)
        == 0
    {
        let v = json!({"state":"source_family_choices_unresolved","actual_prepare":prepared_result,"native_geometry_written":false});
        save(&out.join("result.json"), &v)?;
        return Ok(v);
    }
    // The owning host consumes the exact once-only prepared artifacts via the
    // normal bridge. It does not trust geometry supplied in the model call.
    let draft_out = out.join("draft");
    let execution = crate::dxf_source_family_execute::SourceFamilyStageHost {
        native,
        native_sha256: native_sha,
        out: &draft_out,
        isolated_draft_approved: true,
    };
    let mut result = if let Some((p, pin)) = prior {
        crate::dxf_source_family_execute::execute_registered_source_family_stage_against_prior(
            &mut host, &execution, p, pin,
        )?
    } else {
        crate::dxf_source_family_execute::execute_registered_source_family_stage(
            &mut host, &execution,
        )?
    };
    if decision["source_bound_isolated_proposal"] == true {
        result["source_bound_isolated_proposal"] = json!(true);
        result["append_eligible"] = json!(false);
        result["append_pending_reason"] = decision["append_pending_reason"].clone();
    }
    save(&out.join("result.json"), &result)?;
    Ok(result)
}

// A known receipt-admission failure is recoverable from the retained native
// checkpoint and the actual original MCP preparation, without generating
// any geometry or executing a new tool request.
pub(crate) fn recover_receipt(out: &Path, previous: &Path) -> Result<Value> {
    fs::create_dir(out).map_err(|_| bad("fresh family receipt recovery directory"))?;
    let prepare: Value = serde_json::from_slice(
        &fs::read(previous.join("actual-prepare-mcp-response.json"))
            .map_err(|_| bad("retained family prepare response"))?,
    )
    .map_err(|_| bad("retained family prepare JSON"))?;
    let receipt = &prepare["result"]["structuredContent"]["receipt"];
    if prepare["result"]["isError"] != false
        || receipt["explicit_accepted_family_count"]
            .as_u64()
            .unwrap_or(0)
            == 0
    {
        return Err(bad("retained accepted family prepare required"));
    }
    let prepared = previous.join("execute-host/prepared-000001");
    let native_result = previous.join("draft/native/agent-draft-result.json");
    let cp = previous.join("draft/native/document/master.checkpoint.json");
    let component_out = out.join("component");
    let request = json!({"schema":"tomoai.dxf-source-family-stage-receipt-request/1",
        "recipe":{"path":prepared.join("source-stage-recipe.json"),"sha256":receipt["source_recipe_sha256"]},
        "source_binding":{"path":prepared.join("source-stage-binding.json"),"sha256":receipt["source_binding_sha256"]},
        "source_audit":{"path":prepared.join("source-evidence.json"),"sha256":receipt["source_evidence_sha256"]},
        "native_result":{"path":native_result,"sha256":pin(&native_result)?},
        "native_checkpoint":{"path":cp,"sha256":pin(&cp)?},"out":component_out});
    let component =
        crate::dxf_source_family_stage::run_source_family_stage_receipt(&raw(&request)?)?;
    let draft = component_out.join("component-draft.json");
    let v = json!({"schema":"tomoai.registered-source-family-execution/1","state":"retained_native_source_family_stage_verified","component_draft_path":draft,"component_draft_sha256":pin(&draft)?,"checkpoint_path":cp,"checkpoint_sha256":pin(&cp)?,"native_geometry_written":component["native_geometry_written"],"native_geometry_regenerated":false,"source_prepare_replayed":false,"apply_performed":false});
    save(&out.join("result.json"), &v)?;
    Ok(v)
}

// Rebind only the explicit source-family exchange profile. Validate the new
// binder output against the already admitted draft, preserving native IDs,
// original graph, source evidence, append proof and all original files.
pub(crate) fn rebind_planar_exchange(out: &Path, root: &Path, prior: &Path) -> Result<Value> {
    fs::create_dir(out).map_err(|_| bad("fresh profile review directory"))?;
    let retained = recover_receipt(&out.join("family-receipt"), &root.join("family-native"))?;
    let new_path = std::path::PathBuf::from(
        retained["component_draft_path"]
            .as_str()
            .ok_or_else(|| bad("retained family receipt path"))?,
    );
    let mut new: Value =
        serde_json::from_slice(&fs::read(&new_path).map_err(|_| bad("new family receipt"))?)
            .map_err(|_| bad("new family receipt JSON"))?;
    let mut progressive: Value =
        serde_json::from_slice(&fs::read(prior).map_err(|_| bad("previous progressive receipt"))?)
            .map_err(|_| bad("previous progressive receipt JSON"))?;
    let stages = progressive["stages"]
        .as_array_mut()
        .ok_or_else(|| bad("progressive stages"))?;
    let mut changed = 0;
    for stage in stages {
        if stage["checkpoint_sha256"] != retained["checkpoint_sha256"] {
            continue;
        }
        let old_path = std::path::PathBuf::from(
            stage["component_draft_path"]
                .as_str()
                .ok_or_else(|| bad("previous family receipt path"))?,
        );
        if pin(&old_path)? != stage["component_draft_sha256"] {
            return Err(bad("previous family receipt changed"));
        }
        let old: Value = serde_json::from_slice(
            &fs::read(&old_path).map_err(|_| bad("previous family receipt"))?,
        )
        .map_err(|_| bad("previous family receipt JSON"))?;
        let previous = old["accepted_component_candidates"]
            .as_array()
            .ok_or_else(|| bad("prior accepted family"))?;
        let updated = new["accepted_component_candidates"]
            .as_array_mut()
            .ok_or_else(|| bad("new accepted family"))?;
        if previous.len() != updated.len() {
            return Err(bad("family candidate count differs"));
        }
        for (a, b) in previous.iter().zip(updated.iter_mut()) {
            if a["class"] != "railing" && a["class"] != "stair" {
                return Err(bad("not a witnessed planar family"));
            }
            if b["ifc_geometry_profile"] != "planar_facets" {
                return Err(bad("new planar profile missing"));
            }
            b["ifc_geometry_profile"] = a["ifc_geometry_profile"].clone();
        }
        if new != old {
            return Err(bad(
                "replacement family receipt differs beyond exchange profile",
            ));
        }
        if stage["source_collection_sha256"] != new["source_collection_sha256"] {
            return Err(bad("source collection changed"));
        }
        stage["component_draft_path"] = json!(new_path);
        stage["component_draft_sha256"] = json!(pin(&new_path)?);
        changed += 1;
    }
    if changed != 1 {
        return Err(bad("expected one exact retained family stage"));
    }
    let cp = std::path::PathBuf::from(
        progressive["native_checkpoint_path"]
            .as_str()
            .ok_or_else(|| bad("progressive checkpoint"))?,
    );
    if pin(&cp)? != progressive["native_checkpoint_sha256"] {
        return Err(bad("progressive checkpoint changed"));
    }
    save(&out.join("progressive-component-draft.json"), &progressive)?;
    Ok(progressive)
}

#[cfg(test)]
mod observed_family_tests {
    use super::*;
    #[test]
    #[ignore = "actual retained joint source envelope checkpoint and source-wall host correction"]
    fn actual_existing_joint_envelope_host_correction() {
        let prior =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_HOST_PRIOR_RECEIPT").unwrap());
        let prior_sha = pin(&prior).unwrap();
        assert_eq!(
            prior_sha,
            std::env::var("TOMOAI_ACTUAL_HOST_PRIOR_SHA").unwrap()
        );
        let p: Value = serde_json::from_slice(&fs::read(&prior).unwrap()).unwrap();
        let cp = std::path::PathBuf::from(p["native_checkpoint_path"].as_str().unwrap());
        let cp_sha = pin(&cp).unwrap();
        assert_eq!(cp_sha, p["native_checkpoint_sha256"]);
        let native =
            std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_HOST_NATIVE").unwrap());
        let native_sha = std::env::var("TOMOAI_ACTUAL_HOST_NATIVE_SHA").unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_HOST_OUT").unwrap());
        fs::create_dir(&out).unwrap();
        let host = out.join("hosts");
        let built=crate::dxf_source_wall_hosts::run_wall_request(&raw(&json!({"schema":"tomoai.dxf-source-wall-hosts-request/1","prior_receipt":prior,"prior_receipt_sha256":prior_sha,"native":native,"native_sha256":native_sha,"out":host})).unwrap()).unwrap();
        let links = built["accepted_opening_bindings"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        println!("actual joint-envelope host links {links}");
        assert!(links > 0);
        assert_eq!(built["native_geometry_written"], true);
        let d = host.join("component-draft.json");
        let stage_cp = host.join("native/document/master.checkpoint.json");
        let next = out.join("hosted");
        let result=crate::dxf_progressive_append::run_append_request(&raw(&json!({"schema":"tomoai.dxf-progressive-component-draft-request/1","native":native,"native_sha256":native_sha,"out":next,"prior":{"receipt_path":prior,"receipt_sha256":prior_sha},"stages":[{"component_draft_path":d,"component_draft_sha256":pin(&d).unwrap(),"checkpoint_path":stage_cp,"checkpoint_sha256":pin(&stage_cp).unwrap()}]})).unwrap()).unwrap();
        assert_eq!(result["native_graph_verified"], true);
        assert_eq!(pin(&prior).unwrap(), prior_sha);
        assert_eq!(pin(&cp).unwrap(), cp_sha);
        type Box3 = [[i64; 3]; 2];
        let retired = result["retired_components"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| r["component_id"].as_str().unwrap().to_owned())
            .collect::<std::collections::BTreeSet<_>>();
        let mut cells = Vec::<(String, Box3)>::new();
        for stage in result["stages"].as_array().unwrap() {
            let p = Path::new(stage["component_draft_path"].as_str().unwrap());
            assert_eq!(pin(p).unwrap(), stage["component_draft_sha256"]);
            let d: Value = serde_json::from_slice(&fs::read(p).unwrap()).unwrap();
            for c in d["accepted_component_candidates"].as_array().unwrap() {
                let id = c["component_id"].as_str().unwrap();
                if retired.contains(id) {
                    continue;
                }
                for b in c["actual_material_boxes_mm"]
                    .as_array()
                    .expect("actual exact material cell proof")
                {
                    cells.push((id.to_owned(), serde_json::from_value(b.clone()).unwrap()));
                }
            }
        }
        for i in 0..cells.len() {
            for j in i + 1..cells.len() {
                if cells[i].0 == cells[j].0 {
                    continue;
                }
                let a = cells[i].1;
                let b = cells[j].1;
                assert!(
                    !(0..3).all(|k| a[0][k].max(b[0][k]) < a[1][k].min(b[1][k])),
                    "actual positive material conflict {} {}",
                    cells[i].0,
                    cells[j].0
                );
            }
        }
        println!(
            "actual cross-logical material cells {} no positive intersections",
            cells.len()
        );
    }
    #[test]
    #[ignore = "actual retained registered source inventories and native carrier, no source reparse"]
    fn actual_retained_annotated_stair_and_guard_native_proposal() {
        let req_path = std::path::PathBuf::from(
            std::env::var_os("TOMOAI_ACTUAL_FAMILY_ENVELOPE_REQUEST").unwrap(),
        );
        let sha = pin(&req_path).unwrap();
        assert_eq!(
            sha,
            std::env::var("TOMOAI_ACTUAL_FAMILY_ENVELOPE_SHA").unwrap()
        );
        let req: Value = serde_json::from_slice(&fs::read(&req_path).unwrap()).unwrap();
        let scoped = &req["scoped_registration"];
        let out = std::path::PathBuf::from(std::env::var_os("TOMOAI_ACTUAL_FAMILY_OUT").unwrap());
        fs::create_dir(&out).unwrap();
        let native = Path::new(req["native"].as_str().unwrap());
        let native_sha = req["native_sha256"].as_str().unwrap();
        let catalog_dir = out.join("review");
        let catalog = review(
            &catalog_dir,
            native,
            native_sha,
            &scoped["inventories"],
            Path::new(scoped["registration"].as_str().unwrap()),
            scoped["registration_sha256"].as_str().unwrap(),
            Path::new(scoped["level_table_receipt"]["path"].as_str().unwrap()),
            scoped["level_table_receipt"]["sha256"].as_str().unwrap(),
        )
        .unwrap();
        let decision =
            observed_isolated_decision(&catalog, &pin(&catalog_dir.join("catalog.json")).unwrap())
                .expect("actual source-observed family choices");
        save(&out.join("decision.json"), &decision).unwrap();
        let expected: usize = std::env::var("TOMOAI_ACTUAL_FAMILY_EXPECT_COUNT")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            decision["tool_arguments"]["selections"]
                .as_array()
                .unwrap()
                .len(),
            expected
        );
        let result = execute(
            &out.join("native-proposal"),
            &catalog,
            &decision,
            native,
            native_sha,
        )
        .unwrap();
        assert_eq!(result["native_geometry_written"], true);
        assert_eq!(result["append_eligible"], false);
        assert_eq!(result["accepted_logical_component_count"], expected);
        assert_eq!(pin(&req_path).unwrap(), sha);
    }
}

#[cfg(test)]
mod actual_full_stair_case_tests {
    use super::*;
    #[test]
    #[ignore = "retained actual source inventories, source recipe only"]
    fn actual_retained_full_stair_finished_datum_recipe() {
        let root =
            std::path::PathBuf::from(std::env::var("TOMOAI_ACTUAL_FULL_STAIR_CASE").unwrap());
        let out =
            std::path::PathBuf::from(std::env::var("TOMOAI_ACTUAL_FULL_STAIR_RECIPE_OUT").unwrap());
        let native = std::path::PathBuf::from(std::env::var("TOMOAI_NATIVE_CLI").unwrap());
        let native_sha = std::env::var("TOMOAI_NATIVE_SHA256").unwrap();
        let source_path = root.join("sources/result.json");
        let source: Value = serde_json::from_slice(&fs::read(&source_path).unwrap()).unwrap();
        let registration = root
            .join("sources")
            .join(source["registration_leaf"].as_str().unwrap());
        let table = root.join("structural-levels/level-tables.json");
        let datum = root.join("datums/source-vertical-datums.json");
        fs::create_dir(&out).unwrap();
        let catalog = review_with_datum_mode(
            &out.join("review"),
            &native,
            &native_sha,
            &source["inventory_pins"],
            &registration,
            &pin(&registration).unwrap(),
            &table,
            &pin(&table).unwrap(),
            Some(&datum),
            crate::source_resolution_policy::SourceResolutionMode::AutonomousComplete,
        )
        .unwrap();
        let decision =
            observed_isolated_decision(&catalog, &pin(&out.join("review/catalog.json")).unwrap())
                .expect("actual full stair source selection");
        assert!(decision["tool_arguments"]["selections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["controls"]["use_full_return_source_extent"] == true));
        let mut request = catalog["host_request"].clone();
        request["out"] = json!(out.join("recipe"));
        request["recipe_base"] = decision["tool_arguments"]["recipe_base"].clone();
        request["selections"] = decision["tool_arguments"]["selections"].clone();
        let result = crate::dxf_source_family_register::run_registered_source_family_request(
            &raw(&request).unwrap(),
        )
        .unwrap();
        let recipe: Value =
            serde_json::from_slice(&fs::read(out.join("recipe/source-stage-recipe.json")).unwrap())
                .unwrap();
        assert!(recipe["switchback_stair_families"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["flights"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["terminal_riser_at_landing"] == true)));
        assert_eq!(result["geometry_written"], false);
    }
}
