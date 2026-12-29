//! Explicit local reference-image planning. No discovery, path sent to the model,
//! public-source claims, image-derived measurement or automatic provider replay.
use super::*;

const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_IMAGES: usize = 6;
struct Image {
    media: &'static str,
    raw: Vec<u8>,
}
pub(super) struct LocalImages {
    images: Vec<Image>,
    receipt: Value,
    comparison: Option<Vec<u8>>,
    cad_query_image: Option<(Image, Value)>,
}
pub(super) fn decode_png(raw: &[u8]) -> Result<(usize, usize, Vec<u8>, &'static str)> {
    let bad = || {
        err(
            ErrorCode::InvalidIntent,
            "complete static bounded RGB/RGBA PNG required",
        )
    };
    let decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(raw),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    let mut r = decoder.read_info().map_err(|_| bad())?;
    let info = r.info();
    let (w, h) = (info.width as usize, info.height as usize);
    let (channels, format) = match info.color_type {
        png::ColorType::Rgb => (3, "rgb8"),
        png::ColorType::Rgba => (4, "rgba8"),
        _ => return Err(bad()),
    };
    if w == 0
        || h == 0
        || w > 4096
        || h > 4096
        || w * h > 8_000_000
        || info.bit_depth != png::BitDepth::Eight
        || info.animation_control.is_some()
        || info.trns.is_some()
    {
        return Err(bad());
    }
    let n = w * h * channels;
    if r.output_buffer_size() != Some(n) {
        return Err(bad());
    }
    let mut pixels = vec![0; n];
    if r.next_frame(&mut pixels).map_err(|_| bad())?.buffer_size() != n {
        return Err(bad());
    }
    r.finish().map_err(|_| bad())?;
    Ok((w, h, pixels, format))
}
impl LocalImages {
    pub(super) fn load(prompt: &str, files: &[(PathBuf, String)]) -> Result<Self> {
        if files.is_empty() || files.len() > MAX_IMAGES {
            return Err(err(
                ErrorCode::InvalidIntent,
                "one to six explicitly selected local reference images required",
            ));
        }
        let mut images = Vec::new();
        let mut rows = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (index, (path, pin)) in files.iter().enumerate() {
            if !path.is_absolute() || !pin_valid(pin) || !seen.insert(pin.clone()) {
                return Err(err(
                    ErrorCode::InvalidIntent,
                    "distinct absolute pinned local image files required",
                ));
            }
            let raw = crate::public_source_acquisition::bounded_file(path, MAX_IMAGE_BYTES)?;
            if hash(&raw) != *pin {
                return Err(err(ErrorCode::Stale, "selected local image pin mismatch"));
            }
            let (media, (w, h, pixels, format)) = if raw.starts_with(b"\x89PNG\r\n\x1a\n") {
                ("image/png", decode_png(&raw)?)
            } else if raw.starts_with(&[0xff, 0xd8]) {
                let (w, h, pixels) = crate::reference_image_roi::decoded_jpeg(&raw)?;
                ("image/jpeg", (w, h, pixels, "rgb8"))
            } else {
                return Err(err(
                    ErrorCode::Unsupported,
                    "local reference must be a supported complete PNG or JPEG",
                ));
            };
            rows.push(json!({"image_index":index+1,"encoded_sha256":pin,"decoded_pixel_sha256":hash(&pixels),"decoded_pixel_format":format,"dimensions_px":[w,h],"media_type":media,"encoded_bytes":raw.len()}));
            images.push(Image { media, raw });
        }
        Ok(Self {
            images,
            comparison: None,
            cad_query_image: None,
            receipt: json!({"schema":"tomoai.local-reference-images/1","state":"local_image_reference_concept","original_prompt_sha256":hash(prompt.as_bytes()),"run_sha256":hash(prompt.as_bytes()),"host_epoch":1,"images":rows,"image_count":files.len(),"only_supplied_images":true,"public_research_authorized":false,"identity_verified":false,"measurement_verified":false,"visual_likeness_verified":false,"project_write_authorized":false}),
        })
    }
    fn bind_comparison(&mut self, run: &Path, pin: &str) -> Result<()> {
        let bad = || {
            err(
                ErrorCode::Stale,
                "prior local-image run comparison identity differs",
            )
        };
        if self.comparison.is_some() || !run.is_absolute() || !pin_valid(pin) {
            return Err(bad());
        }
        let read = |relative: &str, cap: usize| {
            crate::public_source_acquisition::bounded_file(&run.join(relative), cap)
        };
        let raw = read("receipt.json", 4 * 1024 * 1024)?;
        if hash(&raw) != pin {
            return Err(bad());
        }
        let r: Value =
            crate::request::strict_json_bounded(&raw, 4 * 1024 * 1024).map_err(|_| bad())?;
        let draft = &r["native_draft"];
        let binding = &draft["binding"];
        let preview = &r["native_preview"]["receipt"];
        if r["actual_geometry_generated"] != true
            || draft["state"] != "isolated_native_document_verified"
            || r["native_preview"]["state"] != "captured"
            || r["native_preview"]["completion_verified"] != true
            || binding["source_evidence"]["state"] != "local_image_reference_concept"
            || binding["source_evidence"]["images"] != self.receipt["images"]
            || !matches!(
                binding["tool"].as_str(),
                Some("analytic_component_layout" | "component_layout")
            )
            || draft["project_write_authorized"] != false
        {
            return Err(bad());
        }
        let candidate = read("native/agent-candidate.json", 4 * 1024 * 1024)?;
        if binding["plan_sha256"] != hash(&candidate) {
            return Err(bad());
        }
        let c: Value =
            crate::request::strict_json_bounded(&candidate, 4 * 1024 * 1024).map_err(|_| bad())?;
        let analytic = binding["tool"] == "analytic_component_layout";
        if c["schema"]
            != if analytic {
                "tomoai.component-layout-analytic-plan/1"
            } else {
                "tomoai.component-layout-plan/1"
            }
            || c["evidence"]["state"] != "explicit_concept"
        {
            return Err(bad());
        }
        let cp = read(
            "native/document/master.checkpoint.json",
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES,
        )?;
        if draft["native_document"]["native_checkpoint_sha256"] != hash(&cp)
            || preview["checkpoint_sha256"] != hash(&cp)
        {
            return Err(bad());
        }
        let d = read("native/agent-draft-result.json", 4 * 1024 * 1024)?;
        if crate::request::strict_json_bounded(&d, 4 * 1024 * 1024).map_err(|_| bad())? != *draft {
            return Err(bad());
        }
        let image = read(
            "preview/preview.png",
            crate::native_preview_capture::MAX_NATIVE_PREVIEW_PNG_BYTES as usize,
        )?;
        if preview["png_sha256"] != hash(&image)
            || preview["png_bytes"] != image.len()
            || self.receipt["images"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["encoded_sha256"] == hash(&image))
        {
            return Err(bad());
        }
        let (w, h, _, _) = decode_png(&image)?;
        let m = &c["document_manifest_template"];
        // Actual nominal geometry, not evidence about the building. Keep
        // shape/occurrence relationships, roles, prototypes and materials;
        // do not carry prior model prose or external evidence.
        let structure = if analytic {
            let roles = c["body_provenance"]
                .as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|b| json!({"body":b["body"],"role":b["role"]}))
                .collect::<Vec<_>>();
            json!({"native_bodies":c["native_bodies"],"roles":roles,"prototypes":m["prototypes"],"groups":m["groups"],"materials":m["materials"],"material_bindings":m["bindings"],"protected_voids":c["world_protected_voids"]})
        } else {
            let rects = c["world_components"]
                .as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|x| {
                    json!([
                        x["instance"],
                        x["definition_body"],
                        x["group"],
                        x["bounds_mm"]["origin_mm"],
                        x["bounds_mm"]["size_mm"]
                    ])
                })
                .collect::<Vec<_>>();
            let roles = c["assembly_plan"]["components"]
                .as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|x| json!([x["id"], x["role"]]))
                .collect::<Vec<_>>();
            let bindings = m["bindings"]
                .as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|x| json!([x["body"], x["material"]]))
                .collect::<Vec<_>>();
            json!({"world_rect_fields":["instance","definition_body","group","origin_mm","size_mm"],"world_rect_rows":rects,"role_fields":["body","role"],"roles":roles,"prototypes":m["prototypes"],"groups":m["groups"],"materials":m["materials"],"material_binding_fields":["body","material"],"material_bindings":bindings,"protected_voids":c["world_protected_voids"]})
        };
        if structure.to_string().len() > 128 * 1024 {
            return Err(err(
                ErrorCode::LimitExceeded,
                "prior draft comparison structure exceeds 128 KiB",
            ));
        }
        self.receipt["comparison"] = json!({"state":"verified_prior_isolated_draft_for_revision_only","not_architectural_source":true,"same_id_edit":false,"preserve_prior":true,"prior_receipt_sha256":pin,"checkpoint_sha256":hash(&cp),"candidate_sha256":hash(&candidate),"preview_sha256":hash(&image),"preview_dimensions_px":[w,h],"image_is_after_original_sources":true,"prior_structure":structure});
        self.comparison = Some(image);
        Ok(())
    }
    // The original bound run authenticates which source images belong to this
    // concept. Only the caller-selected current cold head capture supplies the
    // next visual comparison. The owning edit loop rechecks CP/rev/count.
    fn bind_current_capture(&mut self, capture: &Path, pin: &str) -> Result<()> {
        let bad = || {
            err(
                ErrorCode::Stale,
                "current native successor capture identity differs",
            )
        };
        if !capture.is_absolute()
            || !pin_valid(pin)
            || self.comparison.is_none()
            || self.receipt["comparison"]["state"]
                != "verified_prior_isolated_draft_for_revision_only"
        {
            return Err(bad());
        }
        let read = |name: &str, cap: usize| {
            crate::public_source_acquisition::bounded_file(&capture.join(name), cap)
        };
        let raw = read("complete.json", 64 * 1024)?;
        if hash(&raw) != pin {
            return Err(bad());
        }
        let c: Value = crate::request::strict_json_bounded(&raw, 64 * 1024).map_err(|_| bad())?;
        let view = c.get("view").and_then(Value::as_str).unwrap_or("4view");
        if c["schema"] != "tomoai.native-preview/1"
            || c["actual_carrier_started"] != true
            || c["project_write_authorized"] != false
            || c["model_egress_authorized"] != false
            || !matches!(view, "4view" | "ground")
        {
            return Err(bad());
        }
        let cp = read(
            "checkpoint.json",
            crate::reference_runner::MAX_NATIVE_CHECKPOINT_BYTES,
        )?;
        if c["checkpoint_sha256"] != hash(&cp) {
            return Err(bad());
        }
        let report = read("report.json", 64 * 1024)?;
        let started = read("started.json", 64 * 1024)?;
        if c["report_sha256"] != hash(&report) || c["started_sha256"] != hash(&started) {
            return Err(bad());
        }
        let r: Value =
            crate::request::strict_json_bounded(&report, 64 * 1024).map_err(|_| bad())?;
        let b: Value =
            crate::request::strict_json_bounded(&started, 64 * 1024).map_err(|_| bad())?;
        if r["ok"] != true
            || r["views"] != view
            || (view == "ground"
                && (c["display_style"] != "shaded"
                    || r["display_style"] != "shaded"
                    || c["camera"] != r["camera"]
                    || !crate::native_preview_capture::is_ground_camera(&c["camera"])))
            || r["body_count"] != c["occurrence_count"]
            || r["assembly"]["occurrence_body_count"] != c["occurrence_count"]
            || b["checkpoint_sha256"] != c["checkpoint_sha256"]
            || b["revision"] != c["revision"]
            || b["occurrence_count"] != c["occurrence_count"]
            || b["renderer_sha256"] != c["renderer_sha256"]
        {
            return Err(bad());
        }
        let image = read(
            "preview.png",
            crate::native_preview_capture::MAX_NATIVE_PREVIEW_PNG_BYTES as usize,
        )?;
        let (w, h, _, _) = decode_png(&image)?;
        if c["png_sha256"] != hash(&image)
            || c["png_bytes"] != image.len()
            || c["width"] != w
            || c["height"] != h
            || r["width"] != w
            || r["height"] != h
            || r["bytes"] != image.len()
            || self.receipt["images"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["encoded_sha256"] == hash(&image))
        {
            return Err(bad());
        }
        let prior = self.receipt["comparison"].clone();
        self.receipt["comparison"] = json!({"state":"verified_current_successor_for_revision_only","not_architectural_source":true,"preserve_prior":true,"initial_receipt_sha256":prior["prior_receipt_sha256"],"initial_checkpoint_sha256":prior["checkpoint_sha256"],"current_capture_sha256":pin,"checkpoint_sha256":c["checkpoint_sha256"],"revision":c["revision"],"occurrence_count":c["occurrence_count"],"preview_sha256":c["png_sha256"],"preview_dimensions_px":[w,h],"image_is_after_original_sources":true});
        if view == "ground" {
            self.receipt["comparison"]["view"] = json!("ground");
            self.receipt["comparison"]["camera"] = c["camera"].clone();
            self.receipt["comparison"]["display_style"] = c["display_style"].clone();
        }
        self.comparison = Some(image);
        Ok(())
    }
    /// Only the trusted owning host attaches native drawing evidence for these exact image bytes.
    pub(super) fn bind_cad_drawing(&mut self, context: Value) -> Result<()> {
        if self.receipt.get("cad_drawing").is_some()
            || context["schema"] != "tomoai.local-cad-drawing-context/1"
            || context["images"].as_array().map(Vec::len)
                != self.receipt["images"].as_array().map(Vec::len)
        {
            return Err(err(
                ErrorCode::InvalidIntent,
                "CAD drawing image context mismatch",
            ));
        }
        self.receipt["cad_drawing"] = context;
        Ok(())
    }
    pub(super) fn bind_cad_query_image(
        &mut self,
        path: &Path,
        pin: &str,
        metadata: Value,
    ) -> Result<()> {
        if self.receipt["cad_drawing"]["schema"] != "tomoai.local-cad-drawing-context/1" {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "CAD regional image requires current drawing grant",
            ));
        }
        let raw = crate::public_source_acquisition::bounded_file(path, MAX_IMAGE_BYTES)?;
        if hash(&raw) != pin {
            return Err(err(ErrorCode::Stale, "CAD query image bytes changed"));
        }
        let (w, h, pixels, format) = decode_png(&raw)?;
        if metadata["transport"]["decoded_rgb_sha256"] != hash(&pixels)
            || metadata["transport"]["pixel_dimensions"] != json!([w, h])
            || format != "rgb8"
        {
            return Err(err(ErrorCode::Stale, "CAD query pixel identity differs"));
        }
        self.cad_query_image = Some((
            Image {
                media: "image/png",
                raw,
            },
            metadata,
        ));
        Ok(())
    }
    pub(super) fn cad_query_image_receipt(&self) -> Option<&Value> {
        self.cad_query_image.as_ref().map(|(_, r)| r)
    }
    pub(super) fn binding(&self, sha: &str) -> Option<Value> {
        (self.receipt["original_prompt_sha256"] == sha).then(|| self.receipt.clone())
    }
    pub(super) fn receipt(&self) -> &Value {
        &self.receipt
    }
    // Explicit full-image transport remains the supervisor/comparison route.
    pub(super) fn append(&self, raw: Vec<u8>) -> Result<Vec<u8>> {
        self.append_for_request(raw, false).map(|(body, _)| body)
    }
    pub(super) fn append_with_receipt(&self, raw: Vec<u8>) -> Result<(Vec<u8>, Value)> {
        self.append_for_request(raw, true)
    }
    fn append_for_request(
        &self,
        raw: Vec<u8>,
        allow_source_projection: bool,
    ) -> Result<(Vec<u8>, Value)> {
        let mut body: Value = serde_json::from_slice(&raw)
            .map_err(|_| err(ErrorCode::InvalidIntent, "local image text frame invalid"))?;
        let text = body["messages"][1]["content"]
            .as_str()
            .ok_or_else(|| err(ErrorCode::InvalidIntent, "local image planning text absent"))?;
        let mut content = vec![json!({"type":"text","text":text})];
        // Only the source-only planning lane may substitute an actual selected
        // crop for its initial overview. A bound reference-set can recall that
        // overview by its real sheet ID. Current-floor builders, comparisons,
        // and ordinary image tasks retain their supplied source images.
        let frame = serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
        let drawing = &self.receipt["cad_drawing"];
        let overview_sheet = drawing["reference_set"]["overview_sheet_id"].as_str();
        let source_only = matches!(frame["scope"].as_str(),
            Some("Local selected DWG level and shared-anchor registration planning only, no geometry or native project write."
                | "Source-reference recognition and advisory association only. No building geometry, floor schedule requirement, draft execution or project write."));
        let replace_overview = allow_source_projection
            && source_only
            && self.comparison.is_none()
            && self.images.len() == 1
            && drawing["images"][0]["kind"] == "source_overview"
            && self.cad_query_image.is_some()
            && overview_sheet.is_some();
        let mut attached_pins = Vec::new();
        if replace_overview {
            content.push(json!({"type":"text","text":format!("The initial overview is retained but is not attached again in this request. Only the current source crop below is attached. To see the overview again use cad_region reference_set_sheet with actual sheet_id {}. Original initial_image references remain valid as retained source references, not new visual observations.",overview_sheet.unwrap())}));
        }
        for image in self.images.iter().filter(|_| !replace_overview) {
            attached_pins.push(hash(&image.raw));
            let uri = format!(
                "data:{};base64,{}",
                image.media,
                super::vision::base64(&image.raw)
            );
            content.push(json!({"type":"image_url","image_url":{"url":uri}}));
        }
        if let Some((image, metadata)) = &self.cad_query_image {
            attached_pins.push(hash(&image.raw));
            content.push(json!({"type":"text","text":format!("Latest actual source-space CAD regional zoom requested by the model; same local DWG, not a new building source: {}",metadata)}));
            content.push(json!({"type":"image_url","image_url":{"url":format!("data:image/png;base64,{}",super::vision::base64(&image.raw))}}));
        }
        if let Some(image) = &self.comparison {
            attached_pins.push(hash(image));
            let label = if self.receipt["comparison"]["view"] == "ground" {
                "The following image is the current generated native ground-perspective preview: a comparison target to improve, NOT an architectural source photograph. Compare with the earlier original source images; this is a model camera, not a calibrated photo."
            } else {
                "The following image is the prior generated native four-view preview: a comparison target to improve, NOT an architectural source. Compare with the earlier original source images."
            };
            content.push(json!({"type":"text","text":label}));
            content.push(json!({"type":"image_url","image_url":{"url":format!("data:image/png;base64,{}",super::vision::base64(image))}}));
        }
        body["messages"][1]["content"] = json!(content);
        let attachment_receipt = json!({"request_image_count":attached_pins.len(),"request_image_sha256":attached_pins,"initial_overview_omitted_current_crop_retained":replace_overview});
        let bytes = serde_json::to_vec(&body)
            .map_err(|_| err(ErrorCode::Unknown, "local multimodal body encoding"))?;
        Ok((bytes, attachment_receipt))
    }
}
impl CompatibleHost {
    pub fn enable_local_reference_comparison(&mut self, run: &Path, pin: &str) -> Result<()> {
        if self.run_started {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "comparison must bind before run",
            ));
        }
        self.local_reference_images
            .as_mut()
            .ok_or_else(|| {
                err(
                    ErrorCode::WriteNotAuthorized,
                    "local image grant required for comparison",
                )
            })?
            .bind_comparison(run, pin)
    }
    pub fn enable_local_current_capture(&mut self, capture: &Path, pin: &str) -> Result<()> {
        if self.run_started {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "current capture must bind before run",
            ));
        }
        self.local_reference_images
            .as_mut()
            .ok_or_else(|| {
                err(
                    ErrorCode::WriteNotAuthorized,
                    "local image grant required for current capture",
                )
            })?
            .bind_current_capture(capture, pin)
    }
    /// Owning operator explicitly authorizes these exact bytes for the selected
    /// model, for one fresh isolated source-only building concept run.
    pub fn enable_local_reference_images(
        &mut self,
        prompt: &str,
        files: &[(PathBuf, String)],
    ) -> Result<()> {
        if self.run_started
            || self.local_reference_images.is_some()
            || self.research_requested
            || self.public_image_vision_enabled
            || self.retained_public_reference.is_some()
            || !self.allow_text
            || self.cancel.is_cancelled()
            || !self.config.local_reference_vision()
        {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "explicit selected local image route not available",
            ));
        }
        self.local_reference_images = Some(LocalImages::load(prompt, files)?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "read-only actual local completed source image transport; no provider"]
    fn historical_cad_image_attachment_projection() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_CAD_CONTEXT_AUDIT_ROOT").unwrap());
        let result: Value = serde_json::from_slice(
            &std::fs::read(root.join("level-schedule-result.json")).unwrap(),
        )
        .unwrap();
        let files = result["local_source_images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    PathBuf::from(r["path"].as_str().unwrap()),
                    r["sha256"].as_str().unwrap().to_owned(),
                )
            })
            .collect::<Vec<_>>();
        let mut images = LocalImages::load("local historical attachment audit", &files).unwrap();
        images
            .bind_cad_drawing(result["source_observation"].clone())
            .unwrap();
        let mut paths = std::fs::read_dir(root.join("turn-progress"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect::<Vec<_>>();
        paths.sort();
        let mut old_count = 0;
        let mut new_count = 0;
        let mut old_wire = 0;
        let mut new_wire = 0;
        let receipts = result["provider_report"]["provider_http_receipts"]
            .as_array()
            .unwrap();
        for p in paths {
            let event: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
            if event["event"] != "provider_started" {
                continue;
            }
            let turn = event["data"]["turn"].as_u64().unwrap() as usize;
            let receipt = &receipts[turn - 1];
            let crop = &receipt["cad_query_image"];
            if crop.is_object() {
                let v = result["local_query_images"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|r| r["metadata"] == *crop)
                    .unwrap();
                images
                    .bind_cad_query_image(
                        Path::new(v["transport_path"].as_str().unwrap()),
                        v["transport_sha256"].as_str().unwrap(),
                        crop.clone(),
                    )
                    .unwrap();
            }
            let text = event["data"]["frame"].as_str().unwrap();
            let body=serde_json::to_vec(&json!({"messages":[{"role":"system","content":"local audit"},{"role":"user","content":text}]})).unwrap();
            let (after, proof) = images.append_with_receipt(body.clone()).unwrap();
            // The old policy attaches all base images + current crop. Recreate
            // exactly this attachment set locally with non-schedule scope for
            // the same content to compare encoded image wire weight, not tokens.
            let mut old_frame: Value = serde_json::from_str(text).unwrap();
            let old_scope = old_frame["scope"].clone();
            old_frame["scope"] = json!("local audit original attachment policy");
            let old_body=serde_json::to_vec(&json!({"messages":[{"role":"system","content":"local audit"},{"role":"user","content":serde_json::to_string(&old_frame).unwrap()}]})).unwrap();
            let (before, old_proof) = images.append_with_receipt(old_body).unwrap();
            let attachment_bytes = |raw: Vec<u8>| {
                let v: Value = serde_json::from_slice(&raw).unwrap();
                v["messages"][1]["content"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|p| p["image_url"]["url"].as_str())
                    .map(str::len)
                    .sum::<usize>()
            };
            let n = receipt["request_image_count"]
                .as_u64()
                .unwrap_or_else(|| receipt["local_reference_image_count"].as_u64().unwrap());
            assert_eq!(old_proof["request_image_count"], n);
            old_count += n;
            new_count += proof["request_image_count"].as_u64().unwrap();
            old_wire += attachment_bytes(before);
            new_wire += attachment_bytes(after);
            if crop.is_object() {
                assert_eq!(
                    proof["request_image_sha256"]
                        [proof["request_image_count"].as_u64().unwrap() as usize - 1],
                    crop["transport_sha256"]
                );
            }
            old_frame["scope"] = old_scope;
            // A current floor or normal image task still gets its original source set.
            assert_eq!(images.receipt()["image_count"], files.len());
        }
        assert!(new_count < old_count);
        assert!(new_wire < old_wire);
        println!(
            "{}",
            json!({"actual_prior_image_attachments":old_count,"new_local_image_attachments":new_count,"old_image_uri_bytes":old_wire,"new_image_uri_bytes":new_wire,"image_tokens_measured":false,"model_calls":0})
        );
    }
    #[test]
    fn six_ordered_local_images_keep_exact_encoded_identity_and_no_paths() {
        let root = std::env::temp_dir().join(format!(
            "tomoai-six-image-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let mut files = Vec::new();
        let mut raws = Vec::new();
        for i in 0..6u8 {
            let mut raw = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut raw, 2, 2);
                let alpha = i == 2;
                enc.set_color(if alpha {
                    png::ColorType::Rgba
                } else {
                    png::ColorType::Rgb
                });
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header()
                    .unwrap()
                    .write_image_data(&vec![i; if alpha { 16 } else { 12 }])
                    .unwrap();
            }
            let path = root.join(format!("sample-{i}.png"));
            std::fs::write(&path, &raw).unwrap();
            files.push((path, hash(&raw)));
            raws.push(raw);
        }
        let selected = LocalImages::load("explicit local concept", &files).unwrap();
        let pin = hash(b"explicit local concept");
        assert!(selected.binding(&pin).is_some());
        assert!(selected.binding(&hash(b"changed goal")).is_none());
        assert_eq!(selected.receipt()["image_count"], 6);
        assert_eq!(
            selected.receipt()["images"][2]["decoded_pixel_format"],
            "rgba8"
        );
        let body=selected.append(serde_json::to_vec(&json!({"messages":[{"role":"system","content":"rules"},{"role":"user","content":"frame"}]})).unwrap()).unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        let c = v["messages"][1]["content"].as_array().unwrap();
        assert_eq!(c.len(), 7);
        assert_eq!(c[0]["text"], "frame");
        for i in 0..6 {
            assert_eq!(
                c[i + 1]["image_url"]["url"],
                format!(
                    "data:image/png;base64,{}",
                    super::super::vision::base64(&raws[i])
                )
            );
            assert_eq!(
                selected.receipt()["images"][i]["encoded_sha256"],
                files[i].1
            );
        }
        assert!(!String::from_utf8(body).unwrap().contains("sample-"));
        let mut altered = files.clone();
        altered[0].1 = "0".repeat(64);
        assert!(LocalImages::load("explicit local concept", &altered).is_err());
        let mut duplicate = files.clone();
        duplicate[1] = duplicate[0].clone();
        assert!(LocalImages::load("explicit local concept", &duplicate).is_err());
        for (path, _) in files {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    #[ignore = "actual native capture of an operator-selected generic successor; no model"]
    fn actual_current_capture_replaces_initial_comparison_image() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_SUCCESSOR_IMAGE_TEST_OUT").unwrap());
        let cp = PathBuf::from(std::env::var_os("TOMOAI_SUCCESSOR_IMAGE_TEST_CP").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let revision = std::env::var("TOMOAI_SUCCESSOR_IMAGE_TEST_REV")
            .unwrap()
            .parse()
            .unwrap();
        let count = std::env::var("TOMOAI_SUCCESSOR_IMAGE_TEST_COUNT")
            .unwrap()
            .parse()
            .unwrap();
        std::fs::create_dir(&root).unwrap();
        let mut source = Vec::new();
        {
            let mut e = png::Encoder::new(&mut source, 2, 2);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header()
                .unwrap()
                .write_image_data(&[13; 12])
                .unwrap();
        }
        let path = root.join("synthetic-source.png");
        std::fs::write(&path, &source).unwrap();
        let mut local = LocalImages::load("generic concept", &[(path, hash(&source))]).unwrap();
        // Unit seam only: initial binding already tested by product route; seed
        // its internal state so this test exercises the actual capture reader.
        local.comparison = Some(vec![1, 2, 3]);
        local.receipt["comparison"] = json!({"state":"verified_prior_isolated_draft_for_revision_only","prior_receipt_sha256":"1".repeat(64),"checkpoint_sha256":"2".repeat(64)});
        let out = root.join("capture");
        let cp_sha = hash(&std::fs::read(&cp).unwrap());
        crate::native_preview_capture::capture_local_preview(
            &cp, &cp_sha, &native, &pin, &out, revision, count, true,
        )
        .unwrap();
        let capture_sha = hash(&std::fs::read(out.join("complete.json")).unwrap());
        assert!(local.bind_current_capture(&out, &"0".repeat(64)).is_err());
        local.bind_current_capture(&out, &capture_sha).unwrap();
        assert_eq!(local.receipt["comparison"]["checkpoint_sha256"], cp_sha);
        assert_eq!(local.receipt["comparison"]["revision"], revision);
        let png = std::fs::read(out.join("preview.png")).unwrap();
        let body=local.append(serde_json::to_vec(&json!({"messages":[{"role":"system","content":"rules"},{"role":"user","content":"frame"}]})).unwrap()).unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        let c = v["messages"][1]["content"].as_array().unwrap();
        assert_eq!(c.len(), 4);
        assert_eq!(
            c[1]["image_url"]["url"],
            format!(
                "data:image/png;base64,{}",
                super::super::vision::base64(&source)
            )
        );
        assert_eq!(
            c[3]["image_url"]["url"],
            format!(
                "data:image/png;base64,{}",
                super::super::vision::base64(&png)
            )
        );
    }
    #[test]
    #[ignore = "actual generic native high-resolution comparison capture; no provider"]
    fn actual_high_resolution_current_capture_retains_native_png() {
        let root = PathBuf::from(std::env::var_os("TOMOAI_HIGHRES_COMPARE_TEST_OUT").unwrap());
        let cp = PathBuf::from(std::env::var_os("TOMOAI_SUCCESSOR_IMAGE_TEST_CP").unwrap());
        let native = PathBuf::from(std::env::var_os("TOMOAI_ANALYTIC_NATIVE").unwrap());
        let native_pin = std::env::var("TOMOAI_ANALYTIC_NATIVE_SHA256").unwrap();
        let revision = std::env::var("TOMOAI_SUCCESSOR_IMAGE_TEST_REV")
            .unwrap()
            .parse()
            .unwrap();
        let count = std::env::var("TOMOAI_SUCCESSOR_IMAGE_TEST_COUNT")
            .unwrap()
            .parse()
            .unwrap();
        let cp_pin = hash(&std::fs::read(&cp).unwrap());
        let capture = root.join("capture");
        if !root.exists() {
            std::fs::create_dir(&root).unwrap();
        }
        if !capture.exists() {
            crate::native_preview_capture::capture_local_preview_with_spec(
                &cp,
                &cp_pin,
                &native,
                &native_pin,
                &capture,
                revision,
                count,
                crate::native_preview_capture::NativePreviewSpec::new("4view", 2400, 1200).unwrap(),
                true,
            )
            .unwrap();
        }
        let complete = std::fs::read(capture.join("complete.json")).unwrap();
        let capture_pin = hash(&complete);
        let receipt: Value = serde_json::from_slice(&complete).unwrap();
        let png = std::fs::read(capture.join("preview.png")).unwrap();
        assert_eq!(receipt["checkpoint_sha256"], cp_pin);
        assert_eq!(receipt["png_sha256"], hash(&png));
        assert!(png.len() > 4 * 1024 * 1024);
        assert!(png.len() <= crate::native_preview_capture::MAX_NATIVE_PREVIEW_PNG_BYTES as usize);
        assert_eq!(
            (receipt["width"].as_u64(), receipt["height"].as_u64()),
            (Some(2400), Some(1200))
        );
        let path = root.join("synthetic-source.png");
        if !path.exists() {
            let mut raw = Vec::new();
            {
                let mut e = png::Encoder::new(&mut raw, 2, 2);
                e.set_color(png::ColorType::Rgb);
                e.set_depth(png::BitDepth::Eight);
                e.write_header()
                    .unwrap()
                    .write_image_data(&[13; 12])
                    .unwrap();
            }
            std::fs::write(&path, &raw).unwrap();
        }
        let raw = std::fs::read(&path).unwrap();
        let mut local = LocalImages::load("generic concept", &[(path, hash(&raw))]).unwrap();
        local.comparison = Some(vec![1, 2, 3]);
        local.receipt["comparison"] = json!({"state":"verified_prior_isolated_draft_for_revision_only","prior_receipt_sha256":"1".repeat(64),"checkpoint_sha256":"2".repeat(64)});
        local.bind_current_capture(&capture, &capture_pin).unwrap();
        let body=local.append(serde_json::to_vec(&json!({"messages":[{"role":"system","content":"rules"},{"role":"user","content":"frame"}]})).unwrap()).unwrap();
        let payload: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            payload["messages"][1]["content"][3]["image_url"]["url"],
            format!(
                "data:image/png;base64,{}",
                super::super::vision::base64(&png)
            )
        );
        assert_eq!(hash(&std::fs::read(&cp).unwrap()), cp_pin);
        eprintln!("actual high-res native PNG {} bytes; bound preview exact; request {} bytes; model calls=0",png.len(),body.len());
    }
}
