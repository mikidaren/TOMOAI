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
}
fn decode_png(raw: &[u8]) -> Result<(usize, usize, Vec<u8>, &'static str)> {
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
        let cp = read("native/document/master.checkpoint.json", 128 * 1024 * 1024)?;
        if draft["native_document"]["native_checkpoint_sha256"] != hash(&cp)
            || preview["checkpoint_sha256"] != hash(&cp)
        {
            return Err(bad());
        }
        let d = read("native/agent-draft-result.json", 4 * 1024 * 1024)?;
        if crate::request::strict_json_bounded(&d, 4 * 1024 * 1024).map_err(|_| bad())? != *draft {
            return Err(bad());
        }
        let image = read("preview/preview.png", MAX_IMAGE_BYTES)?;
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
    pub(super) fn binding(&self, sha: &str) -> Option<Value> {
        (self.receipt["original_prompt_sha256"] == sha).then(|| self.receipt.clone())
    }
    pub(super) fn receipt(&self) -> &Value {
        &self.receipt
    }
    pub(super) fn append(&self, raw: Vec<u8>) -> Result<Vec<u8>> {
        let mut body: Value = serde_json::from_slice(&raw)
            .map_err(|_| err(ErrorCode::InvalidIntent, "local image text frame invalid"))?;
        let text = body["messages"][1]["content"]
            .as_str()
            .ok_or_else(|| err(ErrorCode::InvalidIntent, "local image planning text absent"))?;
        let mut content = vec![json!({"type":"text","text":text})];
        for image in &self.images {
            let uri = format!(
                "data:{};base64,{}",
                image.media,
                super::vision::base64(&image.raw)
            );
            content.push(json!({"type":"image_url","image_url":{"url":uri}}));
        }
        if let Some(image) = &self.comparison {
            content.push(json!({"type":"text","text":"The following image is the prior generated native four-view preview: a comparison target to improve, NOT an architectural source. Compare with the earlier original source images."}));
            content.push(json!({"type":"image_url","image_url":{"url":format!("data:image/png;base64,{}",super::vision::base64(image))}}));
        }
        body["messages"][1]["content"] = json!(content);
        serde_json::to_vec(&body)
            .map_err(|_| err(ErrorCode::Unknown, "local multimodal body encoding"))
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
            || !(matches!(self.config.provider, CompatibleProvider::OpenCodeGo)
                && self.config.model == "deepseek-v4.1-flash"
                || self.config.provider.is_local())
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
}
