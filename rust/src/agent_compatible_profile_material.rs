//! Existing palette group edits on the verified current profile head.
use super::*;
use crate::reference_runner::component_split::{self, material_groups};

fn frame(prompt: &str, controls: &Value) -> Result<Vec<u8>> {
    let packet = serde_json::to_vec(&json!({
        "schema":"tomoai.profile-material-turn/1",
        "user_prompt":prompt,
        "current_controls":controls,
        "instruction":"Choose only actual listed current material groups and an existing destination palette name. Return ONE strict JSON object: {\"type\":\"refine_material_groups\",\"assignments\":[{\"targets\":[{\"prototype\":\"listed prototype\",\"role\":\"listed role\",\"from_material\":\"listed current material\"}],\"to_material\":\"existing palette name\"}]}. Each group includes all its members; total changed members 1..256. No geometry, new RGB, opacity, texture, new material or renderer changes. If no suitable actual palette exists, return {\"type\":\"stop\",\"reason\":\"ambiguous_or_unsupported\"}."
    })).map_err(|_| err(ErrorCode::InvalidIntent,"material frame encoding"))?;
    if packet.len() > MAX_FRAME {
        return Err(err(
            ErrorCode::LimitExceeded,
            "current material controls exceed provider frame limit",
        ));
    }
    Ok(packet)
}

impl CompatibleHost {
    /// Explicit isolated existing-palette capability. Only current logical groups
    /// and palette RGB labels are disclosed; no local paths, IDs or raw archives.
    pub fn run_profile_material_groups(
        &mut self,
        prompt: &str,
        draft: &Path,
        previous: &[PathBuf],
        attempt: &Path,
        recovered: &Path,
        manifest_sha: &str,
        previous_profile_edits: &[PathBuf],
        native: &Path,
        pin: &str,
        out: &Path,
        allow_public_controls: bool,
    ) -> Value {
        self.run_profile_material_groups_with_feedback(
            prompt,
            draft,
            previous,
            attempt,
            recovered,
            manifest_sha,
            previous_profile_edits,
            native,
            pin,
            out,
            allow_public_controls,
            None,
        )
    }

