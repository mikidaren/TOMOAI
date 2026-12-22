//! Explicit local preview and individually approved free-only model delivery.
use std::{ffi::OsString, path::Path};
use tomoai_core::{
    opencode_provider::{review_local_reference, OpenCodeCarrier},
    types::{ErrorCode, Fault, Result},
};
fn usage() -> Fault {
    Fault::new(ErrorCode::InvalidIntent,
      "agent-opencode-reference-review --bundle ABS --model FREE_ID; agent-opencode-reference-build adds --approve-review SHA --opencode ABS --opencode-sha256 SHA --provider-work NEW --native-cli ABS --native-sha256 SHA --out NEW --allow-public-text --allow-isolated-draft")
}
pub(super) fn run(args: &[OsString], build: bool) -> Result<serde_json::Value> {
    let expected_args = if build { 21 } else { 5 };
    if args.len() != expected_args || args[1] != "--bundle" || args[3] != "--model" {
        return Err(usage());
    }
    if build
        && !(args[5] == "--approve-review"
            && args[7] == "--opencode"
            && args[9] == "--opencode-sha256"
            && args[11] == "--provider-work"
            && args[13] == "--native-cli"
            && args[15] == "--native-sha256"
            && args[17] == "--out"
            && args[19] == "--allow-public-text"
            && args[20] == "--allow-isolated-draft")
    {
        return Err(usage());
    }
    let exact_model = args[4].to_str().ok_or_else(usage)?;
    let review = review_local_reference(Path::new(&args[2]), exact_model)?;
    if !build {
        return Ok(review.receipt().clone());
    }
    let approved = args[6].to_str().ok_or_else(usage)?;
    if approved != review.approved_digest() {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "explicit exact observed-source review approval required",
        ));
    }
    // No model configuration, credential read, or carrier startup before exact approval.
    let mut host = OpenCodeCarrier::new(
        Path::new(&args[8]),
        args[10].to_str().ok_or_else(usage)?,
        Path::new(&args[12]),
        std::env::var("TOMOAI_OPENCODE_API_KEY").ok(),
        true,
        false,
        false,
    )?;
    host.run_reviewed_reference(
        review,
        approved,
        Path::new(&args[14]),
        args[16].to_str().ok_or_else(usage)?,
        Path::new(&args[18]),
    )
}
