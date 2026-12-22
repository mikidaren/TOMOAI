//! Host-only, same-run, observed-source concept admission.
//! A registry scope identifies a record, not the content or rights of an image.
use super::{bytes, explicit_concept_output, fault, hash, invalid};
use crate::{
    reference_perception_host::{BackendMode, HostAttemptState, HostPerceptionResult},
    reference_subject_scope::SubjectScope,
    source_receipt::{verify_supplied_bytes, AcquisitionReceipt, ByteCheck, SourceReceipt},
    types::{ErrorCode, Result},
};
use serde::Serialize;
use serde_json::{json, Value};

#[path = "reference_review_webp.rs"]
mod review_webp;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceViewRole {
    Front,
    End,
    Oblique,
    Roof,
}

/// Small trusted reviewer observations; no quotation, commands, dimensions, or raw image data.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceViewCue {
    AsymmetricOpenings,
    RecessedBays,
    CircularMass,
    SteppedSilhouette,
    ContrastingPanels,
    FlatRoofProjection,
    PrimaryColorAccents,
    ExteriorBalcony,
    TwoStoreyVolume,
    HorizontalBandWindows,
}

/// This is an explicit host assertion based on human/authorized operator review.
/// The Rust value and byte checks do not authenticate reviewers or verify architecture.
pub struct ReviewedReferenceView<'a> {
    pub subject_scope_sha256: &'a str,
    pub view_role: ReferenceViewRole,
    pub cues: &'a [ReferenceViewCue],
    pub source: &'a SourceReceipt,
    pub image_bytes: &'a [u8],
    pub observation: ReferenceObservationWitness<'a>,
}
pub enum ReferenceObservationWitness<'a> {
    /// Host directly reviewed original pixels in the local session; no transfer.
    LocalReview,
    /// Host reviewed the result from the existing one-shot approved transport.
    ApprovedPerception {
        image_id: &'a str,
        result: &'a HostPerceptionResult,
    },
}

pub struct ReferenceObservationAdmission {
    prompt_sha: String,
    run_sha: String,
    epoch: u64,
    provider_projection: Value,
    local_receipt: Value,
}

