//! Explicit local operator's isolated draft; never accepts native commands/plan receipts.
use crate::{
    parametric_building, reference_runner,
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn digest(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn new(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| bad("new isolated receipt required"))?;
    f.write_all(data)
        .map_err(|_| bad("isolated receipt write failed"))?;
    f.sync_all()
        .map_err(|_| bad("isolated receipt sync failed"))
}
fn bytes(v: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| bad("receipt serialization failed"))
}
fn pin_matches(path: &Path, pin: &str) -> Result<bool> {
    let mut f = File::open(path).map_err(|_| bad("native CLI unavailable"))?;
    let m = f.metadata().map_err(|_| bad("native CLI metadata"))?;
    let cap = 256 * 1024 * 1024u64;
    if !m.is_file() || m.len() == 0 || m.len() > cap {
        return Err(bad("native CLI type or byte cap"));
    }
    let mut sha = Sha256::new();
    let mut total = 0u64;
    let mut block = [0u8; 65536];
    loop {
        let n = f.read(&mut block).map_err(|_| bad("native CLI read"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > cap {
            return Err(bad("native CLI changed"));
        }
        sha.update(&block[..n]);
    }
    Ok(total == m.len()
        && sha
            .finalize()
            .iter()
            .map(|v| format!("{v:02x}"))
            .collect::<String>()
            == pin)
}
pub fn run(raw: &[u8], native: &Path, pin: &str, out: &Path) -> Result<Value> {
    let plan = parametric_building::prepare(raw)?;
    let plan_sha = digest(&bytes(&plan)?);
    let binding = json!({"origin":"local_operator_parametric_concept","recipe_sha256":digest(raw),"building_plan_sha256":plan_sha,"source_evidence":null,"model_calls":0,"live_desktop_verified":false});
    run_compiled(raw, &plan, &binding, None, native, pin, out)
}
fn sha_string(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
pub(crate) fn run_accepted(
    raw: &[u8],
    plan: &Value,
    journal_binding: &Value,
    research_checked: bool,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    let expected = parametric_building::prepare_connected(raw)?;
    let e = &journal_binding["source_evidence"];
    let scope_ok = if research_checked {
        e["state"] == "research_context_assumption_isolated"
            && e["original_prompt_sha256"] == journal_binding["original_prompt_sha256"]
            && e["source_pins"].as_array().is_some_and(|x| !x.is_empty())
            && [
                "subject_identity_verified",
                "epoch_verified",
                "measurement_verified",
                "reported_envelope_bound",
                "named_reconstruction_completed",
                "asset_egress_authorized",
                "project_write_authorized",
            ]
            .iter()
            .all(|k| e[*k] == false)
            && e["nominal_values"] == "explicit_adjustable_concept_assumptions"
    } else {
        journal_binding.get("source_evidence") == Some(&Value::Null)
    };
    let plan_sha = digest(&bytes(plan)?);
    if &expected != plan
        || plan["schema"] != "tomoai.parametric-building-plan/1"
        || plan["execution_authorized"] != false
        || journal_binding["tool"] != "parametric_building"
        || !journal_binding["receipt_id"]
            .as_u64()
            .is_some_and(|n| n > 0 && n <= u64::from(u32::MAX))
        || !scope_ok
        || journal_binding["arguments_sha256"] != digest(raw)
        || journal_binding["plan_sha256"] != plan_sha
        || !sha_string(&journal_binding["original_prompt_sha256"])
    {
        return Err(bad(
            "selected same-run assumption-only building receipt mismatch",
        ));
    }
    let binding = json!({"origin":"selected_agent_parametric_concept","recipe_sha256":digest(raw),"building_plan_sha256":plan_sha,"source_evidence":e,"journal_binding":journal_binding,"native_executor_provider_calls":0,"live_desktop_verified":false});
    run_compiled(raw, plan, &binding, Some(journal_binding), native, pin, out)
}
fn run_compiled(
    raw: &[u8],
    plan: &Value,
    binding: &Value,
    journal_binding: Option<&Value>,
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    if !native.is_absolute()
        || !out.is_absolute()
        || out.exists()
        || pin.len() != 64
        || !pin
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(bad("new absolute output and pinned native CLI required"));
    }
    let native = native
        .canonicalize()
        .map_err(|_| bad("native path unavailable"))?;
    if !pin_matches(&native, pin)? {
        return Err(bad("native pin mismatch"));
    }
    let plan_bytes = bytes(plan)?;
    let plan_sha = digest(&plan_bytes);
    fs::create_dir(out).map_err(|_| bad("new isolated output required"))?;
    let dir = out
        .canonicalize()
        .map_err(|_| bad("isolated output path"))?;
    new(&dir.join("recipe.json"), raw)?;
    new(&dir.join("building-plan.json"), &plan_bytes)?;
    if let Some(b) = journal_binding {
        new(&dir.join("journal-binding.json"), &bytes(b)?)?;
    }
    let result = reference_runner::run_agent_draft(
        &plan["component_layout_plan"],
        binding,
        &native,
        pin,
        &dir.join("native"),
    )?;
    if result["state"] != "isolated_native_document_verified"
        || &result["binding"] != binding
        || result["candidate_sha256"] != digest(&bytes(&plan["component_layout_plan"])?)
        || result["actual_occurrence_bounds_checked"]
            != plan["component_layout_plan"]["world_components"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0)
        || result["protected_voids_checked"]
            != plan["component_layout_plan"]["world_protected_voids"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0)
        || result["native_document"]["native_graph_verified"] != true
        || result["project_write_authorized"] != false
    {
        return Err(bad("native layout receipt mismatch"));
    }
    let mut report = json!({"schema":"tomoai.parametric-building-isolated-result/1","state":"isolated_native_document_verified","building_plan_sha256":plan_sha,"recipe_sha256":digest(raw),"native_cli_sha256":pin,"native_result":result,"actual_geometry_generated":true,"model_calls":0,"project_write_authorized":false,"live_desktop_verified":false,"native_associative_document_update_implemented":false,"structural_verified":false,"survey_verified":false});
    if let Some(b) = journal_binding {
        report["model_calls"] = Value::Null;
        report["native_executor_provider_calls"] = json!(0);
        report["planning_origin"] = json!("selected_agent_receipt");
        report["journal_binding"] = b.clone();
        if b["source_evidence"]["state"] == "research_context_assumption_isolated" {
            report["fidelity_scope"] = json!("editable_assumption_based_concept");
            report["named_reconstruction_completed"] = json!(false);
        }
    }
    new(&dir.join("result.json"), &bytes(&report)?)?;
    Ok(report)
}

/// Trusted local operator; new isolated successor, never overwrites source.
pub fn edit_wall_thickness(
    draft: &Path,
    plan_sha: &str,
    checkpoint_sha: &str,
    revision: u64,
    thickness_mm: i64,
    native: &Path,
    pin: &str,
    out: &Path,
    allow: bool,
) -> Result<Value> {
    if !allow {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit isolated parameter edit required",
        ));
    }
    crate::reference_runner::parametric_delta::run(
        draft,
        plan_sha,
        checkpoint_sha,
        revision,
        thickness_mm,
        native,
        pin,
        out,
    )
}

