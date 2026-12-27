//! Source-only architectural draft from an actual native DWG presentation.
//! Reuses the ordinary editable component compiler and compatible provider loop.
use super::*;
use crate::{
    local_cad_region::{spatial_tiles, CadRegionSession},
    reference_runner::digest_file,
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
};
fn bad(s: &str) -> crate::types::Fault {
    err(ErrorCode::InvalidIntent, s)
}
fn retain(path: &Path, v: &Value) -> Result<()> {
    let raw = serde_json::to_vec(v).map_err(|_| bad("CAD architecture receipt encoding"))?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(&raw))
        .map_err(|_| bad("CAD architecture receipt publication"))
}
fn copy_retained_source(path: &Path, pin: &str, fresh: &Path, cap: usize) -> Result<()> {
    let raw = crate::public_source_acquisition::bounded_file(path, cap)?;
    if hash(&raw) != pin {
        return Err(err(ErrorCode::Stale, "retained source artifact changed"));
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(fresh)
        .and_then(|mut f| f.write_all(&raw).and_then(|_| f.sync_all()))
        .map_err(|_| bad("continued source artifact publication"))
}
fn transport_image(path: PathBuf, native_pin: &str) -> Result<(PathBuf, String, Value)> {
    let raw = crate::public_source_acquisition::bounded_file(&path, 4 * 1024 * 1024)?;
    if hash(&raw) != native_pin {
        return Err(err(
            ErrorCode::Stale,
            "native drawing projection bytes changed",
        ));
    }
    let (w, h, rgb) = crate::reference_input::decode(&raw)?;
    let original_bytes = raw.len();
    let pixel_sha = hash(&rgb);
    let (compact, changed) = super::vision::cold_review::compact_rgb_png(raw, w, h, &rgb)?;
    let pin = hash(&compact);
    let compact_bytes = compact.len();
    let transport = if changed {
        let p = path.with_extension("transport.png");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
            .and_then(|mut f| f.write_all(&compact))
            .map_err(|_| bad("lossless CAD transport image publication"))?;
        p
    } else {
        path
    };
    Ok((
        transport,
        pin,
        json!({"native_png_sha256":native_pin,"native_png_bytes":original_bytes,"transport_png_bytes":compact_bytes,"decoded_rgb_sha256":pixel_sha,"losslessly_reencoded":changed,"pixel_dimensions":[w,h]}),
    ))
}
fn image_observation(index: usize, sha: &str, r: &Value, transport: Value) -> Value {
    json!({"image_index":index,"sha256":sha,"kind":if index==1{"source_overview"}else{"source_spatial_zoom"},"region_xy":r["region_xy"],"pixel_mapping":r["pixel_mapping"],"width":r["width"],"height":r["height"],"text_glyphs_rendered":r["presentation"]["text_glyphs_rendered"],"navigation_regions":crate::local_cad_region::navigation_index(r),"transport":transport})
}
impl CompatibleHost {
    /// Bind an explicit host-selected local reference set. No provider or source
    /// query occurs here; model requests can name only actual sheet IDs.
    pub fn enable_local_dwg_reference_set(
        &mut self,
        root: &Path,
        manifest_sha: &str,
        source_sha: &str,
        native_sha: &str,
    ) -> Result<()> {
        if self.run_started
            || !self.receipts.is_empty()
            || self.local_reference_images.is_some()
            || self.pending_dwg_reference_set.is_some()
            || self.prepare_dwg_reference_set_budget.is_some()
        {
            return Err(bad(
                "bind one reference set before the actual drawing agent run",
            ));
        }
        self.pending_dwg_reference_set =
            Some(crate::cad_reference_set_reader::BoundReferenceSet::load(
                root,
                manifest_sha,
                source_sha,
                native_sha,
            )?);
        Ok(())
    }

    /// Operator-selected local reference preparation before the ordinary DWG
    /// agent. This is the same standalone native reference-set stage, not a
    /// pre-populated manifest or a provider call. Partial/unknown results stay
    /// usable and ordinary ROI queries remain available.
    pub fn enable_prepare_dwg_reference_set(&mut self, max_wall_time_seconds: u64) -> Result<()> {
        if self.run_started
            || !self.receipts.is_empty()
            || self.local_reference_images.is_some()
            || self.pending_dwg_reference_set.is_some()
            || self.prepare_dwg_reference_set_budget.is_some()
            || max_wall_time_seconds == 0
        {
            return Err(bad(
                "positive host reference preparation budget before one drawing run required",
            ));
        }
        self.prepare_dwg_reference_set_budget = Some(max_wall_time_seconds);
        Ok(())
    }
    pub(super) fn admit_pending_cad_query_image(&mut self) -> Result<()> {
        if let Some((path, pin, mut meta)) = self.mcp.take_cad_region_image() {
            let native_path = path.clone();
            let (transport, transport_pin, proof) = transport_image(path, &pin)?;
            meta["transport"] = proof;
            meta["transport_sha256"] = json!(transport_pin);
            self.local_reference_images
                .as_mut()
                .ok_or_else(|| bad("CAD query image grant absent"))?
                .bind_cad_query_image(&transport, &transport_pin, meta.clone())?;
            // Local paths are retained only by the owning host; no prompt/tool
            // can supply them. A valid provider receipt must also match before
            // a later selected source view is eligible.
            self.cad_retained_visuals.push(json!({"native_path":native_path,"native_png_sha256":pin,"transport_path":transport,"transport_sha256":transport_pin,"metadata":meta}));
        }
        Ok(())
    }
    pub(crate) fn bind_dual_cad_context(&mut self, context: Value) -> Result<()> {
        self.local_reference_images
            .as_mut()
            .ok_or_else(|| bad("CAD review source grant absent"))?
            .bind_cad_drawing(context)
    }
    pub(crate) fn recheck_dual_cad_source(&self) -> Result<()> {
        self.mcp.recheck_local_cad_region()
    }
    /// Shared actual source intake for Quick and independently supervised DWG.
    pub(crate) fn prepare_local_dwg_architecture(
        &mut self,
        prompt: &str,
        drawing: &Path,
        drawing_sha256: &str,
        explicit_units: Option<&str>,
        native: &Path,
        native_sha256: &str,
        out: &Path,
        allow_derived_text: bool,
        allow_derived_image_vision: bool,
        allow_isolated_draft: bool,
    ) -> Result<(Value, Vec<(PathBuf, String)>)> {
        if self.run_started
            || !self.receipts.is_empty()
            || self.research_requested
            || self.local_reference_images.is_some()
            || self.cancel.is_cancelled()
            || crate::goal_planner::strict_offline(prompt)
            || !self.allow_text
            || !self.config.credential_ready()
            || !allow_derived_text
            || !allow_derived_image_vision
            || !allow_isolated_draft
            || !out.is_absolute()
            || out.exists()
        {
            return Err(err(ErrorCode::WriteNotAuthorized,"explicit local CAD derived-data and image grants, selected provider and fresh isolated draft required"));
        }
        if crate::local_cad_source::digest_local_drawing_source(
            drawing,
            crate::local_cad_source::MAX_LOCAL_DWG_SOURCE_BYTES,
        )? != drawing_sha256
            || digest_file(native, 256 * 1024 * 1024)? != native_sha256
        {
            return Err(err(
                ErrorCode::Stale,
                "drawing or native carrier pin differs",
            ));
        }
        fs::create_dir(out)
            .map_err(|_| bad("new isolated drawing architecture directory required"))?;
        self.enable_turn_progress(&out.join("turn-progress"), prompt)?;
        let mut reference_preparation = Value::Null;
        if let Some(budget) = self.prepare_dwg_reference_set_budget.take() {
            let set_dir = out.join("reference-set");
            match crate::dwg_reference_set::build_dwg_reference_set_with_budget(
                drawing,
                drawing_sha256,
                native,
                native_sha256,
                &set_dir,
                explicit_units,
                budget,
            ) {
                Ok(m) => {
                    let raw = crate::public_source_acquisition::bounded_file(
                        &set_dir.join("reference-set.json"),
                        8 * 1024 * 1024,
                    )?;
                    let manifest_sha = hash(&raw);
                    match crate::cad_reference_set_reader::BoundReferenceSet::load(
                        &set_dir,
                        &manifest_sha,
                        drawing_sha256,
                        native_sha256,
                    ) {
                        Ok(set) => {
                            self.pending_dwg_reference_set = Some(set);
                            reference_preparation = json!({"state":"actual_local_reference_set_prepared","manifest_sha256":manifest_sha,"candidate_count":m["sheets"].as_array().map_or(0,Vec::len),"unprocessed_navigation_candidate_count":m["unprocessed_navigation_candidates"].as_array().map_or(0,Vec::len),"provider_calls":0,"geometry_written":false,"measurement_verified":false});
                        }
                        Err(e) => {
                            reference_preparation = json!({"state":"reference_set_unavailable","fault":e,"provider_calls":0,"geometry_written":false});
                        }
                    }
                }
                Err(e) => {
                    reference_preparation = json!({"state":"reference_set_unavailable","fault":e,"provider_calls":0,"geometry_written":false});
                }
            }
        }
        let mut session = CadRegionSession::new(
            drawing,
            drawing_sha256,
            native,
            native_sha256,
            &out.join("projections"),
            explicit_units,
        )?;
        session.set_context_page_budget(self.config.max_context_bytes);
        if let Some(set) = self.pending_dwg_reference_set.take() {
            session.bind_reference_set(set)?;
        }
        let (image, pin, overview, reused_overview) = match session.reuse_reference_overview()? {
            Some((p, pin, r, evidence)) => (p, pin, r, Some(evidence)),
            None => {
                let (p, pin, r) = session.project("overview", None)?;
                (p, pin, r, None)
            }
        };
        let (image, pin, transport) = transport_image(image, &pin)?;
        let mut images = vec![(image, pin.clone())];
        let mut evidence = vec![image_observation(1, &pin, &overview, transport)];
        if let Some(proof) = &reused_overview {
            evidence[0]["reference_set"] = proof.clone();
        }
        let mut navigation = overview["presentation"]["navigation_regions"]["regions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if navigation.is_empty() {
            navigation = overview["navigation_regions"]["regions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
        }
        navigation.sort_by_key(|r| std::cmp::Reverse(r["ink_pixels"].as_u64().unwrap_or(0)));
        let mut focus: Vec<[f64; 4]> = navigation
            .iter()
            .take(4)
            .filter_map(|r| serde_json::from_value(r["region_xy"].clone()).ok())
            .collect();
        if reused_overview.is_some() {
            focus.clear();
        } else if focus.is_empty() {
            focus = spatial_tiles(&overview["region_xy"])?;
        }
        for (i, tile) in focus.into_iter().enumerate() {
            if self.cancel.is_cancelled() {
                return Err(err(
                    ErrorCode::WriteNotAuthorized,
                    "cancelled during local source projection",
                ));
            }
            let (image, pin, r) = session.project(&format!("zoom-{i}"), Some(tile))?;
            let (image, pin, transport) = transport_image(image, &pin)?;
            if images.iter().any(|(_, old)| old == &pin) {
                continue;
            }
            evidence.push(image_observation(images.len() + 1, &pin, &r, transport));
            images.push((image, pin));
        }
        let mut layers = overview["layers"].as_array().cloned().unwrap_or_default();
        layers.sort_by_key(|r| std::cmp::Reverse(r["admitted_rows"].as_u64().unwrap_or(0)));
        let layer_count = layers.len();
        let layers=layers.into_iter().take(32).map(|r|json!({"name":r["name"],"total_rows":r["total_rows"],"admitted_rows":r["admitted_rows"],"bounds_xy":r["bounds_xy"]})).collect::<Vec<_>>();
        let mut context = json!({"schema":"tomoai.local-cad-drawing-context/1","source_sha256":drawing_sha256,"source_version":overview["source_version"],"source_units":overview["source_units"],"resolved_units":overview["resolved_units"],"operator_unit_assumption":explicit_units,"coordinates":"raw_source_units_world_xy","source_bounds_xy":overview["source_bounds_xy"],"presentation_bounds_xy":overview["region_xy"],"total_rows":overview["total_rows"],"admitted_exact_rows":overview["admitted_rows"],"omitted_exact_rows":overview["omitted_source_rows"],"block_definition_count":overview["block_definition_count"],"block_content_entity_count":overview["block_content_entity_count"],"presentation":overview["presentation"],"navigation_regions":navigation,"layers_overview_count":layer_count,"layers_overview":layers,"images":evidence,"images_are_actual_native_source_presentation":true,"display_mesh_is_source_visual_only":true,"source_drawing_complete":false,"measurement_verified":false,"model_scale_assumption_required":overview["resolved_units"].is_null() || overview["source_units"]=="Unitless"});
        if let Some(binding) = session.reference_set_summary() {
            context["reference_set"] = binding;
        }
        if !reference_preparation.is_null() {
            context["reference_set_preparation"] = reference_preparation;
        }
        retain(&out.join("source-observation.json"), &context)?;
        self.enable_local_reference_images(prompt, &images)?;
        self.local_reference_images
            .as_mut()
            .expect("accepted drawing images")
            .bind_cad_drawing(context.clone())?;
        self.mcp = crate::mcp::LocalAgentMcp::with_local_cad_region(session);
        self.config.stop_after_unreported_usage = true;
        Ok((context, images))
    }
    /// Reuse only the original exact source presentation retained by this
    /// task's isolated schedule. A new actual query session permits fresh
    /// level-specific regional geometry/text without rerendering five images.
    pub(crate) fn bind_cached_dwg_architecture(
        &mut self,
        prompt: &str,
        drawing: &Path,
        drawing_sha: &str,
        units: Option<&str>,
        native: &Path,
        native_sha: &str,
        out: &Path,
        context: Value,
        images: &[(PathBuf, String)],
        overview_path: &Path,
        overview_sha: &str,
    ) -> Result<Value> {
        let started = std::time::Instant::now();
        if self.run_started
            || !self.receipts.is_empty()
            || self.research_requested
            || self.local_reference_images.is_some()
            || self.cancel.is_cancelled()
            || crate::goal_planner::strict_offline(prompt)
            || !self.allow_text
            || !self.config.credential_ready()
            || !out.is_absolute()
            || out.exists()
            || !overview_path.is_absolute()
            || context["source_sha256"] != drawing_sha
        {
            return Err(bad("trusted unchanged local drawing cache scope required"));
        }
        let observed = context["images"]
            .as_array()
            .ok_or_else(|| bad("cached source image observations absent"))?;
        if observed.len() != images.len()
            || images.is_empty()
            || observed
                .iter()
                .zip(images)
                .any(|(row, (_, pin))| row["sha256"] != *pin)
        {
            return Err(bad("cached original image order or pins differ"));
        }
        let raw = crate::public_source_acquisition::bounded_file(overview_path, 8 * 1024 * 1024)?;
        if hash(&raw) != overview_sha {
            return Err(bad("cached native overview receipt pin differs"));
        }
        let overview: Value =
            serde_json::from_slice(&raw).map_err(|_| bad("cached native overview JSON"))?;
        fs::create_dir(out)
            .map_err(|_| bad("new isolated cached drawing query directory required"))?;
        let mut session = CadRegionSession::new(
            drawing,
            drawing_sha,
            native,
            native_sha,
            &out.join("projections"),
            units,
        )?;
        session.set_context_page_budget(self.config.max_context_bytes);
        session.seed_cached_overview(&overview, &context)?;
        if let Some(set) = self.pending_dwg_reference_set.take() {
            if context["reference_set"].is_object() && context["reference_set"] != set.summary() {
                return Err(bad("cached reference set binding differs"));
            }
            session.bind_reference_set(set)?;
        }
        self.enable_turn_progress(&out.join("turn-progress"), prompt)?;
        self.enable_local_reference_images(prompt, images)?;
        self.local_reference_images
            .as_mut()
            .expect("accepted cached original images")
            .bind_cad_drawing(context.clone())?;
        self.mcp = crate::mcp::LocalAgentMcp::with_local_cad_region(session);
        self.config.stop_after_unreported_usage = true;
        retain(&out.join("source-observation.json"), &context)?;
        let cache = json!({"schema":"tomoai.local-cad-source-presentation-reuse/1","source_sha256":drawing_sha,"native_cli_sha256":native_sha,"overview_receipt_sha256":overview_sha,"image_sha256":images.iter().map(|(_,s)|s).collect::<Vec<_>>(),"reused_initial_image_count":images.len(),"initial_native_projection_calls":0,"fresh_native_regional_query_session":true,"selected_visual_scope":context["selected_visual_scope"],"preparation_elapsed_ms":started.elapsed().as_millis(),"source_unchanged":true,"measurement_verified":false,"project_write_authorized":false});
        retain(&out.join("source-cache-binding.json"), &cache)?;
        Ok(cache)
    }
    pub(crate) fn validated_dwg_visuals(&self, report: &Value, drawing_sha256: &str) -> Vec<Value> {
        self.cad_retained_visuals
            .iter()
            .filter_map(|v| {
                if v["validated_prior_source_visual"] == true
                    && v["source_sha256"] == drawing_sha256
                    && v["provider_request_sha256"].is_string()
                {
                    return Some(v.clone());
                }
                let actual = report["provider_http_receipts"]
                    .as_array()?
                    .iter()
                    .find(|r| {
                        r["state"] == "valid_reply"
                            && r["cad_query_image"]["native_png_sha256"] == v["native_png_sha256"]
                            && r["cad_query_image"]["transport_sha256"] == v["transport_sha256"]
                            && r["cad_query_image"]["region_xy"] == v["metadata"]["region_xy"]
                    })?;
                let mut row = v.clone();
                row["provider_request_sha256"] = actual["request_sha256"].clone();
                row["source_sha256"] = json!(drawing_sha256);
                Some(row)
            })
            .collect::<Vec<_>>()
    }
    /// Explicit source-only architectural reference review. The selected local
    /// DWG is prepared by the same real native reference-set stage and ordinary
    /// read-only CAD MCP. No model/native draft or project-write authority.
    pub fn run_local_dwg_reference_review(
        &mut self,
        prompt: &str,
        drawing: &Path,
        drawing_sha256: &str,
        explicit_units: Option<&str>,
        native: &Path,
        native_sha256: &str,
        out: &Path,
        allow_derived_text: bool,
        allow_derived_image_vision: bool,
        reference_prepare_seconds: u64,
    ) -> Value {
        let started = Instant::now();
        let total = self
            .config
            .task_time_budget_seconds
            .unwrap_or_else(|| self.deadline_seconds(false));
        let result = (|| -> Result<Value> {
            if reference_prepare_seconds == 0 || total == 0 {
                return Err(bad("positive source review wall budget required"));
            }
            let retained_reference_set = self.pending_dwg_reference_set.is_some();
            if !retained_reference_set {
                self.enable_prepare_dwg_reference_set(reference_prepare_seconds.min(total))?;
            }
            let (context, images) = self.prepare_local_dwg_architecture(
                prompt,
                drawing,
                drawing_sha256,
                explicit_units,
                native,
                native_sha256,
                out,
                allow_derived_text,
                allow_derived_image_vision,
                true,
            )?;
            let source_elapsed = started.elapsed();
            let remaining = total.saturating_sub(
                source_elapsed
                    .as_secs()
                    .saturating_add(u64::from(source_elapsed.subsec_nanos() != 0)),
            );
            self.progressive_level_schedule = true;
            self.source_reference_review_only = true;
            self.config.stop_after_unreported_usage = true;
            let report = if self.cancel.is_cancelled() || remaining == 0 {
                json!({"mode":"local_source_preparation_only","outcome":{"state":if self.cancel.is_cancelled(){"cancelled_before_provider"}else{"source_time_budget_exhausted"}},"provider_boundary_attempts":0,"actual_remote_model_calls":0,"total_reported_tokens":0,"actual_geometry_generated":false})
            } else {
                self.config.task_time_budget_seconds = Some(remaining);
                self.run(prompt)
            };
            self.mcp.recheck_local_cad_region()?;
            let query_images = self.validated_dwg_visuals(&report, drawing_sha256);
            let mut review = if report["outcome"]["state"] == "source_reference_review" {
                report["outcome"]["receipt"].clone()
            } else {
                Value::Null
            };
            if let Some(views) = review.get_mut("views").and_then(Value::as_array_mut) {
                let mut delivered = std::collections::BTreeSet::new();
                let mut delivered_sheet_ids = std::collections::BTreeSet::new();
                let overview_id = context["reference_set"]["overview_sheet_id"].as_str();
                for view in views {
                    let received = view["visual_native_png_sha256"].is_string()
                        && query_images.iter().any(|v| {
                            v["native_png_sha256"] == view["visual_native_png_sha256"]
                                && v["metadata"]["region_xy"] == view["raw_region_xy"]
                        });
                    view["visual_provider_delivery_verified"] = json!(received);
                    view["role_candidate_basis"] = json!(if received {
                        "actual_source_crop_delivered_to_provider"
                    } else if view["identity_bound"] == true {
                        "catalogue_or_source_metadata_only"
                    } else {
                        "unbound_unknown"
                    });
                    if received {
                        delivered.insert((
                            view["visual_native_png_sha256"].to_string(),
                            view["raw_region_xy"].to_string(),
                        ));
                        if let Some(id) = view["sheet_id"]
                            .as_str()
                            .filter(|id| Some(*id) != overview_id)
                        {
                            delivered_sheet_ids.insert(id.to_owned());
                        }
                    }
                }
                review["distinct_source_views_delivered_to_provider"] = json!(delivered.len());
                review["catalog_candidate_ids_with_delivered_visual"] =
                    json!(delivered_sheet_ids.len());
            }
            let manifest = if context["reference_set"]["manifest_sha256"].is_string() {
                json!({"manifest_path":if retained_reference_set {out.join("projections/reference-set.manifest.json")} else {out.join("reference-set/reference-set.json")},"manifest_sha256":context["reference_set"]["manifest_sha256"],"candidate_count":context["reference_set"]["candidate_count"],"source_sha256":drawing_sha256,"mode":if retained_reference_set{"retained_verified"}else{"fresh_local_preparation"}})
            } else {
                Value::Null
            };
            let result = json!({"schema":"tomoai.dwg-reference-review-agent/1","state":if review["identity_bound_view_rows"].as_u64().unwrap_or(0)>0{"reference_reviewed"}else{"reference_review_incomplete"},
                "source_observation":context,"reference_set":manifest,"reference_review":review,"local_source_images":images.iter().map(|(p,s)|json!({"path":p,"sha256":s})).collect::<Vec<_>>(),
                "local_query_images":query_images,"provider_report":report,"task_time_budget_seconds":total,"source_prepare_elapsed_ms":source_elapsed.as_millis(),
                "remaining_task_seconds_before_provider":remaining,"elapsed_ms":started.elapsed().as_millis(),"source_unchanged":true,
                "drawing_recognition_complete":false,"actual_geometry_generated":false,"measurement_verified":false,"project_write_authorized":false,"automatic_replay_authorized":false});
            retain(&out.join("reference-review-result.json"), &result)?;
            Ok(result)
        })();
        result.unwrap_or_else(|fault|json!({"schema":"tomoai.dwg-reference-review-agent/1","state":"reference_review_unavailable","fault":fault,"elapsed_ms":started.elapsed().as_millis(),"actual_geometry_generated":false,"project_write_authorized":false,"automatic_replay_authorized":false}))
    }
    /// Actual first phase of the progressive DWG workflow: source-bound level
    /// and anchor planning, with no native geometry write or automatic replay.
    pub fn run_local_dwg_level_schedule(
        &mut self,
        prompt: &str,
        drawing: &Path,
        drawing_sha256: &str,
        explicit_units: Option<&str>,
        native: &Path,
        native_sha256: &str,
        out: &Path,
        allow_derived_text: bool,
        allow_derived_image_vision: bool,
    ) -> Value {
        let result = (|| -> Result<Value> {
            let (context, images) = self.prepare_local_dwg_architecture(
                prompt,
                drawing,
                drawing_sha256,
                explicit_units,
                native,
                native_sha256,
                out,
                allow_derived_text,
                allow_derived_image_vision,
                true,
            )?;
            self.finish_local_dwg_level_schedule(
                prompt,
                drawing_sha256,
                out,
                context,
                images,
                out.join("projections/overview.json"),
                Value::Null,
            )
        })();
        result.unwrap_or_else(|e|json!({"schema":"tomoai.dwg-level-schedule-agent/1","state":"refused_or_failed","fault":e,"actual_geometry_generated":false,"project_write_authorized":false,"automatic_replay_authorized":false}))
    }
    fn finish_local_dwg_level_schedule(
        &mut self,
        prompt: &str,
        drawing_sha256: &str,
        out: &Path,
        context: Value,
        images: Vec<(PathBuf, String)>,
        overview_path: PathBuf,
        continuation_summary: Value,
    ) -> Result<Value> {
        self.progressive_level_schedule = true;
        let report = self.run(prompt);
        self.mcp.recheck_local_cad_region()?;
        let receipt = &report["outcome"]["receipt"];
        let schedule = if report["outcome"]["state"] == "architectural_level_schedule"
            && receipt["schema"] == "tomoai.architectural-level-schedule/1"
        {
            receipt.clone()
        } else {
            // The provider/deadline may stop after a reviewed partial schedule.
            // Retain that actual local receipt, but never upgrade it to ready.
            report["mcp_journal"]["architectural_level_schedule"].clone()
        };
        let query_images = self.validated_dwg_visuals(&report, drawing_sha256);
        let overview_sha = digest_file(&overview_path, 8 * 1024 * 1024)?;
        let result = json!({"schema":"tomoai.dwg-level-schedule-agent/1","state":if schedule.is_object(){if schedule["ready_for_progressive_floor_stages"]==true||schedule["concept_execution_ready"]==true||schedule["non_building_fallback_eligible"]==true{"architectural_level_schedule_reviewed"}else{"architectural_level_schedule_incomplete"}}else{"schedule_not_available"},"schedule_stop":{"state":report["outcome"]["state"],"reason":report["outcome"]["reason"],"fault":report["outcome"]["fault"]},"source_observation":context,"local_overview_receipt":{"path":overview_path,"sha256":overview_sha},"local_query_images":query_images,"local_source_images":images.iter().map(|(p,s)|json!({"path":p,"sha256":s})).collect::<Vec<_>>(),"level_schedule":schedule,"provider_report":report,"source_continuation":continuation_summary,"source_unchanged":true,"actual_geometry_generated":false,"project_write_authorized":false,"automatic_replay_authorized":false});
        retain(&out.join("level-schedule-result.json"), &result)?;
        Ok(result)
    }
    /// Continue only a host-validated completed source-only segment. Copy actual
    /// retained source pixels and receipts to the new owner directory; never
    /// re-render the old overview or make any of the earlier provider requests.
    pub(crate) fn run_local_dwg_level_schedule_continued(
        &mut self,
        prompt: &str,
        drawing: &Path,
        drawing_sha256: &str,
        explicit_units: Option<&str>,
        native: &Path,
        native_sha256: &str,
        out: &Path,
        resume: crate::source_schedule_resume::SourceScheduleResume,
    ) -> Value {
        let result = (|| -> Result<Value> {
            let cache = out
                .parent()
                .ok_or_else(|| bad("continued source owner directory"))?
                .join("retained-source");
            fs::create_dir(&cache).map_err(|_| bad("fresh continued source cache"))?;
            let mut context = resume.source_context.clone();
            let mut images = Vec::new();
            for (i, (old, pin)) in resume.images.iter().enumerate() {
                let target = cache.join(format!("initial-{:03}.png", i + 1));
                copy_retained_source(old, pin, &target, 4 * 1024 * 1024)?;
                images.push((target, pin.clone()));
            }
            let overview = cache.join("overview.json");
            copy_retained_source(
                &resume.overview_path,
                &resume.overview_sha256,
                &overview,
                8 * 1024 * 1024,
            )?;
            let mut carried = Vec::new();
            for (i, old) in resume.query_images.iter().enumerate() {
                let mut v = old.clone();
                for (path_key, pin_key, leaf) in [
                    ("native_path", "native_png_sha256", "native"),
                    ("transport_path", "transport_sha256", "transport"),
                ] {
                    let path = PathBuf::from(
                        old[path_key]
                            .as_str()
                            .ok_or_else(|| bad("continued image path"))?,
                    );
                    let pin = old[pin_key]
                        .as_str()
                        .ok_or_else(|| bad("continued image pin"))?;
                    let target = cache.join(format!("regional-{:03}-{leaf}.png", i + 1));
                    copy_retained_source(&path, pin, &target, 4 * 1024 * 1024)?;
                    v[path_key] = json!(target);
                }
                v["validated_prior_source_visual"] = json!(true);
                carried.push(v);
            }
            // Keep the original initial image indices stable. Carry an actual
            // prior regional crop into the first new request when available.
            if let Some(view) = carried.last().filter(|_| images.len() < 6) {
                let pin = view["transport_sha256"]
                    .as_str()
                    .ok_or_else(|| bad("continued transport pin"))?
                    .to_owned();
                if !images.iter().any(|(_, h)| h == &pin) {
                    let path = PathBuf::from(
                        view["transport_path"]
                            .as_str()
                            .ok_or_else(|| bad("continued transport path"))?,
                    );
                    let mut row = view["metadata"].clone();
                    row["image_index"] = json!(images.len() + 1);
                    row["sha256"] = json!(pin);
                    row["kind"] = json!("source_regional_visual_zoom");
                    row["native_png_sha256"] = view["native_png_sha256"].clone();
                    row["transport_sha256"] = view["transport_sha256"].clone();
                    row["source_sha256"] = json!(drawing_sha256);
                    row["source_view_role_verified"] = json!(false);
                    context["images"]
                        .as_array_mut()
                        .ok_or_else(|| bad("continued source image metadata"))?
                        .push(row);
                    images.push((path, pin));
                }
            }
            self.bind_cached_dwg_architecture(
                prompt,
                drawing,
                drawing_sha256,
                explicit_units,
                native,
                native_sha256,
                out,
                context.clone(),
                &images,
                &overview,
                &resume.overview_sha256,
            )?;
            self.mcp
                .restore_cad_source_curve_receipts(&resume.observations)?;
            self.cad_retained_visuals.extend(carried);
            let summary = json!({"schema":"tomoai.source-schedule-continued/1","prior_complete_sha256":resume.prior_complete_sha256,"prior_schedule_sha256":resume.prior_schedule_sha256,"prior_contract_sha256":resume.prior_contract_sha256,"prior_reported_tokens":resume.consumed_tokens,"prior_elapsed_ms":resume.elapsed_ms,"prior_provider_attempts":resume.prior_provider_attempts,"retained_cad_observations":resume.observations.len(),"retained_query_images":resume.query_images.len(),"original_source_projection_replayed":false,"automatic_replay_authorized":false});
            self.source_schedule_resume_seed = Some(crate::agent_loop::SourceScheduleResumeSeed {
                observations: resume.observations,
                cad_request_sha256: resume.cad_request_sha256,
                last_partial_schedule: resume.last_partial_schedule,
                max_rpc_id: resume.max_rpc_id,
                consumed_tokens: resume.consumed_tokens,
                provider_attempts: resume.prior_provider_attempts,
                prior_complete_sha256: resume.prior_complete_sha256,
            });
            self.finish_local_dwg_level_schedule(
                prompt,
                drawing_sha256,
                out,
                context,
                images,
                overview,
                summary,
            )
        })();
        result.unwrap_or_else(|e|json!({"schema":"tomoai.dwg-level-schedule-agent/1","state":"refused_or_failed","fault":e,"actual_geometry_generated":false,"project_write_authorized":false,"automatic_replay_authorized":false}))
    }
    /// Explicit local drawing derived-data and image grants, plus a fresh isolated
    /// draft. The original drawing and executable stay in the owning host.
    pub fn run_local_dwg_architecture_agent(
        &mut self,
        prompt: &str,
        drawing: &Path,
        drawing_sha256: &str,
        explicit_units: Option<&str>,
        native: &Path,
        native_sha256: &str,
        out: &Path,
        allow_derived_text: bool,
        allow_derived_image_vision: bool,
        allow_isolated_draft: bool,
    ) -> Value {
        let run = (|| -> Result<Value> {
            let (context, _) = self.prepare_local_dwg_architecture(
                prompt,
                drawing,
                drawing_sha256,
                explicit_units,
                native,
                native_sha256,
                out,
                allow_derived_text,
                allow_derived_image_vision,
                allow_isolated_draft,
            )?;
            let report = self.run_isolated(prompt, native, native_sha256, &out.join("draft"));
            // Source identity includes exact local native projection and region receipts,
            // not a claim that incomplete design drawings are an as-built model.
            self.mcp.recheck_local_cad_region()?;
            let verified = report["actual_geometry_generated"] == true
                && report["native_draft"]["state"] == "isolated_native_document_verified";
            let result = json!({"schema":"tomoai.dwg-architecture-agent/1","state":if verified{"isolated_native_architectural_concept"}else{"draft_not_verified"},"source_observation":context,"native_report":report,"source_unchanged":true,"actual_geometry_generated":verified,"source_drawing_complete":false,"survey_verified":false,"project_write_authorized":false,"automatic_replay_authorized":false});
            retain(&out.join("architecture-result.json"), &result)?;
            Ok(result)
        })();
        run.unwrap_or_else(|e|json!({"schema":"tomoai.dwg-architecture-agent/1","state":"refused_or_failed","fault":e,"actual_geometry_generated":false,"provider_boundary_attempts":self.receipts.len(),"project_write_authorized":false,"automatic_replay_authorized":false}))
    }
}