fn is_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
pub(super) fn explicit_source_concept(input: &str) -> bool {
    let s: String = input
        .chars()
        .map(|c| match c as u32 {
            0xff01..=0xff5e => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect();
    // Deliberately conservative, including when exact/construction wording is ambiguous.
    // Explicitly excluding 1:1 is admitted only as a standalone clause.
    let s = s
        .split(['。', '，', ',', ';', '；', '.', '\n'])
        .map(str::trim)
        .filter(|t| {
            !matches!(
                *t,
                "不要求1:1"
                    | "不需要1:1"
                    | "不要求一比一"
                    | "not a 1:1 reconstruction"
                    | "no need for a 1:1 reconstruction"
            )
        })
        .collect::<Vec<_>>()
        .join("。");
    if !explicit_concept_output(&s) {
        return false;
    }
    static HARD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    !HARD.get_or_init(||regex::Regex::new(
        r"1\s*:\s*1|一比一|按现状|按实物|原貌|以实物为准|施工级|可施工|精确(?:尺寸|复原|还原|重建)|实际尺寸|真实尺寸|测绘|实测|竣工|不要简化|不要(?:[^。]{0,5})概念|\b(?:as[- ]built|survey[- ]grade|exact (?:dimensions|reconstruction|replica)|construction[- ]ready)\b"
    ).unwrap()).is_match(&s)
}

impl ReferenceObservationAdmission {
    /// Only call after the owning host independently matched the pictured
    /// building and the exact host reviewed view to this registered subject.
    /// Public imagery or a source receipt alone never supplies that review.
    pub fn admit(
        prompt: &str,
        run_sha: &str,
        epoch: u64,
        subject: &SubjectScope,
        reviewed: ReviewedReferenceView<'_>,
    ) -> Result<Self> {
        if prompt.len() > 8192 || !is_sha(run_sha) || epoch == 0 || !explicit_source_concept(prompt)
        {
            return Err(invalid(
                "explicit source-informed concept and current trusted run required",
            ));
        }
        let prompt_sha = hash(prompt.as_bytes());
        let scope = subject.fingerprint();
        if subject.original_goal_sha256() != prompt_sha
            || reviewed.subject_scope_sha256 != scope
            || !(1..=8).contains(&reviewed.cues.len())
            || reviewed.image_bytes.len() > 4 * 1024 * 1024
            || verify_supplied_bytes(reviewed.source, Some(reviewed.image_bytes))?
                != ByteCheck::ByteIdentityMatches
        {
            return Err(fault(
                ErrorCode::Stale,
                "reviewed view does not match original subject scope or image bytes",
            ));
        }
        let (width, height, _) = match &reviewed.source.acquisition {
            AcquisitionReceipt::Bytes { media_type, .. } if media_type == "image/png" => {
                crate::reference_input::decode(reviewed.image_bytes)?
            }
            AcquisitionReceipt::Bytes { media_type, .. } if media_type == "image/jpeg" => {
                crate::reference_image_roi::decoded_jpeg(reviewed.image_bytes)?
            }
            AcquisitionReceipt::Bytes { media_type, .. } if media_type == "image/webp" => {
                review_webp::decoded_webp(reviewed.image_bytes)?
            }
            _ => {
                return Err(invalid(
                    "review requires PNG, JPEG or bounded static opaque WebP bytes",
                ))
            }
        };
        let asset_sha = hash(reviewed.image_bytes);
        let (method, perception) = match reviewed.observation {
            ReferenceObservationWitness::LocalReview => ("trusted_local_review", None),
            ReferenceObservationWitness::ApprovedPerception { image_id, result } => {
                let receipt = result.receipt();
                if receipt.state != HostAttemptState::ReplyReceived
                    || receipt.host_epoch != epoch
                    || receipt.backend.mode == BackendMode::SimulatedFixture
                    || !result.matches_observed_image(image_id, &asset_sha)
                {
                    return Err(fault(
                        ErrorCode::Stale,
                        "no matching approved observation result",
                    ));
                }
                (
                    "host_review_of_approved_perception",
                    Some(hash(
                        &serde_json::to_vec(receipt)
                            .map_err(|_| invalid("cannot encode perception receipt"))?,
                    )),
                )
            }
        };
        let projection = json!({"view_role":reviewed.view_role,"observed_cues":reviewed.cues,"basis":"unmeasured_host_review"});
        let source_receipt_sha = hash(
            &serde_json::to_vec(reviewed.source)
                .map_err(|_| invalid("cannot encode source receipt"))?,
        );
        let receipt = json!({
            "state":"source_informed_editable_concept","original_prompt_sha256":prompt_sha,
            "run_sha256":run_sha,"host_epoch":epoch,"subject_scope_sha256":scope,
            "asset_sha256":asset_sha,"source_receipt_sha256":source_receipt_sha,"pixel_size":[width,height],
            "view_observation_sha256":hash(&bytes(&projection)),"observation_method":method,
            "perception_receipt_sha256":perception,"measurement_verified":false,
            "as_built_verified":false,"rights_verified":false,"asset_egress_authorized":false,
            "execution_authorized":false
        });
        Ok(Self {
            prompt_sha,
            run_sha: run_sha.into(),
            epoch,
            provider_projection: projection,
            local_receipt: receipt,
        })
    }
    pub(super) fn matches(&self, prompt_sha: &str, current: Option<(&str, u64)>) -> bool {
        self.prompt_sha == prompt_sha && current == Some((self.run_sha.as_str(), self.epoch))
    }
    /// Sanitized host-only review projection; does not authorize inference.
    pub(crate) fn operator_projection(&self) -> &Value {
        &self.provider_projection
    }
    pub(super) fn projection(&self) -> &Value {
        &self.provider_projection
    }
    pub(super) fn receipt(&self) -> &Value {
        &self.local_receipt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent_loop::{run_loop, End, Journal, LoopHost, PrepareTool, StopReason},
        mcp::LocalAgentMcp,
        source_receipt::{Retention, RightsStatement, SourceLocation},
    };
    use std::time::Instant;

    const PROMPT: &str = "请查公开资料重建参考建筑 The House。请做一个可编辑的概念模型。";
    const RUN: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    fn fixture(
        task: &str,
        scope_task: &str,
        damaged: bool,
    ) -> Result<ReferenceObservationAdmission> {
        let mut png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png, 1, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&[128, 64, 32])
                .unwrap();
        }
        let subject = crate::reference_subject_scope::tests::synthetic_scope_for_goal(&hash(
            scope_task.as_bytes(),
        ));
        let receipt = SourceReceipt {
            schema: "tomoai.source-receipt/1".into(),
            source_id: "local-image-fixture".into(),
            publisher: "Test author".into(),
            title: "Synthetic local review image".into(),
            source: SourceLocation::HostLocalRef {
                reference: "synthetic-local-image".into(),
            },
            acquisition: AcquisitionReceipt::Bytes {
                acquired_utc: "2026-12-22".into(),
                media_type: "image/png".into(),
                bytes: png.len() as u64,
                sha256: hash(&png),
                retention: Retention::AvailableForLocalRecheck,
            },
            rights: RightsStatement::Unknown,
            claims: vec![],
        };
        if damaged {
            png[0] ^= 1;
        }
        ReferenceObservationAdmission::admit(
            task,
            RUN,
            1,
            &subject,
            ReviewedReferenceView {
                subject_scope_sha256: &subject.fingerprint(),
                view_role: ReferenceViewRole::End,
                cues: &[ReferenceViewCue::AsymmetricOpenings],
                source: &receipt,
                image_bytes: &png,
                observation: ReferenceObservationWitness::LocalReview,
            },
        )
    }
    struct Host {
        mcp: LocalAgentMcp,
        evidence: Option<ReferenceObservationAdmission>,
        epoch: u64,
        frames: usize,
        allow: bool,
        change_epoch: bool,
    }
    impl LoopHost for Host {
        fn take_reference_observation(&mut self) -> Option<ReferenceObservationAdmission> {
            self.evidence.take()
        }
        fn reference_observation_context(&self) -> Option<(&str, u64)> {
            Some((RUN, self.epoch))
        }
        fn allow_reference_observation_payload(&mut self, _: &[u8]) -> bool {
            self.allow
        }
        fn mcp(&mut self, frame: &[u8], deadline: Instant) -> Result<Option<Vec<u8>>> {
            self.mcp.exchange(frame, deadline)
        }
        fn allow_provider_payload(&mut self, _: &[u8]) -> bool {
            true
        }
        fn infer(&mut self, frame: &[u8], _: Instant, _: usize) -> Result<Vec<u8>> {
            self.frames += 1;
            let v: Value = serde_json::from_slice(frame).unwrap();
            assert_eq!(
                v["reference_observation"]["observed_cues"],
                json!(["asymmetric_openings"])
            );
            assert!(v["reference_observation"].get("asset_sha256").is_none());
            assert!(v["reference_observation"].get("source_id").is_none());
            let offered = v["offers"].as_array().unwrap();
            assert_eq!(offered.len(), 1);
            assert_eq!(offered[0]["tool"], "component_layout");
            if self.change_epoch {
                self.epoch += 1;
            }
            if self.frames == 1 {
                return Ok(bytes(
                    &json!({"type":"call","tool":"component_layout","arguments":{
                        "schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"fixture",
                        "evidence":{"kind":"explicit_concept"},"materials":[{"key":"stone","rgb":[190,180,160]}],
                        "prototypes":[{"key":"wall","extent_mm":[2000,500,3000],"parts":[{"key":"body","role":"wall","rect":{"origin_mm":[0,0,0],"size_mm":[2000,500,3000]},"repeats":[],"material":"stone","basis":"explicit_concept_assumption","photo_region_note":"unmeasured concept"}],"protected_voids":[]}],
                        "instances":[{"key":"a","prototype":"wall","group":"end-wall","origin_mm":[0,0,0]}]
                    }}),
                ));
            }
            let id = v["observations"].as_array().unwrap().last().unwrap()["receipt_id"]
                .as_u64()
                .unwrap();
            Ok(bytes(&json!({"type":"finish","receipt_id":id})))
        }
    }
    fn host(evidence: Option<ReferenceObservationAdmission>) -> Host {
        Host {
            mcp: LocalAgentMcp::default(),
            evidence,
            epoch: 1,
            frames: 0,
            allow: true,
            change_epoch: false,
        }
    }

    #[test]
    fn standalone_no_one_to_one_is_not_a_hard_requirement() {
        assert!(explicit_source_concept(
            "请查公开资料重建参考建筑。请做一个可编辑的概念模型。不要求1:1。"
        ));
        assert!(!explicit_source_concept(
            "请做一个可编辑的概念模型。不要求1:1。但是必须精确尺寸。"
        ));
        assert!(!explicit_source_concept("不要概念，只要求1:1。"));
    }
    #[test]
    fn actual_local_mcp_opens_only_same_run_reviewed_concept_branch() {
        let mut h = host(Some(fixture(PROMPT, PROMPT, false).unwrap()));
        let mut j = Journal::default();
        let End::PreparedDraft { receipt_id } =
            run_loop(&mut h, PROMPT, &[PrepareTool::ComponentLayout], &mut j).unwrap()
        else {
            panic!("native concept planning receipt absent")
        };
        assert_eq!(h.frames, 2);
        assert_eq!(
            j.local_result(receipt_id).unwrap()["actual_geometry_generated"],
            false
        );
        assert!(h.evidence.is_none());
        assert!(
            matches!(j.execute_prepared_isolated(receipt_id,std::path::Path::new("not-read"),"",std::path::Path::new("not-written")),Err(e) if e.code==ErrorCode::Stale)
        );
    }

    #[test]
    fn no_source_moved_scope_denied_projection_and_epoch_drift_fail_closed() {
        assert!(fixture(PROMPT, "unrelated scope", false).is_err());
        assert!(fixture(PROMPT, PROMPT, true).is_err());
        let hard = format!("{PROMPT}必须与现状一比一。");
        assert!(fixture(&hard, &hard, false).is_err());
        for (admit, epoch, allow, change, want_frames) in [
            (false, 1, true, false, 0),
            (true, 2, true, false, 0),
            (true, 1, false, false, 0),
            (true, 1, true, true, 1),
        ] {
            let mut h = host(admit.then(|| fixture(PROMPT, PROMPT, false).unwrap()));
            h.epoch = epoch;
            h.allow = allow;
            h.change_epoch = change;
            let mut j = Journal::default();
            let result = run_loop(&mut h, PROMPT, &[PrepareTool::ComponentLayout], &mut j).unwrap();
            if allow {
                assert!(matches!(
                    result,
                    End::Stopped {
                        reason: StopReason::NeedEvidence
                    }
                ));
            } else {
                assert!(matches!(result, End::ProviderNotAuthorized));
            }
            assert_eq!(h.frames, want_frames);
        }
    }
}
