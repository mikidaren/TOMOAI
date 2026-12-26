//! Explicit scanned-PDF visual concept route. Actual local rasterization is
//! evidence, not vector extraction or survey. Reuses the existing vision MCP
//! and isolated native geometry pipeline without a second provider carrier.
use crate::{
    agent_provider::compatible::CompatibleHost,
    local_pdf_drawing::{render_page, PdfPageReview},
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::path::Path;

/// All paths are selected by the owning host, never the model.
pub struct PdfScanAgentPaths<'a> {
    pub pdf: &'a Path,
    pub cairo: &'a Path,
    pub cairo_sha: &'a str,
    pub image_out: &'a Path,
    pub native: &'a Path,
    pub native_sha: &'a str,
    pub draft_out: &'a Path,
}
/// Requires actual image-only page recognition, separate image disclosure and
/// an isolated new draft grant. Other vector/mixed pages retain the normal path.
pub fn run_pdf_scan_agent(
    host: &mut CompatibleHost,
    prompt: &str,
    review: &PdfPageReview,
    nominal_scale: Option<u32>,
    allow_image_vision: bool,
    allow_isolated_draft: bool,
    paths: PdfScanAgentPaths<'_>,
) -> Result<Value> {
    if !review.lines.is_empty() || review.raster_or_image_count == 0 {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "selected page is not a scan-only PDF reference",
        ));
    }
    if nominal_scale.is_some_and(|s| !(1..=100000).contains(&s)) {
        return Err(Fault::new(
            ErrorCode::InvalidIntent,
            "invalid nominal PDF scale",
        ));
    }
    let mut result = json!({"schema":"tomoai.local-pdf-scan-agent/1","state":"needs_scan_vision","source_sha256":review.source_sha256,"page":review.page,"raster_or_image_count":review.raster_or_image_count,"nominal_scale_denominator":nominal_scale,"scale_verified":false,"vector_geometry_extracted":false,"actual_geometry_generated":false,"actual_provider_attempts":0,"original_prompt_sha256":crate::agent_loop::hash(prompt.as_bytes()),"project_write_authorized":false,"automatic_replay_authorized":false});
    if !allow_image_vision || !allow_isolated_draft || crate::goal_planner::strict_offline(prompt) {
        return Ok(result);
    }
    let receipt = render_page(
        paths.pdf,
        &review.source_sha256,
        review.page,
        paths.cairo,
        paths.cairo_sha,
        paths.image_out,
    )?;
    let sha = receipt["image_sha256"]
        .as_str()
        .ok_or_else(|| Fault::new(ErrorCode::Unknown, "PDF page raster pin absent"))?
        .to_owned();
    result["local_page_image"] = receipt;
    let effective_prompt=format!("{prompt}\n\n[Host evidence: the supplied image is a locally rendered scan of the selected PDF page {}. It is not a vector drawing or a measured model. Nominal 1:N denominator supplied by the host: {}. Use visual inference only; if the user permits conceptual estimates, use adjustable assumptions and disclose unknown dimensions. Never claim actual measured scale or original vector extraction. Do not search for other sources.]",review.page, nominal_scale.map(|s|s.to_string()).unwrap_or_else(||"unknown".into()));
    if let Err(fault) = host
        .enable_local_reference_images(&effective_prompt, &[(paths.image_out.to_path_buf(), sha)])
    {
        result["fault"] = json!(fault);
        return Ok(result);
    }
    let native = host.run_isolated(
        &effective_prompt,
        paths.native,
        paths.native_sha,
        paths.draft_out,
    );
    result["actual_provider_attempts"] = json!(host.receipts().len());
    result["actual_geometry_generated"] = json!(native["actual_geometry_generated"] == true);
    result["state"] = json!(if native["actual_geometry_generated"] == true
        && native["native_draft"]["state"] == "isolated_native_document_verified"
    {
        "isolated_native_visual_concept"
    } else if native["mode"] == "offline_fallback" {
        "needs_scan_vision"
    } else {
        "scan_visual_draft_not_verified"
    });
    result["native_report"] = native;
    Ok(result)
}
