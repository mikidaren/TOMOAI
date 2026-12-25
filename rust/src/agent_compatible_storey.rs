use super::*;
/// Retain only offered logical names, fixed vocabulary and integer dimensions
/// for operator diagnosis. Never retain arbitrary provider fields or text.
fn safe_profile_choice(choice: &Value, controls: &Value) -> Value {
    let groups = controls["groups"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let group = groups
        .iter()
        .find(|g| {
            g["prototype"] == choice["prototype"]
                && g["instance"] == choice["instance"]
                && g["core"]["part"] == choice["core_part"]
        })
        .or_else(|| {
            groups.iter().find(|g| {
                g["prototype"] == choice["prototype"] && g["instance"] == choice["instance"]
            })
        });
    let offered_name = |key: &str| group.map(|g| g[key].clone()).unwrap_or(Value::Null);
    let core = group
        .filter(|g| g["core"]["part"] == choice["core_part"])
        .map(|g| g["core"]["part"].clone())
        .unwrap_or(Value::Null);
    let floors = choice["floor_parts"]
        .as_array()
        .filter(|a| a.len() == 2)
        .map(|a| {
            a.iter()
                .map(|p| {
                    group
                        .and_then(|g| g["floor_pairs"].as_array())
                        .is_some_and(|pairs| {
                            pairs.iter().any(|pair| {
                                pair["parts"].as_array().is_some_and(|parts| {
                                    parts.iter().any(|part| part["part"] == *p)
                                })
                            })
                        })
                        .then(|| p.clone())
                        .unwrap_or(Value::Null)
                })
                .collect::<Vec<_>>()
        })
        .map(Value::Array)
        .unwrap_or(Value::Null);
    let integer = |v: &Value| v.as_i64().map(|n| json!(n)).unwrap_or(Value::Null);
    let triple = |v: &Value| {
        v.as_array()
            .filter(|a| a.len() == 3 && a.iter().all(|n| n.as_i64().is_some()))
            .map(|a| Value::Array(a.clone()))
            .unwrap_or(Value::Null)
    };
    let side = choice["portal"]["side"]
        .as_str()
        .filter(|s| {
            matches!(
                *s,
                "negative_x" | "positive_x" | "negative_y" | "positive_y"
            )
        })
        .map(|s| json!(s))
        .unwrap_or(Value::Null);
    let mut shaft = json!({});
    let mut portal = json!({});
    // Preserve explicit numeric input only; don't invent absent optional fields or
    // imply legacy endpoint fields are needed by the semantic correction.
    for k in ["width_mm", "depth_mm", "center_x_mm", "center_y_mm"] {
        if choice["shaft"].get(k).is_some() {
            shaft[k] = integer(&choice["shaft"][k]);
        }
    }
    for k in ["width_mm", "height_mm", "center_mm"] {
        if choice["portal"].get(k).is_some() {
            portal[k] = integer(&choice["portal"][k]);
        }
    }
    if choice["portal"].get("side").is_some() {
        portal["side"] = side;
    }
    for k in ["origin_mm", "size_mm"] {
        if choice["shaft"].get(k).is_some() {
            shaft[k] = triple(&choice["shaft"][k]);
        }
        if choice["portal"].get(k).is_some() {
            portal[k] = triple(&choice["portal"][k]);
        }
    }
    let mut safe = json!({"type":if choice["type"]=="storey_core_revision"{json!("storey_core_revision")}else{Value::Null},"prototype":offered_name("prototype"),"instance":offered_name("instance"),"floor_parts":floors,"core_part":core,"shaft":shaft,"portal":portal});
    if let Some(b) = choice["allow_additive_material"].as_bool() {
        safe["allow_additive_material"] = json!(b);
    }
    safe
}

/// Logical selection and actual sizes/elevations only. World XY origins are
/// internal to the verified station mapping, not model-owned shaft inputs.
fn profile_storey_public_controls(controls: &Value) -> Result<Value> {
    let bad = || {
        err(
            ErrorCode::InvalidIntent,
            "current profile selection controls malformed",
        )
    };
    let groups = controls["groups"].as_array().ok_or_else(bad)?;
    let iz = |v: &Value| v[2].as_i64().ok_or_else(bad);
    let mut public = Vec::new();
    for g in groups {
        let core = &g["core"];
        let core_base = iz(&core["origin_mm"])?;
        let core_top = core_base
            .checked_add(iz(&core["size_mm"])?)
            .ok_or_else(bad)?;
        let mut pairs = Vec::new();
        for p in g["floor_pairs"].as_array().ok_or_else(bad)? {
            let deck_top = iz(&p["deck_origin_mm"])?
                .checked_add(iz(&p["deck_size_mm"])?)
                .ok_or_else(bad)?;
            let parts = p["parts"]
                .as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|part| json!({"part":part["part"],"size_mm":part["size_mm"]}))
                .collect::<Vec<_>>();
            pairs.push(json!({"parts":parts,"deck_size_mm":p["deck_size_mm"],"floor_top_preimage_elevation_mm":deck_top,"portal_height_exclusive_max_mm":core_top.checked_sub(deck_top).ok_or_else(bad)?}));
        }
        public.push(json!({"prototype":g["prototype"],"instance":g["instance"],"core":{"part":core["part"],"size_mm":core["size_mm"],"base_preimage_elevation_mm":core_base},"floor_pairs":pairs}));
    }
    Ok(
        json!({"schema":"tomoai.profile-storey-semantic-controls/1","admitted":controls["admitted"],"floor_pair_count":controls["floor_pair_count"],"groups":public,"coordinate_basis":"Integer-mm parameters before existing profile deformation. Elevations identify levels; they are not inputs for shaft or portal placement."}),
    )
}
impl CompatibleHost {
    pub fn run_storey_core_revision(
        &mut self,
        prompt: &str,
        draft: &Path,
        native: &Path,
        pin: &str,
        out: &Path,
        allow_public_controls: bool,
    ) -> Value {
        use crate::reference_runner::component_split::storey_core_revision as storey;
        if self.run_started || !self.receipts.is_empty() {
            return json!({"state":"already_used","automatic_replay_authorized":false});
        }
        self.run_started = true;
        let local=(||->Result<Value>{
            if !allow_public_controls||!self.allow_text||!self.config.credential_ready()||self.cancel.is_cancelled(){return Err(err(ErrorCode::WriteNotAuthorized,"explicit public concept disclosure and additive isolated edit required"));}
            if self.research_requested||self.public_image_vision_enabled||!native.is_absolute()||!out.is_absolute()||out.exists()||crate::reference_runner::digest_file(native,256*1024*1024)?!=pin{return Err(err(ErrorCode::InvalidIntent,"pinned native, fresh isolated output and text only required"));}
            let controls=storey::agent_controls(draft)?;
            let packet=serde_json::to_vec(&json!({
                "schema":"tomoai.storey-core-revision-turn/1","goal":prompt,
                "current_prototypes":controls["prototypes"],
                "guidance":"Select one existing flat shared prototype, exactly two floor parts and one solid core. Revise both floors into a connected complete rectangular deck minus a through shaft, keep existing floor bottom/top. Core starts immediately above deck; replace with shaft walls and portal with clear head below core top. Every replacement cell is a positive box on the 125mm grid; origin_mm is relative to that selected old part's minimum (signed offsets allowed). Shaft and portal origins are relative to old core minimum. Portal starts at deck top, reaches exterior core side and touches shaft. Preserve all material in core outside shaft and portal. Both floor and core are partitioned into 2..16 nonoverlapping cells each. Explicit additive concept bridges must stay in combined old floor envelope. All shared prototype occurrences will change; other parts are preserved. Do not infer an actual as-built interior or structural safety.",
                "reply_contract":{"type":"storey_core_revision","prototype":"offered prototype key","allow_additive_material":true,"targets":[{"part":"offered part","parts":[{"key":"unique short label","origin_mm":[0,0,0],"size_mm":[125,125,125]}]}],"shaft":{"origin_mm":[0,0,0],"size_mm":[125,125,125]},"portal":{"origin_mm":[0,0,0],"size_mm":[125,125,125]}},
                "alternative":{"type":"stop","reason":"ambiguous_or_unsupported"}
            })).map_err(|_|err(ErrorCode::InvalidIntent,"storey model frame"))?;
            if packet.len()>MAX_FRAME{return Err(err(ErrorCode::LimitExceeded,"storey frame too large"));}
            let deadline=Instant::now()+self.config.timeout;
            let decision=self.infer(&packet,deadline,32768)?;
            if self.cancel.is_cancelled()||Instant::now()>=deadline||self.receipts.len()!=1||self.receipts[0]["state"]!="valid_reply"{return Err(err(ErrorCode::WriteNotAuthorized,"storey decision unavailable or cancelled"));}
            let choice=strict_json_bounded(&decision,32768).map_err(|_|err(ErrorCode::InvalidIntent,"strict storey JSON decision required"))?;
            if choice==json!({"type":"stop","reason":"ambiguous_or_unsupported"}){return Ok(json!({"state":"need_user_choice"}));}
            let raw=storey::bind_agent_choice(choice.clone(),&controls)?;
            let result=storey::run_local(&raw,draft,native,pin,out,true)?;
            Ok(json!({"state":"verified_native_refinement","selected_control":choice,"native_successor":result}))
        })().unwrap_or_else(|e|json!({"state":"refinement_refused_or_failed","fault":e}));
        let valid = self.receipts.iter().any(|r| r["state"] == "valid_reply");
        json!({"schema":"tomoai.compatible-component-split-run/1","mode":if valid&&self.config.provider.is_local(){"loopback_response"}else if valid{"live_llm"}else if self.receipts.is_empty(){"local_only"}else{"provider_attempt_unverified"},"provider":self.config.provider.name(),"outcome":local,"provider_boundary_attempts":self.receipts.len(),"provider_http_receipts":self.receipts,"total_reported_tokens":self.receipts.iter().any(|r|r["reported_usage"].is_object()).then_some(self.total_tokens),"actual_remote_model_calls":if self.config.provider.is_local()||self.receipts.is_empty(){json!(0)}else{Value::Null},"provider_streams_complete":!self.receipts.is_empty()&&self.receipts.iter().all(|r|r["state"]=="valid_reply"),"token_usage_complete":!self.receipts.is_empty()&&self.receipts.iter().all(|r|r["state"]=="valid_reply"&&r["usage_complete"]==true),"actual_native_document_edited":local["state"]=="verified_native_refinement","actual_geometry_generated":if local["state"]=="verified_native_refinement"{json!(true)}else if out.exists(){Value::Null}else{json!(false)},"isolated_partial_artifacts_may_exist":local["state"]!="verified_native_refinement"&&out.exists(),"project_write_authorized":false,"automatic_replay_authorized":false})
    }