    /// Optional host-selected previous visual review and its exact prepared receipt.
    /// The same isolated/public-control grants apply; feedback is not an action.
    pub fn run_profile_material_groups_with_feedback(
        &mut self,
        prompt: &str,
        draft: &Path,
        previous: &[PathBuf],
        attempt: &Path,
        recovered: &Path,
        manifest_sha: &str,
        previous_profile_edits: &[PathBuf],
        native: &Path,
        pin: &str,
        out: &Path,
        allow_public_controls: bool,
        feedback_files: Option<(&Path, &Path)>,
    ) -> Value {
        let state =
            |name: &str, fault: Option<crate::types::Fault>| json!({"state":name,"fault":fault});
        if self.run_started || !self.receipts.is_empty() {
            return json!({"state":"already_used","automatic_replay_authorized":false});
        }
        self.run_started = true;
        let mut profile_preparation_ms = None;
        let mut frame_bytes = None;
        let mut feedback_binding = None;
        let mut reviews = Vec::new();
        let local=(||->Result<Value>{
            if !allow_public_controls||!self.allow_text||!self.config.credential_ready()||self.cancel.is_cancelled(){
                return Err(err(ErrorCode::WriteNotAuthorized,"explicit public concept control disclosure and configured provider required"));
            }
            if self.research_requested||self.public_image_vision_enabled||!native.is_absolute()||!out.is_absolute()||out.exists()||crate::reference_runner::digest_file(native,256*1024*1024)?!=pin {
                return Err(err(ErrorCode::InvalidIntent,"pinned native, fresh isolated material output and text only required"));
            }
            let started=Instant::now();
            let mut manifest=Vec::new();
            File::open(recovered.join("seed-manifest.json")).map_err(|_|err(ErrorCode::InvalidIntent,"retained profile manifest unavailable"))?.take(1024*1024+1).read_to_end(&mut manifest).map_err(|_|err(ErrorCode::InvalidIntent,"retained profile manifest read failed"))?;
            if manifest.len()>1024*1024||hash(&manifest)!=manifest_sha {
                return Err(err(ErrorCode::Stale,"retained profile manifest pin differs"));
            }
            let mut h=component_split::load_profile_storey_head(draft,previous,attempt,recovered,&manifest,manifest_sha,previous_profile_edits)?;
            let controls=material_groups::profile_controls(&h)?;
            profile_preparation_ms=Some(started.elapsed().as_millis().min(u64::MAX as u128) as u64);
            if !controls["palette"].as_array().is_some_and(|p|p.len()>1) || !controls["groups"].as_array().is_some_and(|g|!g.is_empty()) {
                return Ok(state("need_user_choice",Some(err(ErrorCode::InvalidIntent,"no alternate existing palette or editable current material groups available"))));
            }
            let mut packet=frame(prompt,&controls)?;
            if let Some((review_path,prepared_path))=feedback_files {
                use crate::visual_feedback::{prepare_verified_visual_feedback,HostReviewedCheckpoint,HostVisualFeedbackScope};
                let review=h.pin_local(review_path,64*1024,None)?;
                let prepared=h.pin_local(prepared_path,64*1024,None)?;
                let current=h.current_feedback_checkpoint()?;
                let ancestors=h.feedback_ancestors.iter().map(|(sha,revision,occurrences)|HostReviewedCheckpoint {sha256:sha.as_str(),revision:*revision,occurrences:*occurrences}).collect::<Vec<_>>();
                let feedback=prepare_verified_visual_feedback(&review,&hash(&review),&prepared,&hash(&prepared),HostVisualFeedbackScope {
                    original_checkpoint_sha256:&h.feedback_origin_checkpoint_sha256,
                    original_goal_sha256:h.feedback_origin_goal_sha256.as_deref().ok_or_else(||err(ErrorCode::InvalidIntent,"original public goal unavailable for visual feedback"))?,
                    current:HostReviewedCheckpoint{sha256:&current.0,revision:current.1,occurrences:current.2},ancestors:&ancestors
                })?;
                packet=feedback.append_to_model_frame(&packet)?;
                feedback_binding=Some(feedback.local_receipt().clone());
            }
            frame_bytes=Some(packet.len());
            if self.cancel.is_cancelled(){return Err(err(ErrorCode::WriteNotAuthorized,"material proposal cancelled before provider"))}
            let decision=self.infer(&packet,Instant::now()+self.config.timeout,32768)?;
            if self.cancel.is_cancelled()||self.receipts.len()!=1||self.receipts[0]["state"]!="valid_reply"{
                return Err(err(ErrorCode::WriteNotAuthorized,"material provider decision unavailable or cancelled"));
            }
            let choice=strict_json_bounded(&decision,32768).map_err(|_|err(ErrorCode::InvalidIntent,"strict material group JSON decision required"))?;
            if choice==json!({"type":"stop","reason":"ambiguous_or_unsupported"}) {return Ok(state("need_user_choice",None));}
            if choice["type"]!="refine_material_groups" {return Err(err(ErrorCode::InvalidIntent,"material capability requires offered group assignment or stop"));}
            reviews.push(json!({"state":"existing_palette_groups_proposed","decision_sha256":hash(&decision),"exact_model_reply":std::str::from_utf8(&decision).map_err(|_|err(ErrorCode::Unknown,"admitted decision UTF-8"))?,"native_started":false}));
            let result=material_groups::run_profile_groups(&decision,h,native,pin,out,true)?;
            Ok(json!({"state":"verified_native_refinement","selected_control":choice,"native_successor":result}))
        })().unwrap_or_else(|e|state("refinement_refused_or_failed",Some(e)));
        let valid = self.receipts.iter().any(|r| r["state"] == "valid_reply");
        let mut result = json!({"schema":"tomoai.compatible-component-split-run/1","mode":if valid&&self.config.provider.is_local(){"loopback_response"}else if valid{"live_llm"}else if self.receipts.is_empty(){"local_only"}else{"provider_attempt_unverified"},"provider":self.config.provider.name(),"outcome":local,"provider_boundary_attempts":self.receipts.len(),"provider_http_receipts":self.receipts,"total_reported_tokens":self.receipts.iter().any(|r|r["reported_usage"].is_object()).then_some(self.total_tokens),"actual_remote_model_calls":if self.config.provider.is_local(){json!(0)}else if self.receipts.is_empty(){json!(0)}else{Value::Null},"proposal_reviews":reviews,"profile_preparation_elapsed_ms":profile_preparation_ms,"model_frame_bytes":frame_bytes,"provider_streams_complete":!self.receipts.is_empty()&&self.receipts.iter().all(|r|r["state"]=="valid_reply"),"token_usage_complete":!self.receipts.is_empty()&&self.receipts.iter().all(|r|r["state"]=="valid_reply"&&r["usage_complete"]==true),"actual_native_document_edited":local["state"]=="verified_native_refinement","actual_geometry_generated":false,"appearance_improvement_verified":false,"isolated_partial_artifacts_may_exist":local["state"]!="verified_native_refinement"&&out.exists(),"project_write_authorized":false,"automatic_replay_authorized":false});
        if let Some(binding) = feedback_binding {
            result["visual_feedback"] = binding;
        }
        result
    }
}