/// Trusted local continuation of pinned isolated parameter history.
pub fn advance_wall_thickness(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
    allow: bool,
) -> Result<Value> {
    if !allow {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit isolated parameter advance required",
        ));
    }
    crate::reference_runner::parametric_delta::run_advance(raw, native, pin, out)
}

/// Read-only recovery of the current controls from a pinned isolated history.
pub fn inspect_wall_controls(raw: &[u8], native: &Path, pin: &str) -> Result<Value> {
    crate::reference_runner::parametric_delta::inspect_wall_controls(raw, native, pin)
}

/// Read-only current preview, proposed target and immutable output binding.
pub fn prepare_wall_advance_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    capture: &Path,
    complete_pin: &str,
    out: &Path,
) -> Result<Value> {
    prepare_wall_advance_review_with_renderer(raw, native, pin, pin, capture, complete_pin, out)
}
pub fn prepare_wall_advance_review_with_renderer(
    raw: &[u8],
    native: &Path,
    pin: &str,
    renderer_pin: &str,
    capture: &Path,
    complete_pin: &str,
    out: &Path,
) -> Result<Value> {
    crate::reference_runner::parametric_delta::prepare_wall_advance_review(
        raw,
        native,
        pin,
        renderer_pin,
        capture,
        complete_pin,
        out,
    )
}
/// Explicit local operator confirmation of a freshly recomputed review.
pub fn confirm_wall_advance_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    capture: &Path,
    complete_pin: &str,
    out: &Path,
    review_pin: &str,
    allow: bool,
) -> Result<Value> {
    confirm_wall_advance_review_with_renderer(
        raw,
        native,
        pin,
        pin,
        capture,
        complete_pin,
        out,
        review_pin,
        allow,
    )
}
pub fn confirm_wall_advance_review_with_renderer(
    raw: &[u8],
    native: &Path,
    pin: &str,
    renderer_pin: &str,
    capture: &Path,
    complete_pin: &str,
    out: &Path,
    review_pin: &str,
    allow: bool,
) -> Result<Value> {
    crate::reference_runner::parametric_delta::confirm_wall_advance_review(
        raw,
        native,
        pin,
        renderer_pin,
        capture,
        complete_pin,
        out,
        review_pin,
        allow,
    )
}

pub fn prepare_opening_width_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    crate::reference_runner::parametric_delta::prepare_opening_width_review(raw, native, pin, out)
}
pub fn confirm_opening_width_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
    review_pin: &str,
    allow: bool,
) -> Result<Value> {
    crate::reference_runner::parametric_delta::confirm_opening_width_review(
        raw, native, pin, out, review_pin, allow,
    )
}

pub fn prepare_floor_height_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
) -> Result<Value> {
    crate::reference_runner::parametric_delta::prepare_floor_height_review(raw, native, pin, out)
}
pub fn confirm_floor_height_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
    review_pin: &str,
    allow: bool,
) -> Result<Value> {
    crate::reference_runner::parametric_delta::confirm_floor_height_review(
        raw, native, pin, out, review_pin, allow,
    )
}

pub fn prepare_bay_width_review(raw: &[u8], native: &Path, pin: &str, out: &Path) -> Result<Value> {
    crate::reference_runner::parametric_delta::prepare_bay_width_review(raw, native, pin, out)
}
pub fn confirm_bay_width_review(
    raw: &[u8],
    native: &Path,
    pin: &str,
    out: &Path,
    review_pin: &str,
    allow: bool,
) -> Result<Value> {
    crate::reference_runner::parametric_delta::confirm_bay_width_review(
        raw, native, pin, out, review_pin, allow,
    )
}