    pub fn run_profile_storey_revision(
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
        use crate::reference_runner::component_split as profile;
        if self.run_started || !self.receipts.is_empty() {
            return json!({"state":"already_used","automatic_replay_authorized":false});
        }
        self.run_started = true;
        let mut proposal_reviews = Vec::new();
        let local=(||->Result<Value>{
            if !allow_public_controls||!self.allow_text||!self.config.credential_ready()||self.cancel.is_cancelled(){return Err(err(ErrorCode::WriteNotAuthorized,"explicit public concept disclosure and additive isolated edit required"));}
            if self.research_requested||self.public_image_vision_enabled||!native.is_absolute()||!out.is_absolute()||out.exists()||crate::reference_runner::digest_file(native,256*1024*1024)?!=pin{return Err(err(ErrorCode::InvalidIntent,"pinned native, fresh isolated profile output and text only required"));}
            let mut manifest=Vec::new();
            File::open(recovered.join("seed-manifest.json")).map_err(|_|err(ErrorCode::InvalidIntent,"retained profile manifest unavailable"))?.take(1024*1024+1).read_to_end(&mut manifest).map_err(|_|err(ErrorCode::InvalidIntent,"retained profile manifest read failed"))?;
            if manifest.len()>1024*1024||hash(&manifest)!=manifest_sha{return Err(err(ErrorCode::Stale,"retained profile manifest pin differs"));}
            let h=profile::load_profile_storey_head(draft,previous,attempt,recovered,&manifest,manifest_sha,previous_profile_edits)?;
            let controls=profile::profile_storey_agent_controls(&h)?;
            if controls["admitted"]!=true{return Ok(json!({"state":"need_user_choice","reason":"no eligible existing floor pair and continuous solid core in the selected profiled definition"}));}
            let mut frame=json!({
                "schema":"tomoai.profile-storey-core-revision-turn/1",
                "goal":prompt,"current_selection_options":profile_storey_public_controls(&controls)?,
                "guidance":"Select one offered representative floor pair and its continuous solid core. Choose only positive integer-mm clear shaft width (X) and depth (Y), strictly smaller than that core size. The host centers the shaft and spans its exact full original Z; do not supply origin, coordinates or height. Optional signed center_x_mm/center_y_mm offsets are measured from the core midpoint; omit for centered. Choose portal side (negative_x, positive_x, negative_y or positive_y), clear width and height. For +/-Y side, width fits shaft X width; for +/-X side, width fits shaft Y depth. Height must be strictly below the offered portal_height_exclusive_max_mm. Portal is centered on shaft face by default; optional center_mm is measured along the perpendicular axis from core minimum. Omit if no deliberate offset. Host computes actual portal position, depth, floor top and positive header, applies native profile mapping, and constructs connected deck and core walls. No origin, endpoints, height of shaft, individual boxes or authorization flag in the decision. Preserve all other parts/facades/Groups. This authorized isolated operation is an adjustable concept, not measured interior, circulation or structural certification.",
                "reply_contract":{"type":"storey_core_revision","prototype":"offered prototype","instance":"offered instance","floor_parts":["offered floor part A","offered floor part B"],"core_part":"offered core part","shaft":{"width_mm":125,"depth_mm":125},"portal":{"side":"negative_y","width_mm":125,"height_mm":125}},
                "alternative":{"type":"stop","reason":"ambiguous_or_unsupported"}
            });
            let deadline=Instant::now()+self.config.timeout;
            let (choice,raw)=loop {
                let packet=serde_json::to_vec(&frame).map_err(|_|err(ErrorCode::InvalidIntent,"profile storey model frame"))?;
                if packet.len()>MAX_FRAME{return Err(err(ErrorCode::LimitExceeded,"profile storey frame too large"));}
                let round=proposal_reviews.len()+1;
                let decision=self.infer(&packet,deadline,32768)?;
                if self.cancel.is_cancelled()||Instant::now()>=deadline||self.receipts.len()!=round||self.receipts[round-1]["state"]!="valid_reply"{return Err(err(ErrorCode::WriteNotAuthorized,"profile storey decision unavailable or cancelled"));}
                let choice=strict_json_bounded(&decision,32768).map_err(|_|err(ErrorCode::InvalidIntent,"strict profile storey JSON decision required"))?;
                if choice==json!({"type":"stop","reason":"ambiguous_or_unsupported"}){return Ok(json!({"state":"need_user_choice"}));}
                let safe=safe_profile_choice(&choice,&controls);
                match profile::bind_profile_storey_choice(choice.clone(),&h) {
                    Ok(raw)=>{
                        proposal_reviews.push(json!({"round":round,"state":"locally_admitted","selected_control":safe,"decision_sha256":hash(&decision),"native_started":false}));
                        break (choice,raw)
                    }
                    Err(fault)=>{
                        // Binding/preparation is pure. A single corrective decision
                        // may use the actual validation error, never a native retry.
                        let correction=round==1&&fault.code==ErrorCode::InvalidIntent&&safe["type"]=="storey_core_revision"&&!out.exists()&&!self.cancel.is_cancelled()&&Instant::now()<deadline;
                        proposal_reviews.push(json!({"round":round,"state":"local_validation_refused","selected_control":safe,"decision_sha256":hash(&decision),"fault":fault,"native_started":false,"correction_offered":correction}));
                        if !correction{return Err(fault);}
                        frame["correction_feedback"]=json!({"state":"previous_choice_not_applied","selected_control":safe,"fault":fault,"instruction":"Correct this preflight choice once using only semantic shaft width/depth and portal side/width/height (optional offsets). Do not send any origin, endpoint, shaft height or authorization field. No geometry has been created; if uncertain, stop."});
                    }
                }
            };
            if self.cancel.is_cancelled()||Instant::now()>=deadline||out.exists(){return Err(err(ErrorCode::WriteNotAuthorized,"profile storey cancelled or output unavailable before native edit"));}
            let result=profile::run_profile_storey_verified(&raw,&h,native,pin,out,true)?;
            Ok(json!({"state":"verified_native_refinement","selected_control":choice,"native_successor":result}))
        })().unwrap_or_else(|e|json!({"state":"refinement_refused_or_failed","fault":e}));
        let valid = self.receipts.iter().any(|r| r["state"] == "valid_reply");
        json!({"schema":"tomoai.compatible-component-split-run/1","mode":if valid&&self.config.provider.is_local(){"loopback_response"}else if valid{"live_llm"}else if self.receipts.is_empty(){"local_only"}else{"provider_attempt_unverified"},"provider":self.config.provider.name(),"outcome":local,"provider_boundary_attempts":self.receipts.len(),"provider_http_receipts":self.receipts,"proposal_reviews":proposal_reviews,"total_reported_tokens":self.receipts.iter().any(|r|r["reported_usage"].is_object()).then_some(self.total_tokens),"actual_remote_model_calls":if self.config.provider.is_local()||self.receipts.is_empty(){json!(0)}else{Value::Null},"provider_streams_complete":!self.receipts.is_empty()&&self.receipts.iter().all(|r|r["state"]=="valid_reply"),"token_usage_complete":!self.receipts.is_empty()&&self.receipts.iter().all(|r|r["state"]=="valid_reply"&&r["usage_complete"]==true),"actual_native_document_edited":local["state"]=="verified_native_refinement","actual_geometry_generated":if local["state"]=="verified_native_refinement"{json!(true)}else if out.exists(){Value::Null}else{json!(false)},"isolated_partial_artifacts_may_exist":local["state"]!="verified_native_refinement"&&out.exists(),"project_write_authorized":false,"automatic_replay_authorized":false})
    }
}
